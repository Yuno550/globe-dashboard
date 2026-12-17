//! Requests to each model provider, built and read as plain JSON (no SDKs).
//! Building and reading are pure functions so the tests can check them with
//! no network at all. Keys go only in a header, never in an address or body,
//! and only to the provider's own https host.

use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    /// The small model that runs on this computer (llama.cpp). No key.
    Local,
    Anthropic,
    OpenAi,
    Gemini,
}

impl Provider {
    pub const CLOUD: [Provider; 3] = [Provider::Anthropic, Provider::OpenAi, Provider::Gemini];

    pub fn id(self) -> &'static str {
        match self {
            Provider::Local => "local",
            Provider::Anthropic => "anthropic",
            Provider::OpenAi => "openai",
            Provider::Gemini => "gemini",
        }
    }

    pub fn parse(s: &str) -> Option<Provider> {
        [Provider::Local, Provider::Anthropic, Provider::OpenAi, Provider::Gemini].into_iter().find(|p| p.id() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::Local => "On this computer (free)",
            Provider::Anthropic => "Claude (Anthropic)",
            Provider::OpenAi => "OpenAI",
            Provider::Gemini => "Gemini (Google)",
        }
    }

    /// Where the user gets a key: the provider's own console.
    pub fn key_page(self) -> &'static str {
        match self {
            Provider::Local => "",
            Provider::Anthropic => "https://platform.claude.com/",
            Provider::OpenAi => "https://platform.openai.com/api-keys",
            Provider::Gemini => "https://aistudio.google.com/apikey",
        }
    }

    /// The name of this provider's key in the computer's key store.
    pub fn key_name(self) -> &'static str {
        match self {
            Provider::Local => "",
            Provider::Anthropic => "anthropic-api-key",
            Provider::OpenAi => "openai-api-key",
            Provider::Gemini => "gemini-api-key",
        }
    }

    /// The only hosts a request for this provider may go to.
    pub fn hosts(self) -> &'static [&'static str] {
        match self {
            Provider::Local => &[],
            Provider::Anthropic => &["api.anthropic.com"],
            Provider::OpenAi => &["api.openai.com", "auth.openai.com"],
            Provider::Gemini => &["generativelanguage.googleapis.com"],
        }
    }
}

/// A model offered in the picker. The first in each list is the default:
/// a current, inexpensive one. Ids and prices are from each provider's own
/// docs on 2026-12-17.
pub struct ModelInfo {
    pub id: &'static str,
    pub note: &'static str,
}

pub fn models(p: Provider) -> &'static [ModelInfo] {
    match p {
        Provider::Local => &[ModelInfo { id: "qwen3-1.7b", note: "Runs on this computer, free, no key" }],
        Provider::Anthropic => &[
            ModelInfo { id: "claude-haiku-5-5", note: "Fast and cheapest ($0.10 / $0.50 per million tokens in / out)" },
            ModelInfo { id: "claude-sonnet-5-5", note: "Smarter ($2 / $10 per million tokens)" },
            ModelInfo { id: "claude-opus-5-5", note: "Most capable Opus ($4 / $20 per million tokens)" },
        ],
        Provider::OpenAi => &[
            ModelInfo { id: "gpt-6-luna", note: "Fast and cheapest ($0.10 / $0.50 per million tokens in / out)" },
            ModelInfo { id: "gpt-6.1-terra", note: "Smarter ($1 / $5 per million tokens)" },
            ModelInfo { id: "gpt-6.2-sol", note: "Stronger ($2 / $10 per million tokens)" },
            ModelInfo { id: "gpt-6.3-astra", note: "Flagship ($8 / $40 per million tokens)" },
        ],
        Provider::Gemini => &[
            ModelInfo { id: "gemini-3.5-flash-lite", note: "Fast and cheapest Gemini (see Google's pricing page)" },
            ModelInfo { id: "gemini-3.5-flash", note: "Smarter ($1.50 / $9 per million tokens)" },
            ModelInfo { id: "gemini-3.8-flash", note: "Newest Flash (see Google's pricing page)" },
            ModelInfo { id: "gemini-2.5-flash-lite", note: "Older, very cheap ($0.10 / $0.40 per million tokens)" },
        ],
    }
}

