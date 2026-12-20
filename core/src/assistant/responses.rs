//! The Responses API (`POST {base}/responses`), which a ChatGPT sign-in speaks (M14). What goes in
//! and out is the same as with chat completions ([`super::provider`]): a system text, turns, tools,
//! and back a [`Reply`]. Only the shape on the wire differs.
//!
//! OpenAI's rules for a ChatGPT plan's requests: `store: false` and `stream: true`; the system text
//! as `instructions` (a system message is refused); the whole conversation in `input` every time
//! (no `previous_response_id`); function tools grouped in a namespace; none of `temperature`,
//! `top_p`, `max_output_tokens`, `metadata`, `user` and the like. A request whose tools are not
//! taken is tried again with plain function tools, then without tools, on the same endpoint.
//!
//! As with the other protocol, nothing of the service's own words goes into an error: only its
//! error code is looked at, and only to pick one of the fixed sentences below.

use serde_json::{json, Map, Value};
use tokio::time::timeout;

use super::{
    provider::{
        client, cut_off, declined, effort_name, is_one_piece, plain_result, post, read_capped, stream_error, too_much,
        BodyError, Endpoint, Parts, Sink, Timeouts, Usage, ENDED, MAX_ARGS_CHARS, MAX_BODY, MAX_CALLS, REFUSAL_BODY,
    },
    settings,
    sse::{SseParser, ThinkFilter, MAX_HIDDEN},
    wire::{Reply, ToolCall, ToolSpec, ToolsRefused, Turn},
};
use crate::{Error, Result};

/// The namespace the app's tools are grouped in.
pub const NAMESPACE: &str = "kweb";

/// How the tools go in a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// In one namespace, as a ChatGPT plan's requests want them.
    Namespace,
    /// As plain function tools at the top level.
    Plain,
}

/// ChatGPT refused the access token.
pub const REFUSED: &str =
    "ChatGPT did not accept the sign-in; try again, or sign in to ChatGPT again in the assistant settings";
/// The plan's limit for other apps is used up.
pub const LIMIT: &str =
    "your ChatGPT plan's limit for other apps is used up for now; ChatGPT's Settings › Usage shows it";
/// The account or its workspace may not use its plan in other apps.
pub const NOT_ELIGIBLE: &str = "this ChatGPT account cannot use its plan in other apps (it needs ChatGPT Plus or Pro, and a workspace must allow it)";
/// ChatGPT could not check the plan just now.
pub const UNAVAILABLE: &str = "ChatGPT could not check your plan just now; try again in a moment";
/// A part of the request that ChatGPT does not take.
pub const UNSUPPORTED: &str = "ChatGPT did not accept this request; try another model";

