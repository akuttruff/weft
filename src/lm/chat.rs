//! The OpenAI-style chat route: LM Studio renders the prompt and parses tool calls.

use serde_json::{Value, json};

use super::raw::Parser;
use super::sse::each_payload;
use super::{
    Effort, Endpoint, LmError, Message, Reply, Request, Sender, StreamEvent, ToolCall, ToolSpec,
    send, usage_of,
};

pub struct ChatModel {
    pub endpoint: Endpoint,
    pub effort: Option<Effort>,
    client: reqwest::Client,
}

impl ChatModel {
    pub fn new(endpoint: Endpoint, effort: Option<Effort>) -> Self {
        Self {
            endpoint,
            effort,
            client: reqwest::Client::new(),
        }
    }

    /// Stream one turn. Events go to `tx` as they arrive; the whole reply comes back at the end.
    pub async fn stream(&self, req: &Request, tx: &Sender) -> Result<Reply, LmError> {
        let body = self.body(req);
        let res = send(&self.endpoint, &self.client, "/v1/chat/completions", &body).await?;

        let mut reply = Reply::default();
        let mut calls = Calls::default();
        let mut text = TextCalls::new(&req.tools);
        // Rust: the closure borrows `reply` and `calls` mutably for as long as
        // `each_payload` runs; nothing else may touch them until it returns.
        each_payload(res.bytes_stream(), |payload| {
            let v: Value =
                serde_json::from_str(payload).map_err(|e| LmError::Malformed(e.to_string()))?;
            if let Some(usage) = usage_of(&v) {
                reply.usage = usage;
            }
            let Some(choice) = v.pointer("/choices/0") else {
                return Ok(());
            };
            if let Some(delta) = choice.get("delta") {
                for evt in delta_events(delta, &mut calls)
                    .into_iter()
                    .flat_map(|evt| text.read(evt))
                {
                    reply.take(&evt);
                    // Rust: `try_send` never waits. A full channel means the UI
                    // fell behind; dropping a piece of text is better than
                    // stalling the model, and the reply keeps the full text anyway.
                    let _ = tx.try_send(evt);
                }
            }
            reply.cut_off |= super::stopped_at_limit(choice);
            if choice
                .get("finish_reason")
                .and_then(Value::as_str)
                .is_some()
            {
                for call in calls.finish() {
                    reply.take(&StreamEvent::ToolCall(call.clone()));
                    let _ = tx.try_send(StreamEvent::ToolCall(call));
                }
            }
            Ok(())
        })
        .await?;
        for evt in text.finish() {
            reply.take(&evt);
            let _ = tx.try_send(evt);
        }
        Ok(reply)
    }

    fn body(&self, req: &Request) -> Value {
        let mut body = json!({
            "model": self.endpoint.model,
            "messages": req.messages.iter().map(message_json).collect::<Vec<_>>(),
            "stream": true,
            "stream_options": { "include_usage": true },
            "max_tokens": req.max_tokens,
        });
        if !req.tools.is_empty() {
            body["tools"] = req
                .tools
                .iter()
                .map(|t| json!({ "type": "function", "function": t }))
                .collect();
        }
        if let Some(effort) = self.effort {
            body["reasoning_effort"] = json!(effort.as_str());
        }
        body
    }
}

/// One question about one image, without streaming: the picture as a data
/// URL beside the text, the way the OpenAI API takes it.
pub async fn describe_image(
    endpoint: &Endpoint,
    effort: Option<Effort>,
    data_url: &str,
    question: &str,
) -> Result<String, LmError> {
    let client = reqwest::Client::new();
    let mut body = json!({
        "model": endpoint.model,
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": question },
                { "type": "image_url", "image_url": { "url": data_url } }
            ]
        }],
        "stream": false,
        "max_tokens": 1500,
    });
    if let Some(effort) = effort {
        body["reasoning_effort"] = json!(effort.as_str());
    }
    let res = send(endpoint, &client, "/v1/chat/completions", &body).await?;
    let v: Value = res
        .json()
        .await
        .map_err(|e| LmError::Malformed(e.to_string()))?;
    let text = v
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(LmError::Malformed(
            "the model sent no text for the image".into(),
        ));
    }
    Ok(text)
}