/// A model id is letters, digits and . _ - : only (it goes into Gemini's address).
pub fn model_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_:".contains(&b))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub role: Role,
    pub text: String,
}

/// One tool the model may call: a name, what it does, and a JSON schema for
/// its arguments (every argument required, nothing extra allowed).
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: &'static str,
    pub description: String,
    pub params: Value,
}

pub struct Prompt {
    pub system: String,
    pub turns: Vec<Turn>,
    pub tools: Vec<Tool>,
}

/// How a request is signed: the user's API key, or (OpenAI only) the access
/// token from "Continue with ChatGPT".
#[derive(Clone, Copy)]
pub enum Auth<'a> {
    Key(&'a str),
    ChatGptPlan(&'a str),
}

/// A request ready to send. Holds the secret in `headers`: never print it.
pub struct Built {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Value,
    /// The answer arrives as a stream of server-sent events (ChatGPT plan).
    pub stream: bool,
}

pub const MAX_OUT: u32 = 1024;
pub const ANTHROPIC_VERSION: &str = "2026-10-21";

pub fn build(p: Provider, model: &str, pr: &Prompt, auth: Auth) -> Result<Built, String> {
    if !model_ok(model) {
        return Err("That model name has characters a model name can't have.".into());
    }
    let key = match auth {
        Auth::Key(k) | Auth::ChatGptPlan(k) => k,
    };
    match p {
        Provider::Local => Err("the local model isn't reached over the network".into()),
        Provider::Anthropic => {
            let messages: Vec<Value> = pr
                .turns
                .iter()
                .map(|t| json!({"role": if t.role == Role::User { "user" } else { "assistant" }, "content": t.text}))
                .collect();
            let tools: Vec<Value> = pr
                .tools
                .iter()
                .map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.params, "strict": true}))
                .collect();
            Ok(Built {
                url: "https://api.anthropic.com/v1/messages".into(),
                headers: vec![("x-api-key", key.to_string()), ("anthropic-version", ANTHROPIC_VERSION.into())],
                body: json!({
                    "model": model,
                    "max_tokens": MAX_OUT,
                    "system": pr.system,
                    "messages": messages,
                    "tools": tools,
                    // Quick spoken answers: little thinking.
                    "output_config": {"effort": "low"},
                }),
                stream: false,
            })
        }
        Provider::OpenAi => {
            let plan = matches!(auth, Auth::ChatGptPlan(_));
            let input: Vec<Value> = pr
                .turns
                .iter()
                .map(|t| json!({"role": if t.role == Role::User { "user" } else { "assistant" }, "content": t.text}))
                .collect();
            let fns: Vec<Value> = pr
                .tools
                .iter()
                .map(|t| json!({"type": "function", "name": t.name, "description": t.description, "parameters": t.params, "strict": true}))
                .collect();
            let mut body = json!({
                "model": model,
                "instructions": pr.system,
                "input": input,
                "reasoning": {"effort": "low"},
                "store": false,
            });
            if plan {
                // ChatGPT plan requests: tools grouped in a namespace, a stream,
                // and no max_output_tokens (OpenAI's preview limits).
                body["tools"] = json!([{
                    "type": "namespace",
                    "name": "globe",
                    "description": "Actions on the user's globe dashboard view.",
                    "tools": fns,
                }]);
                body["stream"] = json!(true);
            } else {
                body["tools"] = Value::Array(fns);
                body["max_output_tokens"] = json!(MAX_OUT);
            }
            Ok(Built {
                url: "https://api.openai.com/v1/responses".into(),
                headers: vec![("authorization", format!("Bearer {key}"))],
                body,
                stream: plan,
            })
        }
        Provider::Gemini => {
            let contents: Vec<Value> = pr
                .turns
                .iter()
                .map(|t| json!({"role": if t.role == Role::User { "user" } else { "model" }, "parts": [{"text": t.text}]}))
                .collect();
            let decls: Vec<Value> = pr
                .tools
                .iter()
                .map(|t| {
                    let mut d = json!({"name": t.name, "description": t.description});
                    let has_args = t.params.get("properties").and_then(|p| p.as_object()).is_some_and(|p| !p.is_empty());
                    if has_args {
                        d["parameters"] = gemini_schema(&t.params);
                    }
                    d
                })
                .collect();
            Ok(Built {
                url: format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"),
                headers: vec![("x-goog-api-key", key.to_string())],
                body: json!({
                    "systemInstruction": {"parts": [{"text": pr.system}]},
                    "contents": contents,
                    "tools": [{"functionDeclarations": decls}],
                    "generationConfig": {"maxOutputTokens": 2 * MAX_OUT},
                }),
                stream: false,
            })
        }
    }
}