/// The request for a conversation, in the Responses shape. With `tools` empty no tools are sent,
/// and the earlier calls and results go as plain text (as [`super::provider::chat_parts`] does).
pub fn parts(ep: &Endpoint, system: &str, turns: &[Turn], tools: &[ToolSpec], shape: Shape) -> Parts {
    let mut input: Vec<Value> = Vec::new();
    let message = |role: &str, text: &str| json!({"type": "message", "role": role, "content": text});
    if tools.is_empty() {
        let mut last: Option<(&str, String)> = None;
        for turn in turns {
            let (role, text) = match turn {
                Turn::User(text) => ("user", text.clone()),
                Turn::Assistant { text, .. } => ("assistant", text.clone()),
                Turn::Results(results) => ("user", results.iter().map(plain_result).collect::<Vec<_>>().join("\n\n")),
            };
            if text.trim().is_empty() {
                continue;
            }
            match &mut last {
                Some((r, whole)) if *r == role => {
                    whole.push_str("\n\n");
                    whole.push_str(&text);
                }
                _ => {
                    if let Some((r, whole)) = last.take() {
                        input.push(message(r, &whole));
                    }
                    last = Some((role, text));
                }
            }
        }
        if let Some((r, whole)) = last {
            input.push(message(r, &whole));
        }
    } else {
        let mut after_results = false;
        for turn in turns {
            match turn {
                Turn::User(text) => {
                    if after_results {
                        input.push(message("assistant", ENDED));
                    }
                    input.push(message("user", text));
                }
                Turn::Assistant { text, calls, raw } => {
                    if !text.trim().is_empty() {
                        input.push(message("assistant", text));
                    }
                    let kept =
                        raw.as_ref().and_then(|r| r["responses_items"].as_array()).filter(|i| i.len() == calls.len());
                    match kept {
                        // What the service sent, sent back as it came (its namespace with it), without
                        // ids: nothing is stored at OpenAI, so an id would name nothing.
                        Some(items) => input.extend(items.iter().map(|item| {
                            let mut item = item.clone();
                            if let Some(o) = item.as_object_mut() {
                                o.remove("id");
                                o.remove("status");
                            }
                            item
                        })),
                        None => input.extend(calls.iter().map(|c| {
                            json!({"type": "function_call", "call_id": c.id, "name": c.name, "arguments": c.args.to_string()})
                        })),
                    }
                }
                Turn::Results(results) => input.extend(
                    results
                        .iter()
                        .map(|r| json!({"type": "function_call_output", "call_id": r.id, "output": r.content})),
                ),
            }
            after_results = matches!(turn, Turn::Results(_));
        }
    }
    let mut body = json!({
        "model": ep.model,
        "stream": true,
        "store": false,
        "instructions": system,
        "input": input,
    });
    if let Some(level) = effort_name(ep.effort) {
        body["reasoning"] = json!({"effort": level});
    }
    if !tools.is_empty() {
        let functions: Vec<Value> = tools
            .iter()
            .map(|t| json!({"type": "function", "name": t.name, "description": t.description, "parameters": t.schema, "strict": false}))
            .collect();
        body["tools"] = match shape {
            Shape::Namespace => json!([{
                "type": "namespace",
                "name": NAMESPACE,
                "description": "The mail app's own tools: the user's mail, calendar, tasks and contacts.",
                "tools": functions,
            }]),
            Shape::Plain => Value::Array(functions),
        };
    }
    Parts {
        url: format!("{}/responses", ep.base_url.trim_end_matches('/')),
        headers: ep.key.iter().map(|k| ("authorization", format!("Bearer {k}"))).collect(),
        body,
    }
}

/// The error code of a refused request or of an error event: `error.code`, `code`, or `detail`
/// when it is a single word. Only used to pick a sentence.
fn code_of(v: &Value) -> String {
    let word = |x: &Value| x.as_str().filter(|s| !s.contains(char::is_whitespace)).map(str::to_owned);
    word(&v["error"]["code"])
        .or_else(|| word(&v["code"]))
        .or_else(|| word(&v["response"]["error"]["code"]))
        .or_else(|| word(&v["detail"]))
        .unwrap_or_default()
}

/// The sentence for an error code (from a refused request or the stream).
fn coded(code: &str) -> Option<Error> {
    Some(Error::temporary(match code {
        "subscription_sharing_usage_limit_exceeded" => LIMIT,
        "subscription_sharing_user_not_eligible" | "chatpass_v2_scope_not_authorized" => NOT_ELIGIBLE,
        "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" => UNAVAILABLE,
        "subscription_sharing_invalid_user" | "chatpass_v2_invalid_authorization_context" => REFUSED,
        "subscription_sharing_unsupported_capability" | "subscription_sharing_route_not_supported" => UNSUPPORTED,
        "model_not_found" => super::provider::UNKNOWN_MODEL,
        _ => return None,
    }))
}

/// What to say about a refused request; `body` is read only for its error code.
fn refusal(status: u16, body: &[u8]) -> Error {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    if let Some(e) = coded(&code_of(&v)) {
        return e;
    }
    Error::temporary(match status {
        401 => REFUSED,
        403 => NOT_ELIGIBLE,
        429 => LIMIT,
        503 => UNAVAILABLE,
        _ => return super::provider::status_error(status),
    })
}

