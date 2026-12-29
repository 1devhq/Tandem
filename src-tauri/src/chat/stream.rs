use super::history::{now, TurnActivity};
use serde::Serialize;
use std::sync::{Arc, Mutex};

const MAX_THINKING_BYTES: usize = 64 * 1024;
const MAX_ACTIVITIES: usize = 128;
const MAX_ACTIVITY_OUTPUT_BYTES: usize = 16 * 1024;
const MAX_DETAIL_BYTES: usize = 1024;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnStreamEvent {
    pub workspace: String,
    pub chat_id: String,
    pub turn_id: String,
    pub request_id: String,
    pub author: String,
    pub seq: u64,
    pub timestamp: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<TurnActivity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub type StreamEmitFn = Arc<dyn Fn(TurnStreamEvent) + Send + Sync>;

/// Redact likely credentials/tokens before displaying in UI or persisting to SQLite.
pub fn redact_secrets(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        // Redact Bearer tokens
        if let Some(pos) = find_ascii_case_insensitive(rest, "bearer ") {
            out.push_str(&rest[..pos + 7]);
            let after = &rest[pos + 7..];
            let tok_len = after
                .bytes()
                .take_while(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/' | b'=')
                })
                .count();
            if tok_len >= 12 {
                out.push_str("[REDACTED]");
                rest = &after[tok_len..];
            } else {
                out.push_str(&after[..tok_len]);
                rest = &after[tok_len..];
            }
            continue;
        }
        out.push_str(rest);
        break;
    }

    let mut stage2 = redact_prefixed_tokens(&out);
    stage2 = redact_key_value_secrets(&stage2);
    stage2
}

fn find_ascii_case_insensitive(haystack: &str, needle_lower: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle_lower.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return None;
    }
    for i in 0..=hb.len() - nb.len() {
        if hb[i..i + nb.len()]
            .iter()
            .zip(nb.iter())
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
        {
            return Some(i);
        }
    }
    None
}