/// Gemini's function schema is a subset of JSON Schema without
/// `additionalProperties`; everything else we use carries over.
fn gemini_schema(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            Value::Object(m.iter().filter(|(k, _)| *k != "additionalProperties").map(|(k, x)| (k.clone(), gemini_schema(x))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(gemini_schema).collect()),
        x => x.clone(),
    }
}

/// True when a request address is https and on one of the provider's hosts.
pub fn allowed(p: Provider, url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    p.hosts().contains(&host)
}

/// What a model said: its words and the tools it asked for (name, arguments).
#[derive(Debug, Default, PartialEq)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<(String, Value)>,
}

fn err_text(v: &Value) -> Option<String> {
    // OpenAI answers carry "error": null when all went well.
    let e = v.get("error").filter(|e| !e.is_null())?;
    let msg = e.get("message").and_then(|m| m.as_str()).or_else(|| e.as_str()).unwrap_or("unknown error");
    Some(msg.chars().take(300).collect())
}

/// Reads a provider's answer.
pub fn parse(p: Provider, v: &Value) -> Result<Reply, String> {
    if let Some(e) = err_text(v) {
        return Err(e);
    }
    let mut r = Reply::default();
    match p {
        Provider::Local => {}
        Provider::Anthropic => {
            for b in v.get("content").and_then(|c| c.as_array()).into_iter().flatten() {
                match b.get("type").and_then(|t| t.as_str()) {
                    Some("text") => r.text.push_str(b.get("text").and_then(|t| t.as_str()).unwrap_or("")),
                    Some("tool_use") => {
                        let name = b.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                        r.calls.push((name, b.get("input").cloned().unwrap_or(json!({}))));
                    }
                    _ => {}
                }
            }
            if v.get("stop_reason").and_then(|s| s.as_str()) == Some("refusal") && r.text.trim().is_empty() {
                return Err("The model declined to answer that.".into());
            }
        }
        Provider::OpenAi => {
            if let Some(resp) = v.get("response").filter(|_| v.get("output").is_none()) {
                return parse(p, resp);
            }
            for item in v.get("output").and_then(|o| o.as_array()).into_iter().flatten() {
                match item.get("type").and_then(|t| t.as_str()) {
                    Some("message") => {
                        for c in item.get("content").and_then(|c| c.as_array()).into_iter().flatten() {
                            let t = c.get("text").or_else(|| c.get("refusal")).and_then(|t| t.as_str()).unwrap_or("");
                            r.text.push_str(t);
                        }
                    }
                    Some("function_call") => {
                        let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                        let args = item.get("arguments").and_then(|a| a.as_str()).unwrap_or("{}");
                        let args = serde_json::from_str(args).map_err(|_| format!("the model sent broken arguments for {name}"))?;
                        r.calls.push((name, args));
                    }
                    _ => {}
                }
            }
            if r.text.is_empty() && r.calls.is_empty() && v.get("status").and_then(|s| s.as_str()) == Some("incomplete") {
                return Err("The answer was cut short. Try a shorter question.".into());
            }
        }
        Provider::Gemini => {
            if let Some(b) = v.pointer("/promptFeedback/blockReason").and_then(|b| b.as_str()) {
                return Err(format!("Gemini blocked that question ({}).", b.chars().take(40).collect::<String>()));
            }
            for part in v.pointer("/candidates/0/content/parts").and_then(|p| p.as_array()).into_iter().flatten() {
                if part.get("thought").and_then(|t| t.as_bool()) == Some(true) {
                    continue;
                }
                if let Some(t) = part.get("text").and_then(|t| t.as_str()) {
                    r.text.push_str(t);
                }
                if let Some(fc) = part.get("functionCall") {
                    let name = fc.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                    r.calls.push((name, fc.get("args").cloned().unwrap_or(json!({}))));
                }
            }
        }
    }
    Ok(r)
}

