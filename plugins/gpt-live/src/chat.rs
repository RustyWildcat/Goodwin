use goodwin_error::{Context, Result, ensure};
use goodwin_plugin::{
    provider::{ChatMessage, ChatRequest, ChatRole, Completion, FunctionCall, ToolCall, ToolKind},
    services::guest::WebSocket,
};
use goodwin_realtime::compatible::upstream_error;
use serde_json::{Value, json};

pub(super) fn account_models() -> Result<Vec<String>> {
    use goodwin_plugin::services::{HttpBody, HttpRequest, HttpResponse, Request, guest};
    use std::io::{BufReader, Read};
    let head: HttpResponse = serde_json::from_slice(&guest::call_vec(
        Request::HttpStart {
            request: HttpRequest {
                path: vec!["models".into()],
                get: true,
                query: vec![],
                accept: None,
                timeout_ms: 8_000,
                body: HttpBody::Empty,
            },
        },
        &[],
        4096,
    )?)?;
    ensure!(
        head.status == 200,
        "Model listing returned HTTP {}",
        head.status
    );
    struct Body;
    impl Read for Body {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            guest::http_read(buf)
        }
    }
    impl Drop for Body {
        fn drop(&mut self) {
            let _ = guest::call(Request::HttpClose, &[], &mut []);
        }
    }
    let body: Value = serde_json::from_reader(BufReader::new(Body.take(512 * 1024)))?;
    Ok(body["data"]
        .as_array()
        .context("Missing OpenAI models")?
        .iter()
        .filter_map(|m| m["id"].as_str())
        .filter(|id| id.starts_with("gpt-realtime"))
        .map(str::to_owned)
        .collect())
}

pub(super) fn complete(request: ChatRequest) -> Result<Completion> {
    let model = match request.selection.model {
        Some(model) => model,
        None => super::catalog()?
            .default
            .context("No supported chat model for this project")?,
    };
    let mut socket = WebSocket::open(vec![("model".into(), model)])?;
    let mut input = Vec::new();
    let mut instructions = Vec::new();
    for message in request.messages {
        let text = message.content.as_deref().unwrap_or_default();
        match message.role {
            ChatRole::System => instructions.push(text.to_owned()),
            ChatRole::Tool => input.push(json!({"type":"function_call_output",
                "call_id":message.tool_call_id.context("Missing call ID")?, "output":text})),
            ChatRole::Assistant | ChatRole::User => {
                if !text.is_empty() {
                    let kind = if message.role == ChatRole::User {
                        "input_text"
                    } else {
                        "output_text"
                    };
                    input.push(json!({"type":"message","role":message.role,"content":[{"type":kind,"text":text}]}));
                }
                for call in message.tool_calls {
                    input.push(json!({"type":"function_call","call_id":call.id,
                        "name":call.function.name,"arguments":call.function.arguments}));
                }
            }
        }
    }
    let tools: Vec<_> = request
        .tools
        .into_iter()
        .map(|tool| {
            let mut function = serde_json::to_value(tool)?["function"].take();
            function["type"] = "function".into();
            Ok(function)
        })
        .collect::<Result<_>>()?;
    let mut response = json!({"conversation":"none","output_modalities":["text"],"input":input,
        "instructions":instructions.join("\n"),"tools":tools,"max_output_tokens":request.max_completion_tokens});
    if let Some(choice) = request.tool_choice {
        response["tool_choice"] = serde_json::to_value(choice)?;
    }
    socket.send_text(&serde_json::to_vec(
        &json!({"type":"response.create","response":response}),
    )?)?;
    loop {
        let data = socket
            .receive(55_000)?
            .context("Timed out waiting for realtime chat")?;
        let event: Value = serde_json::from_slice(&data)?;
        match event["type"].as_str() {
            Some("error") => return Err(upstream_error(&event["error"])),
            Some("response.done") => return completion(&event["response"]),
            _ => {}
        }
    }
}

fn completion(response: &Value) -> Result<Completion> {
    if response["status"] == "failed" {
        return Err(upstream_error(&response["status_details"]["error"]));
    }
    ensure!(
        response["status"] == "completed",
        "Realtime chat did not complete"
    );
    let mut text = String::new();
    let mut calls = Vec::new();
    for item in response["output"]
        .as_array()
        .context("Missing response output")?
    {
        match item["type"].as_str() {
            Some("message") => {
                for part in item["content"]
                    .as_array()
                    .context("Missing message content")?
                {
                    if part["type"] == "output_text" || part["type"] == "text" {
                        text.push_str(part["text"].as_str().context("Missing reply text")?);
                    }
                }
            }
            Some("function_call") => calls.push(ToolCall {
                id: item["call_id"].as_str().context("Missing call ID")?.into(),
                kind: ToolKind::Function,
                function: FunctionCall {
                    name: item["name"]
                        .as_str()
                        .context("Missing function name")?
                        .into(),
                    arguments: item["arguments"]
                        .as_str()
                        .context("Missing function arguments")?
                        .into(),
                },
            }),
            _ => {}
        }
    }
    ensure!(
        !text.is_empty() || !calls.is_empty(),
        "Empty realtime chat reply"
    );
    Ok(Completion {
        message: ChatMessage {
            content: (!text.is_empty()).then_some(text),
            tool_calls: calls,
            ..Default::default()
        },
    })
}