/// A message in the chat route's JSON.
fn message_json(m: &Message) -> Value {
    match m {
        Message::System(s) => json!({ "role": "system", "content": s }),
        Message::User(s) => json!({ "role": "user", "content": s }),
        Message::Assistant {
            content,
            reasoning,
            tool_calls,
        } => {
            let mut v = json!({ "role": "assistant", "content": content });
            if let Some(r) = reasoning {
                v["reasoning_content"] = json!(r);
            }
            if !tool_calls.is_empty() {
                v["tool_calls"] = tool_calls
                    .iter()
                    .map(|c| {
                        json!({
                            "id": c.id,
                            "type": "function",
                            "function": { "name": c.name, "arguments": c.arguments.to_string() }
                        })
                    })
                    .collect();
            }
            v
        }
        Message::Tool { call_id, content } => {
            json!({ "role": "tool", "tool_call_id": call_id, "content": content })
        }
    }
}

/// LM Studio parses the model's `<tool_call>` blocks into `tool_calls`, but not
/// always: Qwen4 sometimes runs a sentence straight into the tag
/// ("…the branch.<tool_call>") and LM Studio hands the whole turn back as
/// text. Read as text, the calls never run and the worker's turn looks like an
/// answer. So when tools are on offer, the text goes through the raw route's
/// parser, which picks such blocks out; text without one passes through as is.
struct TextCalls<'a> {
    parser: Option<Parser<'a>>,
}

impl<'a> TextCalls<'a> {
    fn new(tools: &'a [ToolSpec]) -> Self {
        Self {
            parser: (!tools.is_empty()).then(|| Parser::new(false, tools)),
        }
    }

    fn read(&mut self, evt: StreamEvent) -> Vec<StreamEvent> {
        match (&mut self.parser, evt) {
            (Some(parser), StreamEvent::Text(s)) => parser.push(&s),
            (_, evt) => vec![evt],
        }
    }

    fn finish(&mut self) -> Vec<StreamEvent> {
        self.parser.as_mut().map(Parser::finish).unwrap_or_default()
    }
}

/// Tool calls arrive in pieces: an `id` and `name` first, then the arguments as
/// text fragments, keyed by `index`. This gathers them until the turn ends.
#[derive(Default)]
struct Calls {
    partial: Vec<(String, String, String)>, // (id, name, arguments so far), by index
}

impl Calls {
    fn add(&mut self, piece: &Value) {
        let index = piece.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        while self.partial.len() <= index {
            self.partial.push(Default::default());
        }
        let slot = &mut self.partial[index];
        if let Some(id) = piece.get("id").and_then(Value::as_str) {
            slot.0 = id.to_string();
        }
        if let Some(name) = piece.pointer("/function/name").and_then(Value::as_str) {
            slot.1.push_str(name);
        }
        if let Some(args) = piece.pointer("/function/arguments").and_then(Value::as_str) {
            slot.2.push_str(args);
        }
    }

    /// The completed calls, in order. Arguments that are not JSON become `{}`.
    fn finish(&mut self) -> Vec<ToolCall> {
        // Rust: `std::mem::take` swaps the Vec out for an empty one and gives us
        // the old contents, so `self` is left usable.
        std::mem::take(&mut self.partial)
            .into_iter()
            .enumerate()
            .filter(|(_, (_, name, _))| !name.is_empty())
            .map(|(i, (id, name, args))| ToolCall {
                id: if id.is_empty() {
                    format!("call_{i}")
                } else {
                    id
                },
                name,
                arguments: serde_json::from_str(&args).unwrap_or_else(|_| json!({})),
            })
            .collect()
    }
}