/// Reads an OpenAI Responses stream (server-sent events) to its last event:
/// the finished response, or why it failed.
pub fn parse_stream(text: &str) -> Result<Value, String> {
    let mut done: Option<Value> = None;
    for line in text.lines() {
        let Some(data) = line.strip_prefix("data:") else { continue };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(data) else { continue };
        match ev.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "response.completed" => done = ev.get("response").cloned(),
            "response.incomplete" => return Err("The answer was cut short. Try a shorter question.".into()),
            "response.failed" | "error" => {
                let e = ev.pointer("/response/error").or_else(|| ev.get("error")).cloned().unwrap_or(Value::Null);
                let code = e.get("code").and_then(|c| c.as_str()).unwrap_or("");
                if code.starts_with("subscription_sharing_usage") {
                    return Err(
                        "Your ChatGPT plan's usage limit for other apps is used up. Manage usage in ChatGPT Settings, Usage.".into()
                    );
                }
                let msg = e.get("message").and_then(|m| m.as_str()).unwrap_or("the request failed");
                return Err(msg.chars().take(300).collect());
            }
            _ => {}
        }
    }
    done.ok_or_else(|| "The answer stopped before it finished.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "test-key-0123456789-not-real-ABCD";

    fn prompt() -> Prompt {
        Prompt {
            system: "You drive a globe.".into(),
            turns: vec![Turn { role: Role::User, text: "Fly to Oslo and show ships".into() }],
            tools: vec![
                Tool {
                    name: "fly_to",
                    description: "Move the camera.".into(),
                    params: json!({"type": "object", "properties": {"place": {"type": "string"}}, "required": ["place"], "additionalProperties": false}),
                },
                Tool {
                    name: "show_alerts",
                    description: "Open the alerts.".into(),
                    params: json!({"type": "object", "properties": {}, "required": [], "additionalProperties": false}),
                },
            ],
        }
    }

    fn no_key_outside_headers(b: &Built) {
        assert!(!b.url.contains(KEY), "key in the address");
        assert!(!b.body.to_string().contains(KEY), "key in the body");
        assert!(b.headers.iter().any(|(_, v)| v.contains(KEY)), "key goes in a header");
    }

    #[test]
    fn anthropic_request() {
        let b = build(Provider::Anthropic, "claude-haiku-5-5", &prompt(), Auth::Key(KEY)).unwrap();
        assert_eq!(b.url, "https://api.anthropic.com/v1/messages");
        assert!(allowed(Provider::Anthropic, &b.url));
        assert!(b.headers.contains(&("anthropic-version", "2026-10-21".to_string())));
        assert!(b.headers.contains(&("x-api-key", KEY.to_string())));
        assert_eq!(b.body["model"], "claude-haiku-5-5");
        assert_eq!(b.body["tools"][0]["input_schema"]["required"][0], "place");
        assert_eq!(b.body["tools"][0]["strict"], true);
        assert_eq!(b.body["messages"][0]["role"], "user");
        assert!(b.body.get("temperature").is_none(), "no sampling settings on this API version");
        no_key_outside_headers(&b);
    }

    #[test]
    fn openai_request_with_key_and_with_plan() {
        let b = build(Provider::OpenAi, "gpt-6-luna", &prompt(), Auth::Key(KEY)).unwrap();
        assert_eq!(b.url, "https://api.openai.com/v1/responses");
        assert_eq!(b.headers[0], ("authorization", format!("Bearer {KEY}")));
        assert_eq!(b.body["store"], false);
        assert_eq!(b.body["tools"][0]["type"], "function");
        assert_eq!(b.body["tools"][0]["parameters"]["additionalProperties"], false);
        assert!(!b.stream);
        no_key_outside_headers(&b);
        let p = build(Provider::OpenAi, "gpt-6-luna", &prompt(), Auth::ChatGptPlan(KEY)).unwrap();
        assert!(p.stream);
        assert_eq!(p.body["stream"], true);
        assert_eq!(p.body["store"], false);
        assert!(p.body.get("max_output_tokens").is_none(), "not allowed with a ChatGPT plan");
        assert_eq!(p.body["tools"][0]["type"], "namespace");
        assert_eq!(p.body["tools"][0]["tools"][1]["name"], "show_alerts");
        no_key_outside_headers(&p);
    }

    #[test]
    fn gemini_request() {
        let b = build(Provider::Gemini, "gemini-3.5-flash-lite", &prompt(), Auth::Key(KEY)).unwrap();
        assert_eq!(b.url, "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent");
        assert!(allowed(Provider::Gemini, &b.url));
        assert_eq!(b.headers[0].0, "x-goog-api-key");
        let decl = &b.body["tools"][0]["functionDeclarations"];
        assert!(decl[0]["parameters"].get("additionalProperties").is_none());
        assert_eq!(decl[0]["parameters"]["properties"]["place"]["type"], "string");
        assert!(decl[1].get("parameters").is_none(), "no empty schema for a tool without arguments");
        assert_eq!(b.body["systemInstruction"]["parts"][0]["text"], "You drive a globe.");
        no_key_outside_headers(&b);
        assert!(build(Provider::Gemini, "x/../../evil", &prompt(), Auth::Key(KEY)).is_err());
    }

    #[test]
    fn only_official_https_hosts() {
        assert!(!allowed(Provider::Anthropic, "http://api.anthropic.com/v1/messages"));
        assert!(!allowed(Provider::Anthropic, "https://api.anthropic.com.evil.example/v1"));
        assert!(!allowed(Provider::OpenAi, "https://api.anthropic.com/v1/messages"));
        assert!(allowed(Provider::OpenAi, "https://auth.openai.com/api/accounts/oauth/token"));
        assert!(!allowed(Provider::Local, "https://example.com"));
    }

    #[test]
    fn reads_tool_calls_from_each_provider() {
        let a = json!({"content": [
            {"type": "thinking", "thinking": ""},
            {"type": "text", "text": "Flying to Oslo."},
            {"type": "tool_use", "id": "toolu_1", "name": "fly_to", "input": {"place": "Oslo"}}
        ], "stop_reason": "tool_use"});
        let r = parse(Provider::Anthropic, &a).unwrap();
        assert_eq!(r.text, "Flying to Oslo.");
        assert_eq!(r.calls, vec![("fly_to".to_string(), json!({"place": "Oslo"}))]);

        let o = json!({"status": "completed", "error": null, "output": [
            {"type": "reasoning", "summary": []},
            {"type": "function_call", "name": "fly_to", "arguments": "{\"place\":\"Oslo\"}", "call_id": "call_1"},
            {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "On it."}]}
        ]});
        let r = parse(Provider::OpenAi, &o).unwrap();
        assert_eq!(r.text, "On it.");
        assert_eq!(r.calls[0].1["place"], "Oslo");

        let g = json!({"candidates": [{"content": {"role": "model", "parts": [
            {"text": "thinking...", "thought": true},
            {"functionCall": {"name": "set_layer", "args": {"layer": "ships", "on": true}}},
            {"text": "Ships are on."}
        ]}}]});
        let r = parse(Provider::Gemini, &g).unwrap();
        assert_eq!(r.text, "Ships are on.");
        assert_eq!(r.calls[0].0, "set_layer");

        assert_eq!(
            parse(
                Provider::Anthropic,
                &json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}})
            )
            .unwrap_err(),
            "invalid x-api-key"
        );
        assert!(parse(Provider::Anthropic, &json!({"content": [], "stop_reason": "refusal"})).is_err());
        assert!(parse(Provider::Gemini, &json!({"promptFeedback": {"blockReason": "SAFETY"}})).is_err());
    }

    #[test]
    fn reads_a_responses_stream() {
        let s = "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"status\":\"in_progress\"}}\n\n\
event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[{\"type\":\"function_call\",\"namespace\":\"globe\",\"name\":\"fly_to\",\"arguments\":\"{\\\"place\\\":\\\"Oslo\\\"}\",\"call_id\":\"c1\"}]}}\n\n";
        let v = parse_stream(s).unwrap();
        let r = parse(Provider::OpenAi, &v).unwrap();
        assert_eq!(r.calls[0].0, "fly_to");
        let f = "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"subscription_sharing_usage_limit_exceeded\",\"message\":\"x\"}}}\n";
        assert!(parse_stream(f).unwrap_err().contains("usage limit"));
        assert!(parse_stream("data: {\"type\":\"response.created\"}\n").is_err());
    }
}
