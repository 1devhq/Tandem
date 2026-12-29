use super::{
    history::{estimate_tokens, Res, TokenUsage},
    stream::TurnStream,
};
use serde_json::Value;

pub fn classify_tool_kind(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.contains("command") || lower == "bash" || lower == "shell" || lower.ends_with("_exec")
    {
        "command"
    } else if lower.starts_with("mcp")
        || lower.contains("tandem_peer")
        || lower.starts_with("tvp_")
        || lower.starts_with("browser_")
        || lower == "invoke_peer"
    {
        "mcp"
    } else if lower.contains("file")
        || lower.contains("patch")
        || matches!(lower.as_str(), "read" | "write" | "edit" | "multiedit")
    {
        "file"
    } else if lower.contains("search")
        || lower.contains("grep")
        || lower.contains("find")
        || lower == "glob"
        || lower.contains("list_dir")
    {
        "search"
    } else if lower.contains("subagent") || lower.contains("workflow") || lower.contains("agent") {
        "subagent"
    } else {
        "tool"
    }
}

pub fn summarize_tool_detail(tool_name: &str, params: Option<&Value>) -> Option<String> {
    let params = params?;
    if let Some(s) = params.as_str() {
        let trimmed = s.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
    let obj = params.as_object()?;
    for key in ["CommandLine", "command", "cmd", "command_line", "script"] {
        if let Some(cmd) = obj
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            let t = cmd.trim();
            return Some(if t.starts_with("$ ") {
                t.to_string()
            } else {
                format!("$ {t}")
            });
        }
    }
    for key in [
        "Path",
        "TargetFile",
        "AbsolutePath",
        "file_path",
        "path",
        "DirectoryPath",
        "url",
    ] {
        if let Some(val) = obj
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            return Some(val.trim().to_string());
        }
    }
    for key in [
        "Query",
        "query",
        "pattern",
        "Pattern",
        "SearchPath",
        "target",
    ] {
        if let Some(val) = obj
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            return Some(val.trim().to_string());
        }
    }
    if tool_name.contains("tvp_batch") {
        if let Some(items) = obj.get("items").and_then(Value::as_array) {
            return Some(format!("{} TVP items", items.len()));
        }
    }
    if obj.is_empty() {
        return None;
    }
    serde_json::to_string(obj).ok()
}

fn map_terminal_status(raw: &str) -> Option<&'static str> {
    match raw.to_ascii_lowercase().as_str() {
        "done" | "completed" | "complete" | "success" | "succeeded" | "ok" => Some("succeeded"),
        "error" | "failed" | "fail" | "declined" | "denied" => Some("failed"),
        "cancelled" | "canceled" | "interrupted" | "aborted" => Some("cancelled"),
        _ => None,
    }
}

fn stringify_value(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    if let Some(arr) = v.as_array() {
        let texts: Vec<&str> = arr
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .or_else(|| item.get("text").and_then(Value::as_str))
            })
            .collect();
        if !texts.is_empty() {
            return texts.join("\n");
        }
    }
    if let Some(obj) = v.as_object() {
        if let Some(content) = obj.get("content") {
            return stringify_value(content);
        }
        if let Some(msg) = obj.get("message").and_then(Value::as_str) {
            return msg.to_string();
        }
        if let Some(text) = obj.get("text").and_then(Value::as_str) {
            return text.to_string();
        }
    }
    serde_json::to_string(v).unwrap_or_default()
}

/// Incremental parser for `agy --output-format stream-json`.
#[derive(Default)]
pub struct AntigravityStreamParser {
    pub saw_json_event: bool,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub streamed_text: String,
    pub final_response: Option<String>,
    pub result_status: Option<String>,
    pub result_error: Option<String>,
    pub finished_reason: Option<String>,
    pub usage: Option<TokenUsage>,
    pub last_tool_output_len: std::collections::HashMap<String, usize>,
}

