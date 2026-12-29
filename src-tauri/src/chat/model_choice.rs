use serde::{Deserialize, Serialize};
use super::history::Res;
use std::process::Command;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct ModelChoice {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}

impl ModelChoice {
    pub fn validate(&self, pid: &str) -> Res<()> {
        if !matches!(pid, "codex" | "gemini" | "claude") {
            return Err("Model overrides are only available for external CLI agents.".into());
        }
        if let Some(m) = &self.model {
            if m.is_empty() || m.len() > 128 || !m.as_bytes()[0].is_ascii_alphanumeric()
                || !m.bytes().all(|c| c.is_ascii_alphanumeric() || (matches!(c, b'-'|b'_'|b'.'|b':'|b'/') || (pid == "gemini" && matches!(c,b' '|b'('|b')')))) {
                return Err("Enter a valid CLI model ID (or leave it blank for provider default).".into());
            }
        }
        if let Some(e) = &self.effort {
            let ok = match pid {
                "gemini" => matches!(e.as_str(),"none"|"low"|"medium"|"high"|"xhigh"|"max"),
                "codex" => matches!(e.as_str(),"none"|"minimal"|"low"|"medium"|"high"|"xhigh"|"max"|"ultra"|"persistent"),
                _ => false,
            };
            if !ok { return Err("Unsupported reasoning level for this CLI.".into()); }
        }
        Ok(())
    }
    pub fn apply_args(&self, cmd: &mut Command, pid: &str) {
        if let Some(m) = &self.model {
            if pid == "codex" {
                cmd.arg("-c").arg(format!("model={}", serde_json::to_string(m).unwrap()));
            } else { cmd.args(["--model",m]); }
        }
        if let Some(e) = &self.effort {
            match pid {
                "gemini" => { cmd.args(["--effort",e]); }
                "codex" => { cmd.arg("-c").arg(format!("model_reasoning_effort={}",serde_json::to_string(e).unwrap())); }
                _ => {}
            }
        }
    }
}

/// Antigravity advertises effort as separate model variants. Resolve the
/// actual ACP ID from its live catalog, rather than constructing a slug.
pub fn gemini_variant(session: &serde_json::Value, choice: &ModelChoice) -> Res<Option<String>> {
    let Some(models) = session["models"]["availableModels"].as_array() else {
        if choice.model.is_none() && choice.effort.is_none() { return Ok(None); }
        return Err("Antigravity did not advertise its model catalog. Select provider defaults or refresh the CLI.".into());
    };
    let current = session["models"]["currentModelId"].as_str().unwrap_or("");
    let selected = choice.model.as_deref().unwrap_or(current);
    fn norm(s: &str) -> String {
        let mut n = s.to_ascii_lowercase().replace([' ', '(', ')', '_'], "-");
        while n.contains("--") { n = n.replace("--", "-"); }
        let n = n.trim_matches('-');
        let n = n.strip_prefix("gemini-4-").map(|v| format!("gemini-{v}")).unwrap_or_else(|| n.to_owned());
        n
    }
    fn split(s: &str) -> (String, Option<String>) {
        let n = norm(s);
        for e in ["none","low","medium","high","xhigh","max"] {
            if let Some(base) = n.strip_suffix(&format!("-{e}")) { return (base.to_owned(), Some(e.into())); }
        }
        (n,None)
    }
    let selected_entry = models.iter().find(|m| m["modelId"].as_str()==Some(selected) || m["name"].as_str()==Some(selected));
    let identity = selected_entry.and_then(|m| m["name"].as_str()).unwrap_or(selected);
    let (family, implied) = split(identity);
    let effort = choice.effort.as_ref().or(implied.as_ref());
    if effort.is_none() {
        if let Some(entry) = selected_entry { return Ok(entry["modelId"].as_str().map(str::to_owned)); }
    }
    let matched = models.iter().find(|m| {
        let name = m["name"].as_str().unwrap_or("");
        let id = m["modelId"].as_str().unwrap_or("");
        [name,id].iter().any(|v| {
            let (base, level) = split(v);
            base==family && (effort.is_none() || effort==level.as_ref())
        })
    });
    matched.and_then(|m| m["modelId"].as_str()).map(|id| Some(id.to_owned()))
        .ok_or_else(|| format!("Antigravity does not offer the selected model/effort combination ({selected}, {}). Choose another advertised variant.", effort.map(String::as_str).unwrap_or("default")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gemini_selects_advertised_variant_instead_of_guessing_id() {
        let session = serde_json::json!({"models":{"currentModelId":"real-neon-high","availableModels":[
            {"modelId":"real-neon-high","name":"Gemini Neon (High)"},
            {"modelId":"real-neon-low","name":"Gemini Neon (Low)"},
            {"modelId":"actual-helium-m","name":"Gemini Helium (Medium)"}
        ]}});
        let choice = ModelChoice {model: Some("gemini-4-helium-medium".into()), effort: None};
        assert_eq!(gemini_variant(&session, &choice).unwrap().as_deref(), Some("actual-helium-m"));
        let choice = ModelChoice {model: None, effort: Some("low".into())};
        assert_eq!(gemini_variant(&session, &choice).unwrap().as_deref(), Some("real-neon-low"));
        let choice = ModelChoice {model: Some("Gemini Helium".into()), effort: Some("low".into())};
        assert!(gemini_variant(&session, &choice).is_err());
    }
    #[test]
    fn options_are_provider_specific_and_literal() {
        let choice = ModelChoice { model: Some("gemini-example".into()), effort: Some("low".into()) };
        assert!(choice.validate("gemini").is_ok());
        assert!(choice.validate("claude").is_err());
        let mut cmd = Command::new("agy");
        choice.apply_args(&mut cmd,"gemini");
        assert_eq!(cmd.get_args().collect::<Vec<_>>(),vec!["--model","gemini-example","--effort","low"]);
        let mut cmd = Command::new("codex");
        choice.apply_args(&mut cmd,"codex");
        assert_eq!(cmd.get_args().collect::<Vec<_>>(),vec!["-c","model=\"gemini-example\"","-c","model_reasoning_effort=\"low\""]);
        assert!(ModelChoice{ model: Some("--sandbox".into()), effort:None }.validate("codex").is_err());
    }
}