/// The events in one streamed `delta`. Tool-call pieces are gathered, not emitted.
fn delta_events(delta: &Value, calls: &mut Calls) -> Vec<StreamEvent> {
    let mut out = Vec::new();
    if let Some(r) = delta.get("reasoning_content").and_then(Value::as_str)
        && !r.is_empty()
    {
        out.push(StreamEvent::Reasoning(r.to_string()));
    }
    if let Some(c) = delta.get("content").and_then(Value::as_str)
        && !c.is_empty()
    {
        out.push(StreamEvent::Text(c.to_string()));
    }
    if let Some(pieces) = delta.get("tool_calls").and_then(Value::as_array) {
        for piece in pieces {
            calls.add(piece);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bash_tool() -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: "bash".into(),
            description: "Run a command".into(),
            parameters: json!({"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}),
        }]
    }

    /// The turn from the session that stalled: a sentence run straight into
    /// two calls, which LM Studio left as text.
    #[test]
    fn calls_left_in_the_text_are_picked_out() {
        let tools = bash_tool();
        let mut text = TextCalls::new(&tools);
        let turn = "I'll check the git state first.<tool_call>\n<function=bash>\n<parameter=command>\ngit status --porcelain\n</parameter>\n</function>\n</tool_call><tool_call>\n<function=bash>\n<parameter=command>\ngit branch -vv\n</parameter>\n</function>\n</tool_call>";
        let mut reply = Reply::default();
        // In uneven pieces, the way the stream sends them.
        for piece in turn.as_bytes().chunks(7) {
            let piece = String::from_utf8(piece.to_vec()).unwrap();
            for evt in text.read(StreamEvent::Text(piece)) {
                reply.take(&evt);
            }
        }
        for evt in text.finish() {
            reply.take(&evt);
        }
        assert_eq!(reply.content, "I'll check the git state first.");
        let commands: Vec<&str> = reply
            .tool_calls
            .iter()
            .map(|c| c.arguments["command"].as_str().unwrap())
            .collect();
        assert_eq!(commands, ["git status --porcelain", "git branch -vv"]);
    }

    #[test]
    fn text_passes_through_untouched_without_tools_or_tags() {
        let mut none = TextCalls::new(&[]);
        let tag = StreamEvent::Text("<tool_call>".into());
        assert_eq!(none.read(tag.clone()), vec![tag]);
        let tools = bash_tool();
        let mut text = TextCalls::new(&tools);
        let mut out = text.read(StreamEvent::Text("All done: 3 files.".into()));
        out.extend(text.finish());
        let joined: String = out
            .iter()
            .map(|e| match e {
                StreamEvent::Text(s) => s.as_str(),
                _ => panic!("only text expected"),
            })
            .collect();
        assert_eq!(joined, "All done: 3 files.");
        let r = StreamEvent::Reasoning("hm".into());
        assert_eq!(text.read(r.clone()), vec![r]);
    }

    #[test]
    fn gathers_a_tool_call_from_pieces() {
        let mut calls = Calls::default();
        let d1 = json!({"tool_calls":[{"index":0,"id":"716522060","type":"function","function":{"name":"read_file","arguments":""}}]});
        let d2 = json!({"tool_calls":[{"index":0,"type":"function","function":{"arguments":"{\"path\":\"notes.txt\"}"}}]});
        assert!(delta_events(&d1, &mut calls).is_empty());
        assert!(delta_events(&d2, &mut calls).is_empty());
        assert_eq!(
            calls.finish(),
            vec![ToolCall {
                id: "716522060".into(),
                name: "read_file".into(),
                arguments: json!({"path": "notes.txt"})
            }]
        );
        assert!(calls.finish().is_empty(), "finish empties the gatherer");
    }

    #[test]
    fn splits_reasoning_from_text() {
        let mut calls = Calls::default();
        let d = json!({"role":"assistant","reasoning_content":"The"});
        assert_eq!(
            delta_events(&d, &mut calls),
            vec![StreamEvent::Reasoning("The".into())]
        );
        let d = json!({"content":"\n\n"});
        assert_eq!(
            delta_events(&d, &mut calls),
            vec![StreamEvent::Text("\n\n".into())]
        );
    }

    #[test]
    fn a_reply_that_hit_the_limit_is_marked_cut_off() {
        use crate::lm::stopped_at_limit;
        assert!(stopped_at_limit(
            &json!({"delta": {}, "finish_reason": "length"})
        ));
        assert!(!stopped_at_limit(
            &json!({"delta": {}, "finish_reason": "stop"})
        ));
        assert!(!stopped_at_limit(
            &json!({"delta": {}, "finish_reason": "tool_calls"})
        ));
        assert!(!stopped_at_limit(&json!({"delta": {"content": "x"}})));
    }

    #[test]
    fn body_carries_tools_and_effort() {
        let model = ChatModel::new(
            Endpoint {
                url: "http://x".into(),
                api_token: None,
                model: "m".into(),
            },
            Some(Effort::Low),
        );
        let req = Request {
            messages: vec![Message::System("s".into()), Message::User("u".into())],
            tools: vec![crate::lm::ToolSpec {
                name: "t".into(),
                description: "d".into(),
                parameters: json!({"type":"object"}),
            }],
            max_tokens: 10,
        };
        let body = model.body(&req);
        assert_eq!(body["reasoning_effort"], "low");
        assert_eq!(body["tools"][0]["function"]["name"], "t");
        assert_eq!(body["messages"][1]["content"], "u");
    }

    #[test]
    fn assistant_message_carries_its_calls() {
        let m = Message::Assistant {
            content: "".into(),
            reasoning: None,
            tool_calls: vec![ToolCall {
                id: "1".into(),
                name: "f".into(),
                arguments: json!({"a": 1}),
            }],
        };
        let v = message_json(&m);
        assert_eq!(v["tool_calls"][0]["function"]["arguments"], "{\"a\":1}");
        assert!(v.get("reasoning_content").is_none());
    }
}