impl AntigravityStreamParser {
    pub fn process_line(&mut self, line: &str, stream: &TurnStream) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let Some(event) = v.get("event").and_then(Value::as_str) else {
            return;
        };
        self.saw_json_event = true;
        if let Some(cid) = v
            .get("conversation_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() < 256)
        {
            self.session_id = Some(cid.to_string());
        }

        match event {
            "init" => {
                if let Some(init) = v.get("init").and_then(Value::as_object) {
                    if let Some(m) = init
                        .get("model")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty() && s.len() < 256)
                    {
                        self.model = Some(m.to_string());
                        stream.set_model(m);
                    }
                }
            }
            "step_update" => {
                let Some(upd) = v.get("step_update").and_then(Value::as_object) else {
                    return;
                };
                if let Some(cid) = upd
                    .get("conversation_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && s.len() < 256)
                {
                    self.session_id = Some(cid.to_string());
                }
                let step_index = upd.get("step_index").and_then(Value::as_i64).unwrap_or(0);
                let step_type = upd
                    .get("step_type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let state = upd.get("state").and_then(Value::as_str).unwrap_or("");
                let tool_info = upd.get("tool_info").and_then(Value::as_object);
                let tool_name = upd
                    .get("tool_name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        tool_info
                            .and_then(|ti| ti.get("name"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                    });
                let text_delta = upd.get("text_delta").and_then(Value::as_str).unwrap_or("");
                let thinking_delta = upd
                    .get("thinking_delta")
                    .or_else(|| upd.get("thought_delta"))
                    .or_else(|| upd.get("thinking"))
                    .or_else(|| upd.get("thought"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let duration_ms = upd
                    .get("duration_seconds")
                    .and_then(Value::as_f64)
                    .map(|secs| (secs.max(0.0) * 1000.0).round() as u64);

                if !thinking_delta.is_empty() {
                    stream.push_thinking_delta(thinking_delta);
                }

                let is_thinking_step = step_type.contains("think")
                    || step_type.contains("thought")
                    || step_type.contains("reason");
                let is_tool_step = tool_name.is_some()
                    || tool_info.is_some()
                    || upd.get("subagent_info").is_some_and(|x| !x.is_null())
                    || matches!(
                        step_type.as_str(),
                        "tool"
                            | "tool_use"
                            | "tool_call"
                            | "command"
                            | "run_command"
                            | "mcp"
                            | "mcp_tool"
                            | "file"
                            | "edit_file"
                            | "write_file"
                            | "create_file"
                            | "read_file"
                            | "search"
                            | "subagent"
                            | "workflow"
                    );

                if is_thinking_step {
                    if !text_delta.is_empty() && thinking_delta.is_empty() {
                        stream.push_thinking_delta(text_delta);
                    }
                    return;
                }

                if is_tool_step {
                    let act_id = format!("agy-step-{step_index}");
                    let title = tool_name
                        .or_else(|| (!step_type.is_empty()).then_some(step_type.as_str()))
                        .unwrap_or("tool");
                    let kind = classify_tool_kind(title);
                    let detail = tool_info
                        .and_then(|ti| ti.get("parameters"))
                        .and_then(|p| summarize_tool_detail(title, Some(p)))
                        .or_else(|| {
                            upd.get("subagent_info")
                                .filter(|x| !x.is_null())
                                .map(stringify_value)
                        });
                    stream.start_activity(&act_id, kind, title, detail.as_deref());

                    let output_str = tool_info
                        .and_then(|ti| ti.get("output"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let err_msg = tool_info
                        .and_then(|ti| ti.get("error"))
                        .and_then(Value::as_object)
                        .and_then(|err| err.get("message"))
                        .and_then(Value::as_str);

                    if !output_str.is_empty() {
                        let prev_len = self.last_tool_output_len.get(&act_id).copied().unwrap_or(0);
                        if output_str.len() > prev_len {
                            if let Some(delta) = output_str.get(prev_len..) {
                                stream.append_activity_output(&act_id, delta);
                            }
                            self.last_tool_output_len
                                .insert(act_id.clone(), output_str.len());
                        }
                    }

                    if let Some(term) = map_terminal_status(state) {
                        let final_status = if err_msg.is_some() { "failed" } else { term };
                        let final_out = if let Some(em) = err_msg {
                            if output_str.is_empty() {
                                Some(em.to_string())
                            } else {
                                Some(format!("{output_str}\nError: {em}"))
                            }
                        } else if !output_str.is_empty() {
                            Some(output_str.to_string())
                        } else {
                            None
                        };
                        stream.complete_activity(
                            &act_id,
                            final_status,
                            final_out.as_deref(),
                            None,
                            duration_ms,
                        );
                    }
                    return;
                }

                if !text_delta.is_empty() {
                    self.streamed_text.push_str(text_delta);
                    stream.push_message_delta(text_delta);
                }
            }
            "result" => {
                let Some(res) = v.get("result").and_then(Value::as_object) else {
                    return;
                };
                if let Some(cid) = res
                    .get("conversation_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && s.len() < 256)
                {
                    self.session_id = Some(cid.to_string());
                }
                if let Some(st) = res.get("status").and_then(Value::as_str) {
                    self.result_status = Some(st.to_string());
                }
                if let Some(err) = res
                    .get("error")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    self.result_error = Some(err.to_string());
                }
                if let Some(fr) = res
                    .get("finished_reason")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    self.finished_reason = Some(fr.to_string());
                }
                if let Some(resp) = res.get("response").and_then(Value::as_str) {
                    self.final_response = Some(resp.to_string());
                    if !resp.is_empty() && self.streamed_text.is_empty() {
                        stream.push_message_snapshot(resp);
                    }
                }
                if let Some(u) = res.get("usage").and_then(Value::as_object) {
                    let input = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                    let output = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                    let thinking = u
                        .get("thinking_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let cached = u
                        .get("cache_read_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let total = u
                        .get("total_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(input + output + thinking);
                    if input > 0 || output > 0 || cached > 0 || total > 0 {
                        self.usage = Some(TokenUsage {
                            input_tokens: input,
                            output_tokens: output + thinking,
                            cached_tokens: cached,
                            total_tokens: total,
                            estimated: false,
                            resumed: false,
                            delta_messages: 0,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    pub fn finalize(
        self,
        raw_fallback: &str,
        prompt_for_estimate: &str,
    ) -> Res<(String, Option<String>, Option<String>, TokenUsage)> {
        if !self.saw_json_event {
            let text = raw_fallback.trim_end_matches(['\r', '\n']);
            if text.trim().is_empty() {
                return Err("Antigravity returned no final text. A tool approval may have been denied in non-interactive mode; check the CLI log. No automatic retry was made.".into());
            }
            if text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
            {
                return Err("Unexpected terminal control codes in Antigravity output.".into());
            }
            let input = estimate_tokens(prompt_for_estimate);
            let output = estimate_tokens(text);
            return Ok((
                text.to_owned(),
                None,
                None,
                TokenUsage {
                    input_tokens: input,
                    output_tokens: output,
                    cached_tokens: 0,
                    total_tokens: input + output,
                    estimated: true,
                    resumed: false,
                    delta_messages: 0,
                },
            ));
        }

        let is_err_status = self
            .result_status
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("error"));
        if is_err_status {
            let detail = self
                .result_error
                .or(self.finished_reason)
                .unwrap_or_else(|| "Antigravity CLI reported a run error.".into());
            return Err(format!("Antigravity CLI error: {detail}"));
        }

        let candidate = self
            .final_response
            .filter(|s| !s.trim().is_empty())
            .or_else(|| (!self.streamed_text.trim().is_empty()).then_some(self.streamed_text));
        let text = candidate
            .map(|s| s.trim_end_matches(['\r', '\n']).to_string())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                if let Some(err) = self.result_error {
                    format!("Antigravity CLI error: {err}")
                } else {
                    "Antigravity returned no final text. A tool approval may have been denied in non-interactive mode; check the CLI log. No automatic retry was made.".into()
                }
            })?;

        let usage = self.usage.unwrap_or_else(|| {
            let input = estimate_tokens(prompt_for_estimate);
            let output = estimate_tokens(&text);
            TokenUsage {
                input_tokens: input,
                output_tokens: output,
                cached_tokens: 0,
                total_tokens: input + output,
                estimated: true,
                resumed: false,
                delta_messages: 0,
            }
        });
        Ok((text, self.model, self.session_id, usage))
    }
}

fn extract_acp_text(obj: &serde_json::Map<String, Value>) -> Option<&str> {
    if let Some(content) = obj.get("content") {
        if let Some(s) = content.as_str() {
            return (!s.is_empty()).then_some(s);
        }
        if let Some(s) = content.get("text").and_then(Value::as_str) {
            return (!s.is_empty()).then_some(s);
        }
    }
    for key in ["text", "delta"] {
        if let Some(s) = obj.get(key).and_then(Value::as_str) {
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

fn extract_acp_tool_output(update: &serde_json::Map<String, Value>) -> Option<String> {
    if let Some(raw_out) = update.get("rawOutput").filter(|v| !v.is_null()) {
        let text = stringify_value(raw_out);
        if !text.trim().is_empty() {
            return Some(text);
        }
    }
    if let Some(content) = update.get("content") {
        if let Some(arr) = content.as_array() {
            let mut parts = Vec::new();
            for item in arr {
                if let Some(s) = item.as_str() {
                    if !s.is_empty() {
                        parts.push(s.to_string());
                    }
                    continue;
                }
                let Some(obj) = item.as_object() else {
                    continue;
                };
                match obj.get("type").and_then(Value::as_str).unwrap_or("") {
                    "content" => {
                        if let Some(inner) = obj.get("content") {
                            let s = stringify_value(inner);
                            if !s.is_empty() {
                                parts.push(s);
                            }
                        }
                    }
                    "text" => {
                        if let Some(s) = obj.get("text").and_then(Value::as_str) {
                            if !s.is_empty() {
                                parts.push(s.to_string());
                            }
                        }
                    }
                    "diff" => {
                        if let Some(path) = obj.get("path").and_then(Value::as_str) {
                            parts.push(format!("Edited {path}"));
                        }
                    }
                    _ => {
                        let s = stringify_value(item);
                        if !s.is_empty() {
                            parts.push(s);
                        }
                    }
                }
            }
            if !parts.is_empty() {
                return Some(parts.join("\n"));
            }
        } else if !content.is_null() {
            let text = stringify_value(content);
            if !text.trim().is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn map_acp_tool_kind(acp_kind: Option<&str>, title: &str) -> &'static str {
    let by_name = classify_tool_kind(title);
    if matches!(by_name, "mcp" | "command" | "subagent") {
        return by_name;
    }
    match acp_kind.unwrap_or("").to_ascii_lowercase().as_str() {
        "execute" => "command",
        "edit" | "read" | "delete" | "move" => "file",
        "search" | "fetch" => "search",
        _ => by_name,
    }
}

fn parse_acp_usage(u: &serde_json::Map<String, Value>) -> Option<TokenUsage> {
    let input = u
        .get("inputTokens")
        .or_else(|| u.get("input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output = u
        .get("outputTokens")
        .or_else(|| u.get("output_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let thinking = u
        .get("thinkingTokens")
        .or_else(|| u.get("thinking_tokens"))
        .or_else(|| u.get("thoughtTokens"))
        .or_else(|| u.get("thought_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cached = u
        .get("cachedReadTokens")
        .or_else(|| u.get("cacheReadTokens"))
        .or_else(|| u.get("cache_read_tokens"))
        .or_else(|| u.get("cachedInputTokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total = u
        .get("totalTokens")
        .or_else(|| u.get("total_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(input + output + thinking);
    if input > 0 || output > 0 || thinking > 0 || cached > 0 || total > 0 {
        Some(TokenUsage {
            input_tokens: input,
            output_tokens: output + thinking,
            cached_tokens: cached,
            total_tokens: total,
            estimated: false,
            resumed: false,
            delta_messages: 0,
        })
    } else {
        None
    }
}

/// Strictly decide whether an ACP `session/request_permission` prompt targets an enabled
/// `tandem_peer` MCP tool for the current turn, returning the appropriate JSON-RPC response.
pub fn acp_permission_response(
    req_id: &Value,
    params: &Value,
    enabled_mcp_tools: &[&str],
) -> Value {
    let options = params
        .get("options")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let pick_option = |kinds: &[&str]| -> Option<String> {
        for wanted in kinds {
            for opt in &options {
                if opt.get("kind").and_then(Value::as_str) == Some(*wanted) {
                    if let Some(oid) = opt.get("optionId").and_then(Value::as_str) {
                        return Some(oid.to_string());
                    }
                }
            }
        }
        None
    };

    let allow = if enabled_mcp_tools.is_empty() {
        false
    } else if let Some(tc) = params.get("toolCall").and_then(Value::as_object) {
        let kind = tc
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(kind.as_str(), "execute" | "edit" | "delete" | "move") {
            false
        } else {
            let mut candidates: Vec<&str> = Vec::new();
            if let Some(t) = tc.get("title").and_then(Value::as_str) {
                candidates.push(t.trim());
            }
            if let Some(meta) = tc.get("_meta").and_then(Value::as_object) {
                for k in ["toolName", "tool_name", "name"] {
                    if let Some(s) = meta.get(k).and_then(Value::as_str) {
                        candidates.push(s.trim());
                    }
                }
                if let Some(ag) = meta.get("antigravity").and_then(Value::as_object) {
                    for k in ["toolName", "tool_name", "name"] {
                        if let Some(s) = ag.get(k).and_then(Value::as_str) {
                            candidates.push(s.trim());
                        }
                    }
                }
            }
            if let Some(ri) = tc.get("rawInput").and_then(Value::as_object) {
                if let Some(s) = ri
                    .get("ToolName")
                    .or_else(|| ri.get("tool_name"))
                    .or_else(|| ri.get("tool"))
                    .and_then(Value::as_str)
                {
                    let server = ri
                        .get("ServerName")
                        .or_else(|| ri.get("server_name"))
                        .or_else(|| ri.get("server"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if server == "tandem_peer" {
                        candidates.push(s.trim());
                    }
                }
            }
            candidates.into_iter().any(|cand| {
                let compact = cand
                    .replace(" / ", "/")
                    .replace(" : ", ":")
                    .replace(": ", ":");
                let trimmed = compact.trim();
                let normalized = trimmed
                    .strip_prefix("mcp__tandem_peer__")
                    .or_else(|| trimmed.strip_prefix("mcp_tandem_peer_"))
                    .or_else(|| trimmed.strip_prefix("tandem_peer/"))
                    .or_else(|| trimmed.strip_prefix("tandem_peer:"))
                    .or_else(|| trimmed.strip_prefix("tandem_peer."))
                    .or_else(|| {
                        trimmed
                            .strip_prefix("mcp(tandem_peer/")
                            .and_then(|s| s.strip_suffix(')'))
                    })
                    .unwrap_or(trimmed);
                enabled_mcp_tools.contains(&normalized)
            })
        }
    } else {
        false
    };

    if allow {
        if let Some(oid) = pick_option(&["allow_once"]) {
            return serde_json::json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "outcome": {
                        "outcome": "selected",
                        "optionId": oid
                    }
                }
            });
        }
    }

    if let Some(oid) = pick_option(&["reject_once"]) {
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "outcome": {
                    "outcome": "selected",
                    "optionId": oid
                }
            }
        })
    } else {
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "outcome": {
                    "outcome": "cancelled"
                }
            }
        })
    }
}

/// Incremental state tracker for `agy acp --stdio --sandbox` JSON-RPC notifications.
#[derive(Default)]
pub struct AntigravityAcpState {
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub streamed_text: String,
    pub usage: Option<TokenUsage>,
    tool_titles: std::collections::HashMap<String, String>,
    tool_kinds: std::collections::HashMap<String, String>,
    tool_has_detail: std::collections::HashSet<String>,
    last_tool_output_len: std::collections::HashMap<String, usize>,
}

impl AntigravityAcpState {
    pub fn extract_session_meta(&mut self, session_res: &Value, stream: &TurnStream) {
        if let Some(sid) = session_res
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() < 256)
        {
            self.session_id = Some(sid.to_string());
        }
        let model = session_res
            .get("models")
            .and_then(|m| m.get("currentModelId"))
            .and_then(Value::as_str)
            .or_else(|| {
                session_res
                    .get("configOptions")
                    .and_then(Value::as_array)
                    .and_then(|opts| {
                        opts.iter().find_map(|o| {
                            let id = o.get("id").and_then(Value::as_str).unwrap_or("");
                            let cat = o.get("category").and_then(Value::as_str).unwrap_or("");
                            if id == "model" || cat == "model" {
                                o.get("currentValue").and_then(Value::as_str)
                            } else {
                                None
                            }
                        })
                    })
            })
            .filter(|s| !s.is_empty() && s.len() < 256);
        if let Some(m) = model {
            self.model = Some(m.to_string());
            stream.set_model(m);
        }
    }

    pub fn extract_prompt_result(&mut self, res: &Value) {
        let usage_obj = res
            .get("usage")
            .and_then(Value::as_object)
            .or_else(|| {
                res.get("_meta")
                    .and_then(|m| m.get("antigravity"))
                    .and_then(|a| a.get("usage"))
                    .and_then(Value::as_object)
            })
            .or_else(|| {
                res.get("_meta")
                    .and_then(|m| m.get("usage"))
                    .and_then(Value::as_object)
            });
        if let Some(u) = usage_obj.and_then(parse_acp_usage) {
            self.usage = Some(u);
        }
    }

    pub fn handle_notification(&mut self, method: &str, params: &Value, stream: &TurnStream) {
        if method != "session/update" {
            return;
        }
        let Some(update) = params.get("update").and_then(Value::as_object) else {
            return;
        };
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .or_else(|| update.get("kind").and_then(Value::as_str))
            .unwrap_or("");

        match kind {
            "agent_thought_chunk" => {
                if let Some(text) = extract_acp_text(update) {
                    stream.push_thinking_delta(text);
                }
            }
            "agent_message_chunk" => {
                if let Some(text) = extract_acp_text(update) {
                    self.streamed_text.push_str(text);
                    stream.push_message_delta(text);
                }
            }
            "tool_call" | "tool_call_update" => {
                let raw_acp_kind = update.get("kind").and_then(Value::as_str);
                if raw_acp_kind.is_some_and(|k| k.eq_ignore_ascii_case("think")) {
                    if let Some(out) = extract_acp_tool_output(update) {
                        stream.push_thinking_delta(&out);
                    }
                    return;
                }
                let tool_call_id = update
                    .get("toolCallId")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("tool");
                let act_id = format!("agy-acp-{tool_call_id}");

                let incoming_title = update
                    .get("title")
                    .and_then(Value::as_str)
                    .or_else(|| update.get("name").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let title = if let Some(t) = incoming_title {
                    self.tool_titles
                        .insert(tool_call_id.to_string(), t.to_string());
                    t.to_string()
                } else {
                    self.tool_titles
                        .get(tool_call_id)
                        .cloned()
                        .unwrap_or_else(|| "tool".to_string())
                };

                let act_kind = if let Some(ak) = raw_acp_kind {
                    let mapped = map_acp_tool_kind(Some(ak), &title);
                    self.tool_kinds
                        .insert(tool_call_id.to_string(), mapped.to_string());
                    mapped
                } else if let Some(prev) = self.tool_kinds.get(tool_call_id) {
                    match prev.as_str() {
                        "command" => "command",
                        "mcp" => "mcp",
                        "file" => "file",
                        "search" => "search",
                        "subagent" => "subagent",
                        _ => map_acp_tool_kind(None, &title),
                    }
                } else {
                    let mapped = map_acp_tool_kind(None, &title);
                    self.tool_kinds
                        .insert(tool_call_id.to_string(), mapped.to_string());
                    mapped
                };

                let detail = summarize_tool_detail(&title, update.get("rawInput")).or_else(|| {
                    update
                        .get("locations")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(|loc| loc.get("path"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.trim().to_string())
                });

                let should_start = !stream.has_activity_id(&act_id)
                    || (detail.is_some() && !self.tool_has_detail.contains(tool_call_id));
                if detail.is_some() {
                    self.tool_has_detail.insert(tool_call_id.to_string());
                }
                if should_start {
                    stream.start_activity(&act_id, act_kind, &title, detail.as_deref());
                }

                let output = extract_acp_tool_output(update);
                if let Some(ref out_str) = output {
                    let prev_len = self.last_tool_output_len.get(&act_id).copied().unwrap_or(0);
                    if out_str.len() > prev_len {
                        if let Some(delta) = out_str.get(prev_len..) {
                            stream.append_activity_output(&act_id, delta);
                        }
                        self.last_tool_output_len
                            .insert(act_id.clone(), out_str.len());
                    }
                }

                if let Some(status_raw) = update.get("status").and_then(Value::as_str) {
                    if let Some(term) = map_terminal_status(status_raw) {
                        stream.complete_activity(&act_id, term, output.as_deref(), None, None);
                    }
                }
            }
            "usage_update" => {
                if let Some(u) = update
                    .get("usage")
                    .and_then(Value::as_object)
                    .and_then(parse_acp_usage)
                {
                    self.usage = Some(u);
                }
            }
            _ => {}
        }
    }
}

/// Incremental parser for `codex exec --json` JSONL events (also used as fallback when app-server is unavailable).
#[derive(Default)]
pub struct CodexExecStreamParser {
    pub answer: Option<String>,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub usage: Option<TokenUsage>,
    pub complete: bool,
    pub failed: Option<String>,
}

impl CodexExecStreamParser {
    pub fn process_line(
        &mut self,
        line: &str,
        stream: &TurnStream,
        resumed: bool,
        delta_messages: usize,
    ) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let kind = v["type"].as_str().unwrap_or("");
        if v["is_error"] == true || matches!(kind, "turn.failed" | "error") {
            let msg = v
                .get("message")
                .or_else(|| v.get("error").and_then(|e| e.get("message")))
                .and_then(Value::as_str)
                .unwrap_or("Provider returned an error. Check the interactive CLI.");
            self.failed = Some(msg.to_string());
            return;
        }
        if kind == "thread.started" {
            if let Some(tid) = v["thread_id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() < 256)
            {
                self.session_id = Some(tid.to_string());
            }
        }
        if let Some(m) = v["model"].as_str().filter(|m| m.len() < 256) {
            self.model = Some(m.to_string());
            stream.set_model(m);
        }

        if matches!(kind, "item.started" | "item.updated" | "item.completed") {
            if let Some(item) = v.get("item").and_then(Value::as_object) {
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                let item_id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("codex-item");
                let act_id = format!("codex-{item_id}");

                match item_type {
                    "reasoning" => {
                        if let Some(text) = item.get("text").and_then(Value::as_str) {
                            stream.push_thinking_snapshot(text);
                        } else if let Some(summary) = item.get("summary").and_then(Value::as_array)
                        {
                            let joined = summary
                                .iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join("\n");
                            if !joined.is_empty() {
                                stream.push_thinking_snapshot(&joined);
                            }
                        }
                    }
                    "agent_message" => {
                        if let Some(text) = item.get("text").and_then(Value::as_str) {
                            stream.push_message_snapshot(text);
                            if kind == "item.completed" {
                                self.answer = Some(text.to_string());
                            }
                        }
                    }
                    "command_execution" => {
                        let cmd_str = item
                            .get("command")
                            .and_then(Value::as_str)
                            .unwrap_or("command");
                        let detail = format!("$ {cmd_str}");
                        stream.start_activity(&act_id, "command", "Shell command", Some(&detail));
                        if let Some(out) = item.get("aggregated_output").and_then(Value::as_str) {
                            if kind == "item.completed" {
                                let exit_code = item
                                    .get("exit_code")
                                    .and_then(Value::as_i64)
                                    .map(|x| x as i32);
                                let status = item
                                    .get("status")
                                    .and_then(Value::as_str)
                                    .and_then(map_terminal_status)
                                    .unwrap_or_else(|| {
                                        if exit_code.unwrap_or(0) == 0 {
                                            "succeeded"
                                        } else {
                                            "failed"
                                        }
                                    });
                                stream.complete_activity(
                                    &act_id,
                                    status,
                                    Some(out),
                                    exit_code,
                                    None,
                                );
                            } else if !out.is_empty() {
                                stream.append_activity_output(&act_id, out);
                            }
                        } else if kind == "item.completed" {
                            let exit_code = item
                                .get("exit_code")
                                .and_then(Value::as_i64)
                                .map(|x| x as i32);
                            let status = if exit_code.unwrap_or(0) == 0 {
                                "succeeded"
                            } else {
                                "failed"
                            };
                            stream.complete_activity(&act_id, status, None, exit_code, None);
                        }
                    }
                    "mcp_tool_call" => {
                        let server = item.get("server").and_then(Value::as_str).unwrap_or("mcp");
                        let tool = item.get("tool").and_then(Value::as_str).unwrap_or("call");
                        let title = format!("{server}/{tool}");
                        let detail = summarize_tool_detail(tool, item.get("arguments"));
                        stream.start_activity(&act_id, "mcp", &title, detail.as_deref());
                        if kind == "item.completed" {
                            let has_err = item.get("error").is_some_and(|e| !e.is_null());
                            let status = if has_err { "failed" } else { "succeeded" };
                            let out = item
                                .get("error")
                                .filter(|e| !e.is_null())
                                .or_else(|| item.get("result"))
                                .map(stringify_value);
                            stream.complete_activity(&act_id, status, out.as_deref(), None, None);
                        }
                    }
                    "file_change" => {
                        let paths = item
                            .get("changes")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|c| c.get("path").and_then(Value::as_str))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .filter(|s| !s.is_empty());
                        stream.start_activity(&act_id, "file", "File changes", paths.as_deref());
                        if kind == "item.completed" {
                            let status = item
                                .get("status")
                                .and_then(Value::as_str)
                                .and_then(map_terminal_status)
                                .unwrap_or("succeeded");
                            stream.complete_activity(&act_id, status, paths.as_deref(), None, None);
                        }
                    }
                    _ => {}
                }
            }
        }

        if kind == "turn.completed" {
            self.complete = true;
            if let Some(u) = v.get("usage").and_then(Value::as_object) {
                let input = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                let cached = u
                    .get("cached_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let output = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                if input > 0 || output > 0 || cached > 0 {
                    self.usage = Some(TokenUsage {
                        input_tokens: input,
                        output_tokens: output,
                        cached_tokens: cached,
                        total_tokens: input + output,
                        estimated: false,
                        resumed,
                        delta_messages: if resumed { delta_messages } else { 0 },
                    });
                }
            }
        }
    }
}

/// Handle a single `codex app-server` v2 JSON-RPC notification into `TurnStream`.
#[derive(Default)]
pub struct CodexAppServerState {
    pub thread_id: Option<String>,
    pub model: Option<String>,
    pub streamed_text: String,
    pub last_agent_message: Option<String>,
    pub usage: Option<TokenUsage>,
    pub turn_completed: bool,
    pub turn_error: Option<String>,
    pub reasoning_items_streamed: std::collections::HashSet<String>,
    pub reasoning_summary_items_streamed: std::collections::HashSet<String>,
    pub reasoning_has_output: bool,
    pub agent_items_streamed: std::collections::HashSet<String>,
}

fn join_reasoning_array(val: Option<&Value>) -> String {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|entry| {
                    entry
                        .as_str()
                        .or_else(|| entry.get("text").and_then(Value::as_str))
                })
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default()
}

impl CodexAppServerState {
    pub fn handle_notification(
        &mut self,
        method: &str,
        params: &Value,
        stream: &TurnStream,
        resumed: bool,
        delta_messages: usize,
    ) {
        match method {
            "item/reasoning/summaryPartAdded" => {
                let summary_idx = params
                    .get("summaryIndex")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                if summary_idx > 0 && self.reasoning_has_output {
                    stream.push_thinking_delta("\n\n");
                }
            }
            "item/reasoning/summaryTextDelta" => {
                if let Some(item_id) = params.get("itemId").and_then(Value::as_str) {
                    self.reasoning_items_streamed.insert(item_id.to_string());
                    self.reasoning_summary_items_streamed
                        .insert(item_id.to_string());
                }
                if let Some(delta) = params.get("delta").and_then(Value::as_str) {
                    if !delta.is_empty() {
                        self.reasoning_has_output = true;
                        stream.push_thinking_delta(delta);
                    }
                }
            }
            "item/reasoning/textDelta" => {
                let item_id = params.get("itemId").and_then(Value::as_str);
                if let Some(id) = item_id {
                    if self.reasoning_summary_items_streamed.contains(id) {
                        return;
                    }
                    self.reasoning_items_streamed.insert(id.to_string());
                }
                if let Some(delta) = params.get("delta").and_then(Value::as_str) {
                    if !delta.is_empty() {
                        self.reasoning_has_output = true;
                        stream.push_thinking_delta(delta);
                    }
                }
            }
            "item/agentMessage/delta" => {
                if let Some(item_id) = params.get("itemId").and_then(Value::as_str) {
                    self.agent_items_streamed.insert(item_id.to_string());
                }
                if let Some(delta) = params.get("delta").and_then(Value::as_str) {
                    self.streamed_text.push_str(delta);
                    stream.push_message_delta(delta);
                }
            }
            "item/commandExecution/outputDelta" => {
                if let (Some(item_id), Some(delta)) = (
                    params.get("itemId").and_then(Value::as_str),
                    params.get("delta").and_then(Value::as_str),
                ) {
                    stream.append_activity_output(&format!("codex-{item_id}"), delta);
                }
            }
            "item/mcpToolCall/progress" => {
                if let (Some(item_id), Some(msg)) = (
                    params.get("itemId").and_then(Value::as_str),
                    params.get("message").and_then(Value::as_str),
                ) {
                    stream.append_activity_output(&format!("codex-{item_id}"), &format!("{msg}\n"));
                }
            }
            "item/started" => {
                if let Some(item) = params.get("item").and_then(Value::as_object) {
                    self.handle_item_started(item, stream);
                }
            }
            "item/completed" => {
                if let Some(item) = params.get("item").and_then(Value::as_object) {
                    self.handle_item_completed(item, stream);
                }
            }
            "thread/tokenUsage/updated" => {
                let breakdown = params
                    .get("tokenUsage")
                    .and_then(|tu| tu.get("last").or_else(|| tu.get("total")))
                    .and_then(Value::as_object);
                if let Some(u) = breakdown {
                    let input = u.get("inputTokens").and_then(Value::as_u64).unwrap_or(0);
                    let cached = u
                        .get("cachedInputTokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let output = u.get("outputTokens").and_then(Value::as_u64).unwrap_or(0);
                    let total = u
                        .get("totalTokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(input + output);
                    if input > 0 || output > 0 || cached > 0 || total > 0 {
                        self.usage = Some(TokenUsage {
                            input_tokens: input,
                            output_tokens: output,
                            cached_tokens: cached,
                            total_tokens: total,
                            estimated: false,
                            resumed,
                            delta_messages: if resumed { delta_messages } else { 0 },
                        });
                    }
                }
            }
            "turn/completed" => {
                self.turn_completed = true;
                if let Some(turn) = params.get("turn").and_then(Value::as_object) {
                    let status = turn.get("status").and_then(Value::as_str).unwrap_or("");
                    if matches!(status, "failed" | "interrupted") {
                        let msg = turn
                            .get("error")
                            .and_then(|e| e.get("message"))
                            .and_then(Value::as_str)
                            .unwrap_or("Codex turn failed.");
                        self.turn_error = Some(msg.to_string());
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_item_started(&mut self, item: &serde_json::Map<String, Value>, stream: &TurnStream) {
        let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
        let item_id = item.get("id").and_then(Value::as_str).unwrap_or("item");
        let act_id = format!("codex-{item_id}");
        match item_type {
            "commandExecution" => {
                let cmd_str = item
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or("command");
                stream.start_activity(
                    &act_id,
                    "command",
                    "Shell command",
                    Some(&format!("$ {cmd_str}")),
                );
            }
            "mcpToolCall" => {
                let server = item.get("server").and_then(Value::as_str).unwrap_or("mcp");
                let tool = item.get("tool").and_then(Value::as_str).unwrap_or("tool");
                let title = format!("{server}/{tool}");
                let detail = summarize_tool_detail(tool, item.get("arguments"));
                stream.start_activity(&act_id, "mcp", &title, detail.as_deref());
            }
            "fileChange" => {
                let paths = item
                    .get("changes")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|c| c.get("path").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .filter(|s| !s.is_empty());
                stream.start_activity(&act_id, "file", "File changes", paths.as_deref());
            }
            "webSearch" => {
                let query = item.get("query").and_then(Value::as_str);
                stream.start_activity(&act_id, "search", "Web search", query);
            }
            "dynamicToolCall" | "collabAgentToolCall" => {
                let tool = item
                    .get("tool")
                    .and_then(Value::as_str)
                    .unwrap_or(item_type);
                let kind = if item_type == "collabAgentToolCall" {
                    "subagent"
                } else {
                    "tool"
                };
                let detail = item
                    .get("prompt")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| summarize_tool_detail(tool, item.get("arguments")));
                stream.start_activity(&act_id, kind, tool, detail.as_deref());
            }
            _ => {}
        }
    }

    fn handle_item_completed(
        &mut self,
        item: &serde_json::Map<String, Value>,
        stream: &TurnStream,
    ) {
        let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
        let item_id = item.get("id").and_then(Value::as_str).unwrap_or("item");
        let act_id = format!("codex-{item_id}");
        match item_type {
            "agentMessage" => {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    self.last_agent_message = Some(text.to_string());
                    if !self.agent_items_streamed.contains(item_id) {
                        stream.push_message_snapshot(text);
                    }
                }
            }
            "reasoning" => {
                if !self.reasoning_items_streamed.contains(item_id) {
                    let summary = join_reasoning_array(item.get("summary"));
                    let parts = if !summary.is_empty() {
                        summary
                    } else {
                        join_reasoning_array(item.get("content"))
                    };
                    if !parts.is_empty() {
                        self.reasoning_has_output = true;
                        stream.push_thinking_snapshot(&parts);
                    }
                }
            }
            "commandExecution" => {
                let exit_code = item
                    .get("exitCode")
                    .and_then(Value::as_i64)
                    .map(|x| x as i32);
                let duration_ms = item.get("durationMs").and_then(Value::as_u64);
                let out = item.get("aggregatedOutput").and_then(Value::as_str);
                let status = item
                    .get("status")
                    .and_then(Value::as_str)
                    .and_then(map_terminal_status)
                    .unwrap_or_else(|| {
                        if exit_code.unwrap_or(0) == 0 {
                            "succeeded"
                        } else {
                            "failed"
                        }
                    });
                stream.complete_activity(&act_id, status, out, exit_code, duration_ms);
            }
            "mcpToolCall" => {
                let duration_ms = item.get("durationMs").and_then(Value::as_u64);
                let has_err = item.get("error").is_some_and(|e| !e.is_null());
                let status = item
                    .get("status")
                    .and_then(Value::as_str)
                    .and_then(map_terminal_status)
                    .unwrap_or(if has_err { "failed" } else { "succeeded" });
                let out = item
                    .get("error")
                    .filter(|e| !e.is_null())
                    .or_else(|| item.get("result"))
                    .map(stringify_value);
                stream.complete_activity(&act_id, status, out.as_deref(), None, duration_ms);
            }
            "fileChange" => {
                let status = item
                    .get("status")
                    .and_then(Value::as_str)
                    .and_then(map_terminal_status)
                    .unwrap_or("succeeded");
                let summary = item.get("changes").and_then(Value::as_array).map(|arr| {
                    arr.iter()
                        .filter_map(|c| c.get("path").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n")
                });
                stream.complete_activity(&act_id, status, summary.as_deref(), None, None);
            }
            "webSearch" | "dynamicToolCall" | "collabAgentToolCall" => {
                let duration_ms = item.get("durationMs").and_then(Value::as_u64);
                let status = item
                    .get("status")
                    .and_then(Value::as_str)
                    .and_then(map_terminal_status)
                    .unwrap_or("succeeded");
                let out = item
                    .get("contentItems")
                    .or_else(|| item.get("results"))
                    .map(stringify_value);
                stream.complete_activity(&act_id, status, out.as_deref(), None, duration_ms);
            }
            _ => {}
        }
    }
}

/// Incremental parser for `claude -p --output-format stream-json --verbose --include-partial-messages`.
#[derive(Default)]
pub struct ClaudeStreamParser {
    pub text: Option<String>,
    pub streamed_text: String,
    pub saw_text_delta: bool,
    pub saw_thinking_delta: bool,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub usage: Option<TokenUsage>,
    pub is_error: bool,
}

impl ClaudeStreamParser {
    pub fn process_line(
        &mut self,
        line: &str,
        stream: &TurnStream,
        resumed: bool,
        delta_messages: usize,
    ) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if v["is_error"] == true {
            self.is_error = true;
        }
        if let Some(sid) = v["session_id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() < 256)
        {
            self.session_id = Some(sid.to_string());
        }
        if let Some(m) = v["model"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() < 256)
        {
            self.model = Some(m.to_string());
            stream.set_model(m);
        } else if let Some(first_model) = v["modelUsage"]
            .as_object()
            .and_then(|map| map.keys().next())
            .filter(|s| s.len() < 256)
        {
            self.model = Some(first_model.clone());
            stream.set_model(first_model);
        }

        let kind = v["type"].as_str().unwrap_or("");
        match kind {
            "stream_event" => {
                let Some(ev) = v.get("event").and_then(Value::as_object) else {
                    return;
                };
                let ev_type = ev.get("type").and_then(Value::as_str).unwrap_or("");
                if ev_type == "content_block_start" {
                    if let Some(cb) = ev.get("content_block").and_then(Value::as_object) {
                        if cb.get("type").and_then(Value::as_str) == Some("tool_use") {
                            let id = cb.get("id").and_then(Value::as_str).unwrap_or("tool");
                            let name = cb.get("name").and_then(Value::as_str).unwrap_or("tool");
                            stream.start_activity(
                                &format!("claude-{id}"),
                                classify_tool_kind(name),
                                name,
                                None,
                            );
                        }
                    }
                } else if ev_type == "content_block_delta" {
                    if let Some(delta) = ev.get("delta").and_then(Value::as_object) {
                        match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                            "thinking_delta" => {
                                if let Some(th) = delta.get("thinking").and_then(Value::as_str) {
                                    self.saw_thinking_delta = true;
                                    stream.push_thinking_delta(th);
                                }
                            }
                            "text_delta" => {
                                if let Some(tx) = delta.get("text").and_then(Value::as_str) {
                                    self.saw_text_delta = true;
                                    self.streamed_text.push_str(tx);
                                    stream.push_message_delta(tx);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            "assistant" => {
                if let Some(blocks) = v
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for block in blocks {
                        match block.get("type").and_then(Value::as_str).unwrap_or("") {
                            "thinking" => {
                                if !self.saw_thinking_delta {
                                    if let Some(th) = block.get("thinking").and_then(Value::as_str)
                                    {
                                        stream.push_thinking_snapshot(th);
                                    }
                                }
                            }
                            "tool_use" => {
                                let id = block.get("id").and_then(Value::as_str).unwrap_or("tool");
                                let name =
                                    block.get("name").and_then(Value::as_str).unwrap_or("tool");
                                let detail = summarize_tool_detail(name, block.get("input"));
                                stream.start_activity(
                                    &format!("claude-{id}"),
                                    classify_tool_kind(name),
                                    name,
                                    detail.as_deref(),
                                );
                            }
                            "text" => {
                                if let Some(tx) = block.get("text").and_then(Value::as_str) {
                                    if !self.saw_text_delta && !tx.is_empty() {
                                        self.streamed_text = tx.to_string();
                                        stream.push_message_snapshot(tx);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            "user" => {
                if let Some(blocks) = v
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for block in blocks {
                        if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                            if let Some(id) = block.get("tool_use_id").and_then(Value::as_str) {
                                let is_err = block
                                    .get("is_error")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false);
                                let out = block.get("content").map(stringify_value);
                                stream.complete_activity(
                                    &format!("claude-{id}"),
                                    if is_err { "failed" } else { "succeeded" },
                                    out.as_deref(),
                                    None,
                                    None,
                                );
                            }
                        }
                    }
                }
            }
            "result" => {
                if let Some(res) = v["result"].as_str().filter(|s| !s.trim().is_empty()) {
                    self.text = Some(res.to_string());
                    if !self.saw_text_delta {
                        stream.push_message_snapshot(res);
                    }
                }
            }
            _ => {
                if let Some(res) = v["result"].as_str().filter(|s| !s.trim().is_empty()) {
                    self.text = Some(res.to_string());
                }
            }
        }

        if let Some(u) = v.get("usage").and_then(Value::as_object) {
            let input = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
            let cached = u
                .get("cache_read_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
            if input > 0 || output > 0 || cached > 0 {
                self.usage = Some(TokenUsage {
                    input_tokens: input,
                    output_tokens: output,
                    cached_tokens: cached,
                    total_tokens: input + output,
                    estimated: false,
                    resumed,
                    delta_messages: if resumed { delta_messages } else { 0 },
                });
            }
        }
    }
}

/// Incremental `<think>...</think>` tag splitter for streaming local Ollama stdout chunks.
#[derive(Default)]
pub struct OllamaThinkSplitter {
    in_think: bool,
    pending: String,
    pub answer: String,
}

impl OllamaThinkSplitter {
    pub fn push_chunk(&mut self, chunk: &str, stream: &TurnStream) {
        self.pending.push_str(chunk);
        loop {
            if !self.in_think {
                if let Some(idx) = self.pending.find("<think>") {
                    let before = &self.pending[..idx];
                    if !before.is_empty() {
                        self.answer.push_str(before);
                        stream.push_message_delta(before);
                    }
                    self.pending.drain(..idx + "<think>".len());
                    self.in_think = true;
                    continue;
                }
                // Hold back up to 6 bytes in case `<think>` is split across chunks.
                let keep = self.pending.len().saturating_sub(6);
                let cut = self.pending.floor_char_boundary(keep);
                if cut > 0 {
                    let safe = self.pending[..cut].to_string();
                    self.pending.drain(..cut);
                    self.answer.push_str(&safe);
                    stream.push_message_delta(&safe);
                }
                break;
            } else {
                if let Some(idx) = self.pending.find("</think>") {
                    let thought = &self.pending[..idx];
                    if !thought.is_empty() {
                        stream.push_thinking_delta(thought);
                    }
                    self.pending.drain(..idx + "</think>".len());
                    self.in_think = false;
                    continue;
                }
                let keep = self.pending.len().saturating_sub(7);
                let cut = self.pending.floor_char_boundary(keep);
                if cut > 0 {
                    let safe = self.pending[..cut].to_string();
                    self.pending.drain(..cut);
                    stream.push_thinking_delta(&safe);
                }
                break;
            }
        }
    }

    pub fn finish(&mut self, stream: &TurnStream) -> String {
        if !self.pending.is_empty() {
            let tail = std::mem::take(&mut self.pending);
            if self.in_think {
                stream.push_thinking_delta(&tail);
            } else {
                self.answer.push_str(&tail);
                stream.push_message_delta(&tail);
            }
        }
        self.answer
            .trim_start_matches(['\r', '\n'])
            .trim_end()
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn antigravity_stream_json_parses_thinking_commands_deltas_and_usage() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let cap = events.clone();
        let stream = TurnStream::new(
            "/ws".into(),
            "c1".into(),
            "t1".into(),
            "r1".into(),
            "gemini".into(),
            Arc::new(move |ev| cap.lock().unwrap().push(ev)),
        );
        let mut parser = AntigravityStreamParser::default();
        let lines = [
            r#"{"event":"init","conversation_id":"conv-1","init":{"model":"gemini-3-pro","permission_mode":"auto"}}"#,
            r#"{"event":"step_update","step_update":{"step_index":1,"state":"running","step_type":"thinking","text_delta":"Checking tests first..."}}"#,
            r#"{"event":"step_update","step_update":{"step_index":2,"state":"running","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"cargo test --locked"}}}}"#,
            r#"{"event":"step_update","step_update":{"step_index":2,"state":"done","step_type":"tool","tool_name":"run_command","duration_seconds":1.25,"tool_info":{"name":"run_command","parameters":{"CommandLine":"cargo test --locked"},"output":"45 passed"}}}"#,
            r#"{"event":"step_update","step_update":{"step_index":3,"state":"running","step_type":"response","text_delta":"All "}}"#,
            r#"{"event":"step_update","step_update":{"step_index":3,"state":"done","step_type":"response","text_delta":"good!"}}"#,
            r#"{"event":"result","conversation_id":"conv-1","result":{"conversation_id":"conv-1","status":"SUCCESS","response":"All good!","duration_seconds":2.0,"num_turns":1,"usage":{"input_tokens":100,"output_tokens":20,"thinking_tokens":15,"cache_read_tokens":40,"total_tokens":135}}}"#,
        ];
        for line in lines {
            parser.process_line(line, &stream);
        }
        let (text, model, sid, usage) = parser.finalize("", "prompt").unwrap();
        assert_eq!(text, "All good!");
        assert_eq!(model.as_deref(), Some("gemini-3-pro"));
        assert_eq!(sid.as_deref(), Some("conv-1"));
        assert_eq!(usage.input_tokens, 100);
        assert_eq!(usage.output_tokens, 35);
        assert_eq!(usage.cached_tokens, 40);
        assert!(!usage.estimated);

        let (thinking, acts) = stream.snapshot();
        assert_eq!(thinking, "Checking tests first...");
        assert_eq!(acts.len(), 1);
        assert_eq!(acts[0].kind, "command");
        assert_eq!(acts[0].detail.as_deref(), Some("$ cargo test --locked"));
        assert_eq!(acts[0].output, "45 passed");
        assert_eq!(acts[0].status, "succeeded");
        assert_eq!(acts[0].duration_ms, Some(1250));
    }

    #[test]
    fn codex_app_server_notifications_stream_reasoning_commands_and_text() {
        let stream = TurnStream::noop();
        let mut st = CodexAppServerState::default();
        st.handle_notification(
            "item/reasoning/summaryTextDelta",
            &serde_json::json!({"itemId":"r1","delta":"Inspecting repo"}),
            &stream,
            false,
            0,
        );
        st.handle_notification(
            "item/started",
            &serde_json::json!({"item":{"type":"commandExecution","id":"c1","command":"npm test"}}),
            &stream,
            false,
            0,
        );
        st.handle_notification(
            "item/commandExecution/outputDelta",
            &serde_json::json!({"itemId":"c1","delta":"51 passed\n"}),
            &stream,
            false,
            0,
        );
        st.handle_notification(
            "item/completed",
            &serde_json::json!({"item":{"type":"commandExecution","id":"c1","exitCode":0,"durationMs":340,"status":"completed"}}),
            &stream,
            false,
            0,
        );
        st.handle_notification(
            "item/agentMessage/delta",
            &serde_json::json!({"itemId":"m1","delta":"Done!"}),
            &stream,
            false,
            0,
        );
        st.handle_notification(
            "turn/completed",
            &serde_json::json!({"turn":{"status":"completed"}}),
            &stream,
            false,
            0,
        );

        let (thinking, acts) = stream.snapshot();
        assert_eq!(thinking, "Inspecting repo");
        assert_eq!(acts.len(), 1);
        assert_eq!(acts[0].detail.as_deref(), Some("$ npm test"));
        assert_eq!(acts[0].output, "51 passed\n");
        assert_eq!(acts[0].exit_code, Some(0));
        assert_eq!(st.streamed_text, "Done!");
        assert!(st.turn_completed);
    }

    #[test]
    fn claude_stream_json_deduplicates_final_message_and_tracks_tools() {
        let stream = TurnStream::noop();
        let mut parser = ClaudeStreamParser::default();
        for line in [
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"Step 1"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"tu1","name":"Bash"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu1","name":"Bash","input":{"command":"ls -la"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tu1","content":"Cargo.toml"}]}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Found Cargo.toml"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Found Cargo.toml"}]}}"#,
            r#"{"type":"result","is_error":false,"result":"Found Cargo.toml","session_id":"cl-1"}"#,
        ] {
            parser.process_line(line, &stream, false, 0);
        }
        let (thinking, acts) = stream.snapshot();
        assert_eq!(thinking, "Step 1");
        assert_eq!(acts.len(), 1);
        assert_eq!(acts[0].detail.as_deref(), Some("$ ls -la"));
        assert_eq!(acts[0].output, "Cargo.toml");
        assert_eq!(stream.streamed_body(), "Found Cargo.toml");
    }

    #[test]
    fn ollama_think_splitter_handles_split_tags() {
        let stream = TurnStream::noop();
        let mut split = OllamaThinkSplitter::default();
        for chunk in ["<thi", "nk>Plan", " A</th", "ink>\nHello ", "world"] {
            split.push_chunk(chunk, &stream);
        }
        let ans = split.finish(&stream);
        let (thinking, _) = stream.snapshot();
        assert_eq!(thinking, "Plan A");
        assert_eq!(ans, "Hello world");
    }

    #[test]
    fn antigravity_acp_streams_thoughts_tools_and_message_deltas() {
        let stream = TurnStream::noop();
        let mut st = AntigravityAcpState::default();
        st.extract_session_meta(
            &serde_json::json!({
                "sessionId": "acp-sess-1",
                "models": { "currentModelId": "gemini-4-neon" }
            }),
            &stream,
        );
        st.handle_notification(
            "session/update",
            &serde_json::json!({
                "sessionId": "acp-sess-1",
                "update": {
                    "sessionUpdate": "agent_thought_chunk",
                    "content": { "type": "text", "text": "Let me inspect markdown.ts first. " }
                }
            }),
            &stream,
        );
        st.handle_notification(
            "session/update",
            &serde_json::json!({
                "sessionId": "acp-sess-1",
                "update": {
                    "sessionUpdate": "agent_thought_chunk",
                    "content": { "type": "text", "text": "Found the loop!" }
                }
            }),
            &stream,
        );
        st.handle_notification(
            "session/update",
            &serde_json::json!({
                "sessionId": "acp-sess-1",
                "update": {
                    "sessionUpdate": "tool_call",
                    "toolCallId": "tc-1",
                    "title": "run_command",
                    "kind": "execute",
                    "status": "in_progress",
                    "rawInput": { "CommandLine": "npm test" }
                }
            }),
            &stream,
        );
        st.handle_notification(
            "session/update",
            &serde_json::json!({
                "sessionId": "acp-sess-1",
                "update": {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": "tc-1",
                    "status": "completed",
                    "rawOutput": "54 passed"
                }
            }),
            &stream,
        );
        st.handle_notification(
            "session/update",
            &serde_json::json!({
                "sessionId": "acp-sess-1",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": { "type": "text", "text": "Fixed " }
                }
            }),
            &stream,
        );
        st.handle_notification(
            "session/update",
            &serde_json::json!({
                "sessionId": "acp-sess-1",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": { "type": "text", "text": "the leak!" }
                }
            }),
            &stream,
        );
        st.extract_prompt_result(&serde_json::json!({
            "stopReason": "end_turn",
            "_meta": {
                "antigravity": {
                    "usage": {
                        "inputTokens": 200,
                        "outputTokens": 40,
                        "thinkingTokens": 60,
                        "cachedReadTokens": 50,
                        "totalTokens": 300
                    }
                }
            }
        }));

        let (thinking, acts) = stream.snapshot();
        assert_eq!(
            thinking,
            "Let me inspect markdown.ts first. Found the loop!"
        );
        assert_eq!(acts.len(), 1);
        assert_eq!(acts[0].kind, "command");
        assert_eq!(acts[0].detail.as_deref(), Some("$ npm test"));
        assert_eq!(acts[0].output, "54 passed");
        assert_eq!(acts[0].status, "succeeded");
        assert_eq!(st.streamed_text, "Fixed the leak!");
        assert_eq!(st.model.as_deref(), Some("gemini-4-neon"));
        let u = st.usage.unwrap();
        assert_eq!(
            (
                u.input_tokens,
                u.output_tokens,
                u.cached_tokens,
                u.total_tokens
            ),
            (200, 100, 50, 300)
        );
    }

    #[test]
    fn acp_permission_only_approves_enabled_tandem_mcp_tools() {
        let enabled = &["tvp_batch", "browser_open"];
        let allow_req = serde_json::json!({
            "toolCall": { "title": "tandem_peer/tvp_batch", "kind": "other" },
            "options": [
                { "optionId": "allow-1", "kind": "allow_once" },
                { "optionId": "reject-1", "kind": "reject_once" }
            ]
        });
        let resp = acp_permission_response(&serde_json::json!(9), &allow_req, enabled);
        assert_eq!(resp["result"]["outcome"]["optionId"], "allow-1");

        // Shell command mentioning tvp_batch must NEVER be auto-approved.
        let shell_req = serde_json::json!({
            "toolCall": { "title": "tvp_batch", "kind": "execute" },
            "options": [
                { "optionId": "allow-1", "kind": "allow_once" },
                { "optionId": "reject-1", "kind": "reject_once" }
            ]
        });
        let denied = acp_permission_response(&serde_json::json!(10), &shell_req, enabled);
        assert_eq!(denied["result"]["outcome"]["optionId"], "reject-1");

        // Non-enabled tool must be rejected.
        let other_req = serde_json::json!({
            "toolCall": { "title": "tandem_peer/invoke_peer", "kind": "other" },
            "options": [
                { "optionId": "allow-1", "kind": "allow_once" },
                { "optionId": "reject-1", "kind": "reject_once" }
            ]
        });
        let denied2 = acp_permission_response(&serde_json::json!(11), &other_req, enabled);
        assert_eq!(denied2["result"]["outcome"]["optionId"], "reject-1");

        // Spaced server/tool title format for enabled tool should still match.
        let spaced_req = serde_json::json!({
            "toolCall": { "title": "tandem_peer / tvp_batch", "kind": "other" },
            "options": [
                { "optionId": "allow-1", "kind": "allow_once" },
                { "optionId": "reject-1", "kind": "reject_once" }
            ]
        });
        let allowed_spaced = acp_permission_response(&serde_json::json!(12), &spaced_req, enabled);
        assert_eq!(allowed_spaced["result"]["outcome"]["optionId"], "allow-1");
    }

    #[test]
    fn codex_app_server_reasoning_handles_multi_part_summaries_and_empty_summary_content_fallback()
    {
        let stream = TurnStream::noop();
        let mut st = CodexAppServerState::default();
        st.handle_notification(
            "item/reasoning/summaryPartAdded",
            &serde_json::json!({"itemId":"r1","summaryIndex":0}),
            &stream,
            false,
            0,
        );
        st.handle_notification(
            "item/reasoning/summaryTextDelta",
            &serde_json::json!({"itemId":"r1","summaryIndex":0,"delta":"First thought."}),
            &stream,
            false,
            0,
        );
        st.handle_notification(
            "item/reasoning/summaryPartAdded",
            &serde_json::json!({"itemId":"r1","summaryIndex":1}),
            &stream,
            false,
            0,
        );
        st.handle_notification(
            "item/reasoning/summaryTextDelta",
            &serde_json::json!({"itemId":"r1","summaryIndex":1,"delta":"Second thought."}),
            &stream,
            false,
            0,
        );
        // Raw textDelta for same item already streamed via summary must not duplicate.
        st.handle_notification(
            "item/reasoning/textDelta",
            &serde_json::json!({"itemId":"r1","contentIndex":0,"delta":"Duplicate raw"}),
            &stream,
            false,
            0,
        );
        // Second reasoning item with empty summary array must fall back to content array.
        st.handle_notification(
            "item/completed",
            &serde_json::json!({
                "item": {
                    "type": "reasoning",
                    "id": "r2",
                    "summary": [],
                    "content": ["Fallback reasoning content"]
                }
            }),
            &stream,
            false,
            0,
        );

        let (thinking, _) = stream.snapshot();
        assert_eq!(
            thinking,
            "First thought.\n\nSecond thought.\nFallback reasoning content"
        );
    }
}