/// Whether a refused request's body is about its tools: an unsupported option named `tools`, or a
/// message about tools or namespaces. Only this one fact is taken from it. A complaint about the
/// conversation (a call without its answer, an input item) or about a tool's schema is not: dropping
/// the tools would not help, and the chat would wrongly be told the model cannot use them.
fn about_tools(body: &[u8]) -> bool {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let param = v["error"]["param"].as_str().unwrap_or_default().to_ascii_lowercase();
    if param.starts_with("tools") {
        return true;
    }
    if param.starts_with("input") {
        return false;
    }
    let lower = body.to_ascii_lowercase();
    let has = |w: &str| lower.windows(w.len()).any(|x| x == w.as_bytes());
    const ABOUT_THE_REQUEST: [&str; 5] = ["call_id", "function_call_output", "schema", "properties", "no tool output"];
    if ABOUT_THE_REQUEST.iter().any(|w| has(w)) {
        return false;
    }
    has("tool") || has("namespace") || has("function")
}

/// One answer being read: the visible text, the calls, and what goes back with them.
struct Reader<'a> {
    think: ThinkFilter,
    sink: Sink<'a>,
    calls: Vec<ToolCall>,
    items: Vec<Value>,
    args_chars: usize,
    finished: bool,
    usage: Usage,
}

