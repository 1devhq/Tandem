//! Direct, text-only providers. Credentials are loaded before GUI worker threads
//! start, removed from the process environment, and never persisted.
use super::{
    history::{estimate_tokens, Res, TokenUsage},
    providers::{ExecutionOptions, Participant, Reply},
    stream::{redact_secrets, TurnStream},
};
use reqwest::{blocking::Client, Url};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Read,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
    time::Duration,
};

#[derive(Clone, Copy)]
enum Kind {
    OpenAi,
    Anthropic,
    Gemini,
    Compatible,
}
struct Descriptor {
    id: &'static str,
    name: &'static str,
    key: &'static str,
    model: &'static str,
    kind: Kind,
}
const PROVIDERS: [Descriptor; 4] = [
    Descriptor {
        id: "api:openai",
        name: "OpenAI API",
        key: "OPENAI_API_KEY",
        model: "TANDEM_OPENAI_MODEL",
        kind: Kind::OpenAi,
    },
    Descriptor {
        id: "api:anthropic",
        name: "Anthropic API",
        key: "ANTHROPIC_API_KEY",
        model: "TANDEM_ANTHROPIC_MODEL",
        kind: Kind::Anthropic,
    },
    Descriptor {
        id: "api:gemini",
        name: "Gemini API",
        key: "GEMINI_API_KEY",
        model: "TANDEM_GEMINI_MODEL",
        kind: Kind::Gemini,
    },
    Descriptor {
        id: "api:compatible",
        name: "OpenAI-compatible API",
        key: "TANDEM_COMPATIBLE_API_KEY",
        model: "TANDEM_COMPATIBLE_MODEL",
        kind: Kind::Compatible,
    },
];
struct Config {
    key: String,
    model: String,
    endpoint: Url,
}
static CONFIG: OnceLock<HashMap<&'static str, Result<Config, String>>> = OnceLock::new();

