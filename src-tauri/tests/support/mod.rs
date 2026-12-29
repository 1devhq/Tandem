//! Only linked into the native integration test, never the app or CLI adapters.
use std::{path::Path, sync::atomic::AtomicBool};
use tandem::chat::{Answer, Catalog, Participant, Provider};
pub struct Fixture;
impl Provider for Fixture {
    fn catalog(&self) -> Catalog {
        let participants = ["codex", "gemini", "ollama:qwen3:4b", "ollama:second:latest"]
            .into_iter()
            .map(|pid| {
                let model = pid.strip_prefix("ollama:").map(str::to_string);
                Participant {
                    id: pid.into(),
                    name: pid.into(),
                    runtime: if model.is_some() { "ollama" } else { pid }.into(),
                    local: model.is_some(),
                    model,
                    available: true,
                    reason: None,
                }
            })
            .collect();
        Catalog {
            participants,
            ollama_error: None,
        }
    }
    fn answer(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        _: &AtomicBool,
    ) -> Result<Answer, String> {
        if !workspace.join("smoke.sqlite").is_file() {
            return Err("Unexpected project".into());
        }
        if prompt.ends_with("\ncritique") && !prompt.contains("Quoted codex:\nfixture-codex") {
            return Err("Missing quote.".into());
        }
        if prompt.ends_with("local critique")
            && !prompt.contains("Quoted ollama:qwen3:4b:\nfixture-ollama:qwen3:4b")
        {
            return Err("Missing local quote.".into());
        }
        if pid == "codex"
            && prompt.ends_with("review this")
            && !prompt.contains("gemini explicitly requested")
        {
            return Err("Missing caller identity".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
        Ok((
            format!("fixture-{pid}"),
            pid.strip_prefix("ollama:").map(str::to_string),
        ))
    }
    fn answer_with_invoker(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        handler: &mut (dyn FnMut(tandem::chat::Invocation) -> Result<String, String> + Send),
    ) -> Result<Answer, String> {
        if pid == "gemini" && prompt.ends_with("request a review") {
            let answer = handler(tandem::chat::Invocation {
                target: "codex".into(),
                last: 0,
                message: "review this".into(),
                extra: 0,
            })?;
            return Ok((format!("Received {answer}"), None));
        }
        self.answer(workspace, pid, prompt, cancel)
    }
}