impl<'a> Reader<'a> {
    fn new(on_text: &'a mut (dyn FnMut(&str) + Send)) -> Reader<'a> {
        Reader {
            think: ThinkFilter::default(),
            sink: Sink { answer: String::new(), chars: 0, on_text },
            calls: Vec::new(),
            items: Vec::new(),
            args_chars: 0,
            finished: false,
            usage: Usage::default(),
        }
    }

    fn begun(&self) -> bool {
        !self.sink.answer.is_empty() || !self.calls.is_empty()
    }

    fn text(&mut self, piece: &str) -> Result<()> {
        let shown = self.think.push(piece);
        if self.think.hidden > MAX_HIDDEN {
            return Err(Error::temporary("the model kept thinking for too long and was stopped"));
        }
        self.sink.push(&shown)
    }

    /// A function call that came whole.
    fn call(&mut self, item: &Value, prior: usize) -> Result<()> {
        let args = match &item["arguments"] {
            Value::String(text) => text.clone(),
            whole @ Value::Object(_) => whole.to_string(),
            _ => String::new(),
        };
        self.args_chars += args.chars().count();
        if self.args_chars > MAX_ARGS_CHARS {
            return Err(too_much());
        }
        if self.calls.len() >= MAX_CALLS {
            return Ok(());
        }
        let raw_name = item["name"].as_str().unwrap_or_default();
        // A namespaced call may name its tool with the namespace in front.
        let name = [".", "__", "/", ":"]
            .iter()
            .find_map(|sep| raw_name.strip_prefix(&format!("{NAMESPACE}{sep}")))
            .unwrap_or(raw_name)
            .to_string();
        let id = item["call_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("call_{}", prior + self.calls.len() + 1));
        let mut kept = Map::new();
        for (key, value) in item.as_object().into_iter().flatten() {
            if !matches!(key.as_str(), "id" | "status") {
                kept.insert(key.clone(), value.clone());
            }
        }
        kept.insert("call_id".into(), Value::String(id.clone()));
        kept.insert("arguments".into(), Value::String(args.clone()));
        self.items.push(Value::Object(kept));
        self.calls.push(ToolCall { id, name, args: super::provider::object_or_empty(&args) });
        Ok(())
    }

    /// One `data` payload of the stream, or the whole answer of a service that ignored `stream`.
    fn event(&mut self, data: &str, prior: usize) -> Result<()> {
        let Ok(event) = serde_json::from_str::<Value>(data) else { return Ok(()) };
        match event["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" => self.text(event["delta"].as_str().unwrap_or_default())?,
            "response.refusal.done" => return Err(declined()),
            "response.output_item.done" if event["item"]["type"] == "function_call" => {
                self.call(&event["item"], prior)?
            }
            "response.completed" => {
                self.usage.note_value(&event["response"]["usage"]);
                self.finished = true;
            }
            "response.incomplete" => {
                return Err(match event["response"]["incomplete_details"]["reason"].as_str() {
                    Some("content_filter") => declined(),
                    _ => cut_off(),
                })
            }
            "response.failed" | "error" => return Err(coded(&code_of(&event)).unwrap_or_else(stream_error)),
            // A whole response object (a service that ignored `stream`).
            "" if event["object"] == "response" => {
                for item in event["output"].as_array().into_iter().flatten() {
                    match item["type"].as_str() {
                        Some("function_call") => self.call(item, prior)?,
                        Some("message") => {
                            for part in item["content"].as_array().into_iter().flatten() {
                                if part["type"] == "output_text" {
                                    self.text(part["text"].as_str().unwrap_or_default())?;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                match event["status"].as_str() {
                    Some("completed") => self.finished = true,
                    Some("incomplete") => return Err(cut_off()),
                    _ => return Err(stream_error()),
                }
                self.usage.note_value(&event["usage"]);
            }
            _ => {}
        }
        Ok(())
    }

    fn finish(mut self) -> Result<(Reply, Usage)> {
        let rest = self.think.finish();
        self.sink.push(&rest)?;
        let text = self.think.after_orphan_close(self.sink.answer.trim()).trim().to_string();
        if text.is_empty() && self.calls.is_empty() {
            return Err(Error::temporary("the service sent an empty answer"));
        }
        let raw = (!self.items.is_empty()).then(|| json!({ "responses_items": self.items }));
        Ok((Reply { text, calls: self.calls, raw }, self.usage))
    }
}

/// Reads a successful response to the end.
async fn read(response: reqwest::Response, timeouts: Timeouts, reader: &mut Reader<'_>, prior: usize) -> Result<()> {
    if is_one_piece(&response) {
        let body = match read_capped(response, MAX_BODY, timeouts.first).await {
            Ok(body) => body,
            Err(BodyError::TooLarge) => {
                return Err(Error::temporary("the answer grew longer than expected and was stopped"))
            }
            Err(BodyError::Broken) => return Err(Error::temporary("the service stopped answering")),
        };
        return reader.event(&String::from_utf8_lossy(&body), prior);
    }
    let mut response = response;
    let mut sse = SseParser::default();
    'stream: loop {
        let limit = if reader.begun() { timeouts.idle } else { timeouts.first };
        let chunk = match timeout(limit, response.chunk()).await {
            Err(_) => return Err(Error::temporary("the service stopped answering")),
            Ok(Err(_)) | Ok(Ok(None)) => break,
            Ok(Ok(Some(chunk))) => chunk,
        };
        for data in sse.feed(&chunk)? {
            reader.event(&data, prior)?;
            if reader.finished {
                break 'stream;
            }
        }
    }
    if let Some(data) = sse.finish()?.filter(|_| !reader.finished) {
        reader.event(&data, prior)?;
    }
    if !reader.finished {
        return Err(Error::temporary("the connection to the service broke while it was answering"));
    }
    Ok(())
}

/// [`super::provider::complete_with_usage`] for the Responses API.
pub async fn complete(
    ep: &Endpoint,
    system: &str,
    user: &str,
    timeouts: Timeouts,
    on_text: &mut (dyn FnMut(&str) + Send),
) -> Result<(String, Usage)> {
    let url = settings::check_base_url(&ep.base_url)?;
    let host = settings::host_label(&url);
    let client = client(timeouts.connect, None)?;
    let response =
        post(&client, parts(ep, system, &[Turn::User(user.to_string())], &[], Shape::Namespace), &host, timeouts)
            .await?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = read_capped(response, REFUSAL_BODY, timeouts.idle).await.unwrap_or_default();
        return Err(refusal(status, &body));
    }
    let mut reader = Reader::new(on_text);
    read(response, timeouts, &mut reader, 0).await?;
    let (reply, usage) = reader.finish()?;
    if reply.text.is_empty() {
        return Err(Error::temporary("the service sent an empty answer"));
    }
    Ok((reply.text, usage))
}

/// [`super::provider::converse_with_usage`] for the Responses API. A 400 about the tools is tried
/// again with plain function tools, then without tools (reported as `ToolsRefused::Yes`); a third
/// refusal is `Error::ToolsUnsupported`. At most three requests, all to the same endpoint.
pub async fn converse(
    ep: &Endpoint,
    system: &str,
    turns: &[Turn],
    tools: &[ToolSpec],
    timeouts: Timeouts,
    on_text: &mut (dyn FnMut(&str) + Send),
) -> Result<(Reply, ToolsRefused, Usage)> {
    let url = settings::check_base_url(&ep.base_url)?;
    let host = settings::host_label(&url);
    let client = client(timeouts.connect, None)?;
    let mut refused = ToolsRefused::No;
    let mut shape = (!tools.is_empty()).then_some(Shape::Namespace);
    let request = |shape: Option<Shape>| match shape {
        Some(shape) => parts(ep, system, turns, tools, shape),
        None => parts(ep, system, turns, &[], Shape::Namespace),
    };
    let mut response = post(&client, request(shape), &host, timeouts).await?;
    while !response.status().is_success() {
        let status = response.status().as_u16();
        let body = read_capped(response, REFUSAL_BODY, timeouts.idle).await.unwrap_or_default();
        let next = match shape {
            Some(Shape::Namespace) if status == 400 && about_tools(&body) => Some(Some(Shape::Plain)),
            Some(Shape::Plain) if status == 400 && about_tools(&body) => Some(None),
            _ => None,
        };
        match next {
            Some(next) => {
                shape = next;
                if shape.is_none() {
                    refused = ToolsRefused::Yes;
                }
            }
            None if refused == ToolsRefused::Yes && status == 400 => return Err(Error::ToolsUnsupported),
            None => return Err(refusal(status, &body)),
        }
        response = post(&client, request(shape), &host, timeouts).await?;
    }
    let prior = turns
        .iter()
        .map(|turn| match turn {
            Turn::Assistant { calls, .. } => calls.len(),
            _ => 0,
        })
        .sum();
    let mut reader = Reader::new(on_text);
    read(response, timeouts, &mut reader, prior).await?;
    let (reply, usage) = reader.finish()?;
    Ok((reply, refused, usage))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{assistant::wire::ToolResult, model::AiEffort};

    fn ep() -> Endpoint {
        Endpoint {
            base_url: "https://api.openai.com/v1".into(),
            model: "gpt-x".into(),
            effort: AiEffort::Default,
            key: Some("tok".into()),
            responses: true,
        }
    }

    fn spec() -> ToolSpec {
        ToolSpec { name: "search_mail", description: "Searches.", schema: json!({"type": "object", "properties": {}}) }
    }

    #[test]
    fn a_request_has_the_plan_rules() {
        let p = parts(&ep(), "sys", &[Turn::User("hi".into())], &[], Shape::Namespace);
        assert_eq!(p.url, "https://api.openai.com/v1/responses");
        assert_eq!(p.body["store"], false);
        assert_eq!(p.body["stream"], true);
        assert_eq!(p.body["instructions"], "sys");
        assert_eq!(p.body["input"], json!([{"type": "message", "role": "user", "content": "hi"}]));
        for refused in
            ["temperature", "top_p", "max_output_tokens", "metadata", "user", "previous_response_id", "tools"]
        {
            assert!(p.body.get(refused).is_none(), "{refused}");
        }
        assert_eq!(p.headers, vec![("authorization", "Bearer tok".to_string())]);
        let high = Endpoint { effort: AiEffort::High, ..ep() };
        assert_eq!(parts(&high, "s", &[], &[], Shape::Plain).body["reasoning"], json!({"effort": "high"}));
    }

    #[test]
    fn tools_go_in_a_namespace_or_plain_and_calls_go_back_as_they_came() {
        let call = ToolCall { id: "c1".into(), name: "search_mail".into(), args: json!({"q": "x"}) };
        let item = json!({"type": "function_call", "id": "fc_1", "status": "completed", "call_id": "c1",
                          "name": "search_mail", "namespace": "kweb", "arguments": "{\"q\":\"x\"}"});
        let turns = vec![
            Turn::User("find".into()),
            Turn::Assistant { text: String::new(), calls: vec![call], raw: Some(json!({"responses_items": [item]})) },
            Turn::Results(vec![ToolResult {
                id: "c1".into(),
                name: "search_mail".into(),
                content: "hit".into(),
                is_error: false,
            }]),
            Turn::User("more".into()),
        ];
        let p = parts(&ep(), "s", &turns, &[spec()], Shape::Namespace);
        assert_eq!(p.body["tools"][0]["type"], "namespace");
        assert_eq!(p.body["tools"][0]["tools"][0]["name"], "search_mail");
        let input = p.body["input"].as_array().unwrap();
        assert_eq!(
            input[1],
            json!({"type": "function_call", "call_id": "c1", "name": "search_mail", "namespace": "kweb", "arguments": "{\"q\":\"x\"}"})
        );
        assert_eq!(input[2], json!({"type": "function_call_output", "call_id": "c1", "output": "hit"}));
        assert_eq!(input[3]["content"], ENDED);
        let plain = parts(&ep(), "s", &turns, &[spec()], Shape::Plain);
        assert_eq!(plain.body["tools"][0]["type"], "function");
        // Without tools the calls are left out and the results go as text.
        let none = parts(&ep(), "s", &turns, &[], Shape::Plain);
        assert!(none.body["input"].as_array().unwrap().iter().all(|i| i["type"] == "message"));
    }

    #[test]
    fn the_stream_gives_text_calls_and_usage() {
        let mut heard = String::new();
        let mut on_text = |p: &str| heard.push_str(p);
        let mut r = Reader::new(&mut on_text);
        r.event(r#"{"type":"response.created"}"#, 0).unwrap();
        r.event(r#"{"type":"response.output_text.delta","delta":"Hel"}"#, 0).unwrap();
        r.event(r#"{"type":"response.output_text.delta","delta":"lo"}"#, 0).unwrap();
        r.event(r#"{"type":"response.output_item.done","item":{"type":"function_call","id":"fc","call_id":"c9","name":"kweb.read_message","namespace":"kweb","arguments":"{\"id\":\"m\"}"}}"#, 0).unwrap();
        r.event(
            r#"{"type":"response.completed","response":{"usage":{"input_tokens":10,"input_tokens_details":{"cached_tokens":7},"output_tokens":3}}}"#,
            0,
        )
        .unwrap();
        assert!(r.finished);
        let (reply, usage) = r.finish().unwrap();
        assert_eq!(reply.text, "Hello");
        assert_eq!(reply.calls[0].name, "read_message");
        assert_eq!(reply.calls[0].args, json!({"id": "m"}));
        assert_eq!(reply.raw.unwrap()["responses_items"][0]["call_id"], "c9");
        assert_eq!(usage, Usage { input: Some(10), output: Some(3), cached: Some(7) });
        assert_eq!(heard, "Hello");

        // Whole non-streamed response also reads cached_tokens, and drops counts above input_tokens.
        let mut on_text = |_: &str| {};
        let mut whole = Reader::new(&mut on_text);
        whole
            .event(
                r#"{"object":"response","status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"Hi"}]}],"usage":{"input_tokens":20,"input_tokens_details":{"cached_tokens":12},"output_tokens":4}}"#,
                0,
            )
            .unwrap();
        let (_, usage) = whole.finish().unwrap();
        assert_eq!(usage, Usage { input: Some(20), output: Some(4), cached: Some(12) });

        let mut on_text = |_: &str| {};
        let mut bogus = Reader::new(&mut on_text);
        bogus
            .event(
                r#"{"object":"response","status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"Hi"}]}],"usage":{"input_tokens":10,"input_tokens_details":{"cached_tokens":11},"output_tokens":2}}"#,
                0,
            )
            .unwrap();
        let (_, usage) = bogus.finish().unwrap();
        assert_eq!(usage, Usage { input: Some(10), output: Some(2), cached: None });
    }

    #[test]
    fn responses_chat_keeps_stable_prefix_and_plan_rules_across_rounds_and_turns() {
        use crate::{
            assistant::{
                chat::{self, Chat, Model},
                prompts, request, tools,
            },
            model::{
                Agenda, AiActionMode, Calendar, EventDetail, Label, Mailbox, MessageBody, MessageHeader, SearchFilter,
                SearchResult,
            },
        };

        struct EmptyReader;
        impl tools::Reader for EmptyReader {
            fn folders(&self) -> Result<Vec<Mailbox>> {
                Ok(Vec::new())
            }
            fn list(&self, _: &str, _: u32) -> Result<Vec<MessageHeader>> {
                Ok(Vec::new())
            }
            fn search(&self, _: &str, _: &SearchFilter, _: u32) -> Result<SearchResult> {
                Ok(SearchResult { messages: Vec::new(), from_cache: false })
            }
            fn header(&self, _: &str) -> Result<Option<MessageHeader>> {
                Ok(None)
            }
            fn body(&self, _: &str) -> Result<MessageBody> {
                Err(Error::invalid("none"))
            }
            fn thread(&self, _: &str) -> Result<Vec<MessageHeader>> {
                Ok(Vec::new())
            }
            fn labels(&self) -> Result<Vec<Label>> {
                Ok(Vec::new())
            }
            fn labels_of(&self, _: &[String]) -> Result<std::collections::HashMap<String, Vec<String>>> {
                Ok(std::collections::HashMap::new())
            }
            fn calendars(&self) -> Result<Vec<Calendar>> {
                Ok(Vec::new())
            }
            fn agenda(&self, _: i64, _: i64, _: &str) -> Result<Agenda> {
                Ok(Agenda { entries: Vec::new(), from_cache: false })
            }
            fn event(&self, _: &str, _: Option<&str>) -> Result<EventDetail> {
                Err(Error::invalid("none"))
            }
        }

        struct RecordingResponses {
            ep: Endpoint,
            prefs: String,
            replies: std::collections::VecDeque<Reply>,
            bodies: Vec<Value>,
        }
        impl Model for RecordingResponses {
            fn preferences(&self) -> &str {
                &self.prefs
            }
            fn turn(
                &mut self,
                system: &str,
                turns: &[Turn],
                tools: &[ToolSpec],
                _: &mut (dyn FnMut(&str) + Send),
            ) -> Result<(Reply, ToolsRefused)> {
                self.bodies.push(parts(&self.ep, system, turns, tools, Shape::Namespace).body);
                Ok((self.replies.pop_front().unwrap(), ToolsRefused::No))
            }
            fn cancelled(&self) -> bool {
                false
            }
        }

        let item = json!({
            "type": "function_call",
            "call_id": "c1",
            "name": "list_folders",
            "namespace": NAMESPACE,
            "arguments": "{}",
        });
        let call = ToolCall { id: "c1".into(), name: "list_folders".into(), args: json!({}) };
        let mut model = RecordingResponses {
            ep: ep(),
            prefs: "Keep it brief.".into(),
            replies: std::collections::VecDeque::from([
                Reply { text: String::new(), calls: vec![call], raw: Some(json!({"responses_items": [item]})) },
                Reply { text: "No folders.".into(), calls: Vec::new(), raw: None },
                Reply { text: "Still none.".into(), calls: Vec::new(), raw: None },
            ]),
            bodies: Vec::new(),
        };
        let mut chat = Chat::new("c1", "a1");
        let env = tools::Env {
            zone: "Europe/Berlin",
            now: 0,
            actions: AiActionMode::AskFirst,
            limits: request::Limits::SMALL,
        };
        chat::send(
            &mut chat,
            "Folders?",
            &env,
            "2026-12-20, Sunday",
            &mut model,
            &EmptyReader,
            &mut |_| {},
            &mut |_| {},
        )
        .unwrap();
        chat::send(&mut chat, "Sure?", &env, "2026-12-20, Sunday", &mut model, &EmptyReader, &mut |_| {}, &mut |_| {})
            .unwrap();

        assert_eq!(model.bodies.len(), 3);
        let expected_instructions = prompts::chat_system(AiActionMode::AskFirst, false, false, false);
        for body in &model.bodies {
            assert_eq!(body["store"], false);
            assert_eq!(body["stream"], true);
            assert_eq!(body["instructions"], expected_instructions);
            assert!(!body["instructions"].as_str().unwrap().contains("Keep it brief."));
            assert!(!body["instructions"].as_str().unwrap().contains("Today is "));
            for forbidden in [
                "temperature",
                "top_p",
                "max_output_tokens",
                "metadata",
                "user",
                "previous_response_id",
                "stream_options",
                "prompt_cache_key",
            ] {
                assert!(body.get(forbidden).is_none(), "forbidden field {forbidden}");
            }
        }
        // Tools and instructions are byte-identical across every round and follow-up turn.
        assert_eq!(model.bodies[0]["instructions"].to_string(), model.bodies[1]["instructions"].to_string());
        assert_eq!(model.bodies[0]["instructions"].to_string(), model.bodies[2]["instructions"].to_string());
        assert_eq!(model.bodies[0]["tools"].to_string(), model.bodies[1]["tools"].to_string());
        assert_eq!(model.bodies[0]["tools"].to_string(), model.bodies[2]["tools"].to_string());
        // Earlier input items are byte-identical across tool rounds AND across follow-up turns.
        let i0 = model.bodies[0]["input"].as_array().unwrap();
        let i1 = model.bodies[1]["input"].as_array().unwrap();
        let i2 = model.bodies[2]["input"].as_array().unwrap();
        assert_eq!(i0[0].to_string(), i1[0].to_string());
        assert_eq!(
            i1[..3].iter().map(ToString::to_string).collect::<Vec<_>>(),
            i2[..3].iter().map(ToString::to_string).collect::<Vec<_>>()
        );
        let first_user = i0[0]["content"].as_str().unwrap();
        assert!(first_user.starts_with("<user_instructions>\nKeep it brief.\n</user_instructions>\n\nToday is 2026-12-20, Sunday. The user's time zone is Europe/Berlin.\n\n"));
        assert_eq!(i2.last().unwrap()["content"], "<text>\nSure?\n</text>");
        // Never persisted in chat.turns.
        assert_eq!(chat.turns[0], Turn::User("<text>\nFolders?\n</text>".into()));
    }

    #[test]
    fn errors_say_a_fixed_sentence() {
        let mut on_text = |_: &str| {};
        let mut r = Reader::new(&mut on_text);
        let e = r
            .event(r#"{"type":"error","code":"subscription_sharing_usage_limit_exceeded","message":"secret words"}"#, 0)
            .unwrap_err();
        assert_eq!(e.to_string(), Error::temporary(LIMIT).to_string());
        let e = r
            .event(
                r#"{"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}"#,
                0,
            )
            .unwrap_err();
        assert!(e.to_string().contains("cut off"));
        assert_eq!(refusal(401, b"{}").to_string(), Error::temporary(REFUSED).to_string());
        assert_eq!(
            refusal(403, br#"{"error":{"code":"subscription_sharing_user_not_eligible","message":"x"}}"#).to_string(),
            Error::temporary(NOT_ELIGIBLE).to_string()
        );
        assert!(!refusal(400, br#"{"error":{"message":"tok secret"}}"#).to_string().contains("secret"));
        assert!(about_tools(br#"{"error":{"code":"subscription_sharing_unsupported_capability","param":"tools[0]"}}"#));
        assert!(!about_tools(br#"{"error":{"code":"x","param":"model"}}"#));
        // About the conversation, not about tools being offered.
        assert!(!about_tools(
            br#"{"error":{"message":"No tool output found for function call call_1.","param":"input"}}"#
        ));
        assert!(!about_tools(br#"{"error":{"message":"Invalid schema for function 'search_mail'"}}"#));
        assert!(about_tools(br#"{"error":{"message":"Namespaces are not supported for this model"}}"#));
    }
}