pub fn initialize() {
    CONFIG.get_or_init(|| {
        let map = PROVIDERS.iter().map(|d| (d.id, read_config(d))).collect();
        for d in &PROVIDERS {
            std::env::remove_var(d.key);
        }
        std::env::remove_var("GOOGLE_API_KEY");
        map
    });
}
fn config() -> &'static HashMap<&'static str, Result<Config, String>> {
    CONFIG.get_or_init(|| PROVIDERS.iter().map(|d| (d.id, read_config(d))).collect())
}
pub fn is_api(id: &str) -> bool {
    PROVIDERS.iter().any(|d| d.id == id)
}
fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 128
        && model.as_bytes()[0].is_ascii_alphanumeric()
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:/".contains(&b))
        && !model.contains("..")
}
fn endpoint_valid(url: &Url) -> bool {
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    (url.scheme() == "https" || (url.scheme() == "http" && loopback))
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}
fn read_config(d: &Descriptor) -> Result<Config, String> {
    let key = std::env::var(d.key).unwrap_or_default();
    let model = std::env::var(d.model).unwrap_or_default();
    if !valid_model(&model) {
        return Err(format!(
            "Set {} to a valid model ID, then restart Tandem.",
            d.model
        ));
    }
    let address = match d.kind {
        Kind::OpenAi => "https://api.openai.com/v1/chat/completions".into(),
        Kind::Anthropic => "https://api.anthropic.com/v1/messages".into(),
        Kind::Gemini => {
            let id = model.strip_prefix("models/").unwrap_or(&model);
            if id.contains('/') || id.contains(':') {
                return Err("Invalid Gemini model ID.".into());
            }
            format!("https://generativelanguage.googleapis.com/v1beta/models/{id}:generateContent")
        }
        Kind::Compatible => format!(
            "{}/chat/completions",
            std::env::var("TANDEM_COMPATIBLE_BASE_URL")
                .unwrap_or_default()
                .trim_end_matches('/')
        ),
    };
    let endpoint = Url::parse(&address).map_err(|_| "Set a valid API base URL.".to_string())?;
    if !endpoint_valid(&endpoint) {
        return Err("API endpoints must use HTTPS (HTTP is permitted only on loopback), without embedded credentials or query strings.".into());
    }
    let local = endpoint
        .host_str()
        .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"));
    if key.trim().is_empty() && !(matches!(d.kind, Kind::Compatible) && local) {
        return Err(format!("Set {} and restart Tandem.", d.key));
    }
    Ok(Config {
        key,
        model,
        endpoint,
    })
}
pub fn catalog() -> Vec<Participant> {
    PROVIDERS
        .iter()
        .map(|d| {
            let cfg = config().get(d.id).expect("configuration");
            Participant {
                id: d.id.into(),
                name: d.name.into(),
                runtime: "api".into(),
                model: cfg.as_ref().ok().map(|c| c.model.clone()),
                model_options: vec![],
                available: cfg.is_ok(),
                reason: cfg.as_ref().err().cloned(),
                local: false,
            }
        })
        .collect()
}
fn payload(kind: Kind, model: &str, prompt: &str) -> Value {
    match kind {
        Kind::Anthropic => {
            json!({"model":model,"max_tokens":4096,"messages":[{"role":"user","content":prompt}]})
        }
        Kind::Gemini => json!({"contents":[{"role":"user","parts":[{"text":prompt}]}]}),
        _ => json!({"model":model,"messages":[{"role":"user","content":prompt}],"stream":false}),
    }
}
fn parse_response(kind: Kind, value: &Value, fallback: &str, prompt: &str) -> Res<Reply> {
    let text = match kind {
        Kind::Anthropic => value["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        Kind::Gemini => value["candidates"][0]["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["thought"].as_bool() != Some(true))
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => value["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_string(),
    };
    if text.trim().is_empty() {
        return Err("API returned no text. Check the model and provider settings.".into());
    }
    let model = value["model"]
        .as_str()
        .or_else(|| value["modelVersion"].as_str())
        .unwrap_or(fallback);
    let (input, output) = match kind {
        Kind::Anthropic => (
            value["usage"]["input_tokens"].as_u64(),
            value["usage"]["output_tokens"].as_u64(),
        ),
        Kind::Gemini => (
            value["usageMetadata"]["promptTokenCount"].as_u64(),
            value["usageMetadata"]["candidatesTokenCount"].as_u64(),
        ),
        _ => (
            value["usage"]["prompt_tokens"].as_u64(),
            value["usage"]["completion_tokens"].as_u64(),
        ),
    };
    let estimated = input.is_none() || output.is_none();
    let input_tokens = input.unwrap_or_else(|| estimate_tokens(prompt));
    let output_tokens = output.unwrap_or_else(|| estimate_tokens(&text));
    Ok(Reply {
        text: redact_secrets(&text),
        model: Some(redact_secrets(model)),
        usage: Some(TokenUsage {
            input_tokens,
            output_tokens,
            cached_tokens: 0,
            total_tokens: input_tokens.saturating_add(output_tokens),
            estimated,
            resumed: false,
            delta_messages: 0,
        }),
        ..Default::default()
    })
}
pub(super) fn answer(
    id: &str,
    prompt: &str,
    cancel: &AtomicBool,
    options: &ExecutionOptions<'_>,
    stream: &TurnStream,
) -> Res<Reply> {
    if options.developer || options.inspect {
        return Err("API providers are text-only. Choose a CLI for project tools.".into());
    }
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled.".into());
    }
    let d = PROVIDERS
        .iter()
        .find(|d| d.id == id)
        .ok_or("Unknown API provider.")?;
    let c = config()
        .get(id)
        .ok_or("Missing API configuration.")?
        .as_ref()
        .map_err(Clone::clone)?;
    stream.set_model(&c.model);
    stream.register_secret(&c.key);
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|_| "Cannot initialize API client.")?;
    let request = client
        .post(c.endpoint.clone())
        .json(&payload(d.kind, &c.model, prompt));
    let request = match d.kind {
        Kind::Anthropic => request
            .header("x-api-key", c.key.as_str())
            .header("anthropic-version", "2023-06-01"),
        Kind::Gemini => request.header("x-goog-api-key", c.key.as_str()),
        _ if !c.key.is_empty() => request.bearer_auth(&c.key),
        _ => request,
    };
    let response = request
        .send()
        .map_err(|_| "API connection failed or timed out.")?;
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled.".into());
    }
    if !response.status().is_success() {
        return Err(format!(
            "API request failed (HTTP {}). Check credentials, model, and quota.",
            response.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    response
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read API response.")?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("API response exceeded the safety limit.".into());
    }
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled.".into());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "API returned invalid JSON.")?;
    let mut reply = parse_response(d.kind, &value, &c.model, prompt)?;
    if !c.key.is_empty() {
        reply.text = reply.text.replace(&c.key, "[REDACTED]");
        reply.model = reply.model.map(|m| m.replace(&c.key, "[REDACTED]"));
    }
    stream.push_message_snapshot(&reply.text);
    Ok(reply)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoint_rules() {
        for url in ["https://example.org/v1", "http://127.0.0.1:11434/v1"] {
            assert!(endpoint_valid(&Url::parse(url).unwrap()));
        }
        for url in [
            "http://example.org/v1",
            "https://user:secret@example.org/v1",
            "https://example.org/v1?key=x",
        ] {
            assert!(!endpoint_valid(&Url::parse(url).unwrap()));
        }
    }
    #[test]
    fn response_formats() {
        for (kind, value) in [
            (
                Kind::OpenAi,
                json!({"choices":[{"message":{"content":"hello"}}],"usage":{"prompt_tokens":4,"completion_tokens":2}}),
            ),
            (
                Kind::Anthropic,
                json!({"content":[{"type":"text","text":"hello"}],"usage":{"input_tokens":4,"output_tokens":2}}),
            ),
            (
                Kind::Gemini,
                json!({"candidates":[{"content":{"parts":[{"text":"hello"}]}}],"usageMetadata":{"promptTokenCount":4,"candidatesTokenCount":2}}),
            ),
        ] {
            let r = parse_response(kind, &value, "fixture", "test").unwrap();
            assert_eq!(r.text, "hello");
            assert_eq!(r.usage.unwrap().total_tokens, 6);
        }
    }
}