fn redact_prefixed_tokens(input: &str) -> String {
    const PREFIXES: &[(&str, usize)] = &[
        ("sk-proj-", 16),
        ("sk-ant-", 16),
        ("sk-", 20),
        ("AIza", 20),
        ("ghp_", 20),
        ("gho_", 20),
        ("ghs_", 20),
        ("github_pat_", 20),
        ("xoxb-", 16),
        ("xoxp-", 16),
        ("AKIA", 16),
    ];
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let mut matched = false;
        for &(prefix, min_rest) in PREFIXES {
            if input[i..].starts_with(prefix) {
                let prev_ok =
                    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                if prev_ok {
                    let after = &input[i + prefix.len()..];
                    let rest_len = after
                        .bytes()
                        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                        .count();
                    if rest_len >= min_rest {
                        out.push_str(prefix);
                        out.push_str("[REDACTED]");
                        i += prefix.len() + rest_len;
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_key_value_secrets(input: &str) -> String {
    const KEYS: &[&str] = &[
        "api_key",
        "apikey",
        "access_token",
        "refresh_token",
        "auth_token",
        "secret_key",
        "client_secret",
        "password",
    ];
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let bytes = input.as_bytes();
    while i < bytes.len() {
        let mut matched = false;
        for &key in KEYS {
            if i + key.len() < bytes.len()
                && bytes[i..i + key.len()]
                    .iter()
                    .zip(key.as_bytes())
                    .all(|(a, b)| a.to_ascii_lowercase() == *b)
            {
                let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
                if !prev_ok {
                    continue;
                }
                let mut j = i + key.len();
                // Allow optional quotes/spaces before = or :
                while j < bytes.len() && matches!(bytes[j], b'"' | b'\'' | b' ') {
                    j += 1;
                }
                if j < bytes.len() && matches!(bytes[j], b'=' | b':') {
                    j += 1;
                    while j < bytes.len() && matches!(bytes[j], b' ' | b'"' | b'\'') {
                        j += 1;
                    }
                    let val_start = j;
                    while j < bytes.len()
                        && !matches!(
                            bytes[j],
                            b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\'' | b',' | b'}' | b'&' | b';'
                        )
                    {
                        j += 1;
                    }
                    if j > val_start && j - val_start >= 8 {
                        out.push_str(&input[i..val_start]);
                        out.push_str("[REDACTED]");
                        i = j;
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

pub fn truncate_utf8(input: &str, max_bytes: usize) -> (String, bool) {
    if input.len() <= max_bytes {
        return (input.to_string(), false);
    }
    let cut = input.floor_char_boundary(max_bytes);
    (input[..cut].to_string(), true)
}

#[derive(Clone)]
pub struct TurnStream {
    inner: Arc<Mutex<TurnStreamState>>,
    emit: StreamEmitFn,
}

struct TurnStreamState {
    model_choice: super::model_choice::ModelChoice,
    workspace: String,
    chat_id: String,
    turn_id: String,
    request_id: String,
    author: String,
    seq: u64,
    thinking: String,
    body: String,
    activities: Vec<TurnActivity>,
    model: Option<String>,
    secret_tokens: Vec<String>,
    approval: super::approval::ApprovalMode,
}

impl TurnStream {
    pub fn new(
        workspace: String,
        chat_id: String,
        turn_id: String,
        request_id: String,
        author: String,
        emit: StreamEmitFn,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(TurnStreamState {
                model_choice: super::model_choice::ModelChoice::default(),
                workspace,
                chat_id,
                turn_id,
                request_id,
                author,
                seq: 0,
                thinking: String::new(),
                body: String::new(),
                activities: Vec::new(),
                model: None,
                secret_tokens: Vec::new(),
                approval: super::approval::ApprovalMode::default(),
            })),
            emit,
        }
    }

    pub fn noop() -> Self {
        Self::new(
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            Arc::new(|_| {}),
        )
    }

    pub fn set_model_choice(&self, choice: super::model_choice::ModelChoice) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).model_choice = choice;
    }
    pub fn model_choice(&self) -> super::model_choice::ModelChoice {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).model_choice.clone()
    }
    pub fn set_approval(&self, mode: super::approval::ApprovalMode) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .approval = mode;
    }
    pub fn approval(&self) -> super::approval::ApprovalMode {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .approval
    }

    pub fn register_secret(&self, token: &str) {
        if token.len() < 8 {
            return;
        }
        let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !s.secret_tokens.iter().any(|t| t == token) {
            s.secret_tokens.push(token.to_string());
        }
    }

    fn sanitize(&self, s: &TurnStreamState, text: &str) -> String {
        let mut cleaned = redact_secrets(text);
        for tok in &s.secret_tokens {
            if cleaned.contains(tok) {
                cleaned = cleaned.replace(tok, "[REDACTED]");
            }
        }
        cleaned
    }

    fn next_event(s: &mut TurnStreamState, kind: &str) -> TurnStreamEvent {
        s.seq += 1;
        TurnStreamEvent {
            workspace: s.workspace.clone(),
            chat_id: s.chat_id.clone(),
            turn_id: s.turn_id.clone(),
            request_id: s.request_id.clone(),
            author: s.author.clone(),
            seq: s.seq,
            timestamp: now(),
            kind: kind.to_string(),
            text: None,
            activity: None,
            activity_id: None,
            output_truncated: None,
            model: s.model.clone(),
            error: None,
        }
    }

    pub fn emit_started(&self) {
        let ev = {
            let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            Self::next_event(&mut s, "turn.started")
        };
        (self.emit)(ev);
    }

    pub fn set_model(&self, model: &str) {
        let trimmed = model.trim();
        if trimmed.is_empty() || trimmed.len() >= 256 {
            return;
        }
        let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        s.model = Some(trimmed.to_string());
    }

    pub fn push_thinking_delta(&self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        let ev = {
            let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if s.thinking.len() >= MAX_THINKING_BYTES {
                return;
            }
            let sanitized = self.sanitize(&s, delta);
            let remaining = MAX_THINKING_BYTES.saturating_sub(s.thinking.len());
            let (chunk, _) = truncate_utf8(&sanitized, remaining);
            if chunk.is_empty() {
                return;
            }
            s.thinking.push_str(&chunk);
            let mut ev = Self::next_event(&mut s, "thinking.delta");
            ev.text = Some(chunk);
            ev
        };
        (self.emit)(ev);
    }

    pub fn push_thinking_snapshot(&self, full: &str) {
        if full.is_empty() {
            return;
        }
        let ev = {
            let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let sanitized = self.sanitize(&s, full);
            if sanitized.is_empty() || s.thinking.len() >= MAX_THINKING_BYTES {
                return;
            }
            let delta = if let Some(suffix) = sanitized.strip_prefix(&s.thinking) {
                suffix.to_string()
            } else if s.thinking.is_empty() {
                sanitized
            } else if s.thinking.contains(&sanitized) {
                return;
            } else {
                format!("\n{sanitized}")
            };
            if delta.is_empty() {
                return;
            }
            let remaining = MAX_THINKING_BYTES.saturating_sub(s.thinking.len());
            let (chunk, _) = truncate_utf8(&delta, remaining);
            if chunk.is_empty() {
                return;
            }
            s.thinking.push_str(&chunk);
            let mut ev = Self::next_event(&mut s, "thinking.delta");
            ev.text = Some(chunk);
            ev
        };
        (self.emit)(ev);
    }

    pub fn push_message_delta(&self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        let ev = {
            let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            s.body.push_str(delta);
            let mut ev = Self::next_event(&mut s, "message.delta");
            ev.text = Some(delta.to_string());
            ev
        };
        (self.emit)(ev);
    }

    pub fn push_message_snapshot(&self, full: &str) {
        if full.is_empty() {
            return;
        }
        let ev = {
            let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if full == s.body {
                return;
            }
            if let Some(suffix) = full.strip_prefix(&s.body) {
                if suffix.is_empty() {
                    return;
                }
                s.body.push_str(suffix);
                let mut ev = Self::next_event(&mut s, "message.delta");
                ev.text = Some(suffix.to_string());
                ev
            } else {
                s.body = full.to_string();
                let mut ev = Self::next_event(&mut s, "message.replace");
                ev.text = Some(full.to_string());
                ev
            }
        };
        (self.emit)(ev);
    }

    pub fn start_activity(&self, activity_id: &str, kind: &str, title: &str, detail: Option<&str>) {
        let ev = {
            let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let clean_title = self.sanitize(&s, title);
            let clean_detail = detail.and_then(|d| {
                let c = self.sanitize(&s, d);
                let trimmed = c.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(truncate_utf8(trimmed, MAX_DETAIL_BYTES).0)
                }
            });
            if let Some(existing) = s.activities.iter_mut().find(|a| a.id == activity_id) {
                if !clean_title.is_empty() {
                    existing.title = clean_title;
                }
                if clean_detail.is_some() {
                    existing.detail = clean_detail;
                }
                let snap = existing.clone();
                let mut ev = Self::next_event(&mut s, "activity.started");
                ev.activity_id = Some(snap.id.clone());
                ev.activity = Some(snap);
                ev
            } else {
                if s.activities.len() >= MAX_ACTIVITIES {
                    return;
                }
                let item = TurnActivity {
                    id: activity_id.to_string(),
                    kind: kind.to_string(),
                    title: clean_title,
                    detail: clean_detail,
                    status: "running".to_string(),
                    output: String::new(),
                    output_truncated: false,
                    exit_code: None,
                    duration_ms: None,
                    started_at: now(),
                    finished_at: None,
                };
                s.activities.push(item.clone());
                let mut ev = Self::next_event(&mut s, "activity.started");
                ev.activity_id = Some(item.id.clone());
                ev.activity = Some(item);
                ev
            }
        };
        (self.emit)(ev);
    }

    pub fn append_activity_output(&self, activity_id: &str, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        let ev = {
            let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let clean = self.sanitize(&s, chunk);
            let Some(item) = s.activities.iter_mut().find(|a| a.id == activity_id) else {
                return;
            };
            if item.output.len() >= MAX_ACTIVITY_OUTPUT_BYTES {
                if !item.output_truncated {
                    item.output_truncated = true;
                    let mut ev = Self::next_event(&mut s, "activity.output");
                    ev.activity_id = Some(activity_id.to_string());
                    ev.text = Some(String::new());
                    ev.output_truncated = Some(true);
                    ev
                } else {
                    return;
                }
            } else {
                let remaining = MAX_ACTIVITY_OUTPUT_BYTES.saturating_sub(item.output.len());
                let (part, truncated) = truncate_utf8(&clean, remaining);
                item.output.push_str(&part);
                if truncated {
                    item.output_truncated = true;
                }
                let is_trunc = item.output_truncated;
                let mut ev = Self::next_event(&mut s, "activity.output");
                ev.activity_id = Some(activity_id.to_string());
                ev.text = Some(part);
                ev.output_truncated = Some(is_trunc);
                ev
            }
        };
        (self.emit)(ev);
    }

    pub fn complete_activity(
        &self,
        activity_id: &str,
        status: &str,
        final_output: Option<&str>,
        exit_code: Option<i32>,
        duration_ms: Option<u64>,
    ) {
        let ev = {
            let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let clean_output = final_output.map(|o| self.sanitize(&s, o));
            let Some(item) = s.activities.iter_mut().find(|a| a.id == activity_id) else {
                return;
            };
            item.status = status.to_string();
            if let Some(code) = exit_code {
                item.exit_code = Some(code);
            }
            if let Some(ms) = duration_ms {
                item.duration_ms = Some(ms);
            }
            if let Some(out) = clean_output {
                if !out.is_empty() && (item.output.is_empty() || out.len() > item.output.len()) {
                    let (part, trunc) = truncate_utf8(&out, MAX_ACTIVITY_OUTPUT_BYTES);
                    item.output = part;
                    item.output_truncated = item.output_truncated || trunc;
                }
            }
            if item.finished_at.is_none() {
                item.finished_at = Some(now());
            }
            let snap = item.clone();
            let mut ev = Self::next_event(&mut s, "activity.completed");
            ev.activity_id = Some(snap.id.clone());
            ev.activity = Some(snap);
            ev
        };
        (self.emit)(ev);
    }

    pub fn has_activity_id(&self, activity_id: &str) -> bool {
        let s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        s.activities.iter().any(|a| a.id == activity_id)
    }

    pub fn has_running_mcp_tool(&self, tool_name: &str) -> bool {
        let s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        s.activities.iter().any(|a| {
            a.status == "running"
                && (a.kind == "mcp" || a.kind == "tool")
                && a.title.contains(tool_name)
        })
    }

    pub fn streamed_body(&self) -> String {
        let s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        s.body.clone()
    }

    /// Reconcile final reply text, mark any still-running activities as completed/cancelled,
    /// and emit terminal stream event.
    pub fn finish(&self, status: &str, final_text: Option<&str>, error: Option<&str>) {
        let ev = {
            let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let fallback_status = match status {
                "cancelled" => "cancelled",
                "failed" => "failed",
                _ => "succeeded",
            };
            for act in &mut s.activities {
                if act.status == "running" {
                    act.status = fallback_status.to_string();
                    act.finished_at = Some(now());
                }
            }
            if let Some(text) = final_text {
                if !text.is_empty() {
                    s.body = text.to_string();
                }
            }
            let kind = match status {
                "done" => "turn.completed",
                "cancelled" => "turn.cancelled",
                _ => "turn.failed",
            };
            let mut ev = Self::next_event(&mut s, kind);
            ev.text = final_text.map(str::to_owned);
            ev.error = error.map(str::to_owned);
            ev
        };
        (self.emit)(ev);
    }

    pub fn snapshot(&self) -> (String, Vec<TurnActivity>) {
        let s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (s.thinking.clone(), s.activities.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_common_credentials_and_tokens() {
        let raw = "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc.def\nFound sk-proj-1234567890abcdefghijklmnop in log\napi_key: supersecretvalue12345";
        let clean = redact_secrets(raw);
        assert!(!clean.contains("eyJhbGci"));
        assert!(!clean.contains("1234567890abcdefghijklmnop"));
        assert!(!clean.contains("supersecretvalue12345"));
        assert!(clean.contains("Bearer [REDACTED]"));
        assert!(clean.contains("sk-proj-[REDACTED]"));
        assert!(clean.contains("api_key: [REDACTED]"));
    }

    #[test]
    fn accumulator_bounds_output_and_reconciles_without_duplicating() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let stream = TurnStream::new(
            "/ws".into(),
            "c1".into(),
            "t1".into(),
            "r1".into(),
            "gemini".into(),
            Arc::new(move |ev| captured.lock().unwrap().push(ev)),
        );
        stream.emit_started();
        stream.push_thinking_delta("Plan: ");
        stream.push_thinking_snapshot("Plan: check files");
        stream.start_activity("a1", "command", "Run tests", Some("cargo test"));
        stream.append_activity_output("a1", &"x".repeat(MAX_ACTIVITY_OUTPUT_BYTES + 200));
        stream.complete_activity("a1", "succeeded", None, Some(0), Some(120));
        stream.push_message_delta("Hello ");
        stream.push_message_snapshot("Hello world!");
        stream.finish("done", Some("Hello world!"), None);

        let (thinking, activities) = stream.snapshot();
        assert_eq!(thinking, "Plan: check files");
        assert_eq!(activities.len(), 1);
        assert!(activities[0].output_truncated);
        assert_eq!(activities[0].output.len(), MAX_ACTIVITY_OUTPUT_BYTES);
        assert_eq!(activities[0].exit_code, Some(0));
        assert_eq!(stream.streamed_body(), "Hello world!");

        let evs = events.lock().unwrap();
        assert_eq!(evs.first().unwrap().kind, "turn.started");
        assert_eq!(evs.last().unwrap().kind, "turn.completed");
        let deltas: Vec<&str> = evs
            .iter()
            .filter(|e| e.kind == "message.delta")
            .filter_map(|e| e.text.as_deref())
            .collect();
        assert_eq!(deltas, vec!["Hello ", "world!"]);
    }
}
