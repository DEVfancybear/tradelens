//! OpenAI's Responses API, asked with a key or with the token of a ChatGPT plan. The two differ in
//! how the tools are given and in the errors of a plan.

use std::ops::ControlFlow;
use std::time::Duration;

use serde_json::{Value, json};
use tradelens_core::assistant::Tool;

use super::{
    AiError, Answer, Ask, Effort, Family, Message, Model, Replay, Service, ToolCall, Tried, Watch, first_image_sent,
    image_label,
};
use crate::http::{Http, Request, Response};

pub(super) const BASE_URL: &str = "https://api.openai.com/v1";

/// The namespace the tools are grouped in, which the route of a plan asks for.
const NAMESPACE: &str = "journal";
/// The first generation whose models take tools and images on this API.
const OLDEST_GENERATION: f32 = 5.0;
/// Parts of the names of models that do something else than hold a conversation.
const OTHER_MODELS: [&str; 11] = [
    "audio",
    "image",
    "realtime",
    "transcribe",
    "tts",
    "search",
    "instruct",
    "codex",
    "embedding",
    "live",
    "moderation",
];

/// How a request is paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Route {
    Key,
    Plan,
}

pub(super) fn ask(
    http: &Http,
    base: &str,
    token: &str,
    route: Route,
    ask: &Ask<'_>,
    watch: &mut Watch<'_>,
) -> Tried<Answer> {
    let body = body(ask, route);
    let request =
        Request::post(format!("{base}/responses")).bearer(token).header("Accept", "text/event-stream").json(&body);
    let mut answer = Collected::default();
    let response = http
        .events(&request, &mut |event| {
            answer.take(event, watch);
            if answer.ended() { ControlFlow::Break(()) } else { watch.go_on() }
        })
        .map_err(|error| {
            // Broken off in the middle of an answer, or never connected.
            (if answer.is_empty() { error.into() } else { AiError::Interrupted }, None)
        })?;
    if !response.is_success() {
        return Err(refused(&response, route, ask.model));
    }
    if watch.go_on().is_break() {
        return Err((AiError::Stopped, None));
    }
    answer.finish(route, ask.model).map_err(|failure| (failure, None))
}

fn body(ask: &Ask<'_>, route: Route) -> Value {
    let mut body = json!({
        "model": ask.model,
        "instructions": ask.instructions,
        "input": input(ask.messages),
        // Nothing of the conversation is kept by the service: it is sent whole each time.
        "store": false,
        "stream": true,
    });
    if let Some(effort) = ask.effort {
        body["reasoning"] = json!({ "effort": effort.key() });
    }
    if !ask.tools.is_empty() {
        let tools: Vec<Value> = ask.tools.iter().map(tool).collect();
        body["tools"] = match route {
            Route::Key => Value::Array(tools),
            Route::Plan => json!([{
                "type": "namespace",
                "name": NAMESPACE,
                "description": "Reads and changes the trader's journal.",
                "tools": tools,
            }]),
        };
    }
    body
}

fn tool(tool: &Tool) -> Value {
    json!({
        "type": "function",
        "name": tool.name,
        "description": tool.description,
        "parameters": strict(&tool.parameters),
        "strict": true,
    })
}

/// A schema the way strict mode wants it: every property required, the optional ones able to be null.
fn strict(schema: &Value) -> Value {
    let mut schema = schema.clone();
    let required: Vec<String> = schema["required"]
        .as_array()
        .map_or_default(|names| names.iter().filter_map(|name| name.as_str().map(str::to_owned)).collect());
    let mut names = Vec::new();
    if let Some(properties) = schema["properties"].as_object_mut() {
        for (name, property) in properties.iter_mut() {
            names.push(Value::from(name.as_str()));
            if !required.contains(name) {
                or_null(property);
            }
        }
    }
    schema["required"] = Value::Array(names);
    schema["additionalProperties"] = Value::Bool(false);
    schema
}

fn or_null(property: &mut Value) {
    if let Some(kind) = property["type"].as_str().map(str::to_owned) {
        property["type"] = json!([kind, "null"]);
    }
    if let Some(options) = property.get_mut("enum").and_then(Value::as_array_mut) {
        options.push(Value::Null);
    }
}

/// The conversation as input items.
fn input(messages: &[Message]) -> Vec<Value> {
    let first_sent = first_image_sent(messages);
    let mut items = Vec::new();
    // The results of tools another service asked for mean nothing here: its text alone is told.
    let mut foreign = false;
    for message in messages {
        match message {
            Message::User { text, images } => {
                let mut content = Vec::new();
                for image in images {
                    content.push(json!({ "type": "input_text", "text": image_label(image, first_sent) }));
                    if image.number >= first_sent {
                        let url = format!("data:{};base64,{}", image.mime, image.base64());
                        content.push(json!({ "type": "input_image", "image_url": url, "detail": "high" }));
                    }
                }
                if !text.is_empty() {
                    content.push(json!({ "type": "input_text", "text": text }));
                }
                items.push(json!({ "role": "user", "content": content }));
            }
            Message::Model(answer) => {
                foreign = answer.replay.family != Family::OpenAi;
                if !foreign {
                    items.extend(answer.replay.items.iter().cloned());
                } else if !answer.text.is_empty() {
                    items.push(json!({ "role": "assistant", "content": answer.text }));
                }
            }
            Message::Results(results) if !foreign => {
                items.extend(results.iter().map(|result| {
                    json!({
                        "type": "function_call_output",
                        "call_id": result.id,
                        "output": result.content.to_string(),
                    })
                }));
            }
            Message::Results(_) => {}
        }
    }
    items
}

/// An answer put together from the events of its stream.
#[derive(Debug, Default)]
struct Collected {
    /// The items of the answer, each with its place.
    items: Vec<(u64, Value)>,
    end: Option<End>,
}

#[derive(Debug)]
enum End {
    Completed,
    CutShort { filtered: bool },
    Failed(Value),
}

impl Collected {
    fn is_empty(&self) -> bool {
        self.items.is_empty() && self.end.is_none()
    }

    fn ended(&self) -> bool {
        self.end.is_some()
    }

    fn take(&mut self, event: &Value, watch: &mut Watch<'_>) {
        match event["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" => watch.text(event["delta"].as_str().unwrap_or_default()),
            "response.output_item.done" => {
                self.items.push((event["output_index"].as_u64().unwrap_or(u64::MAX), event["item"].clone()));
            }
            "response.completed" => {
                // The last event repeats the whole answer, except on the route of a plan.
                if let Some(output) = event["response"]["output"].as_array().filter(|output| !output.is_empty()) {
                    self.items = (0..).zip(output.iter().cloned()).collect();
                }
                self.end = Some(End::Completed);
            }
            "response.incomplete" => {
                let filtered = event["response"]["incomplete_details"]["reason"] == "content_filter";
                self.end = Some(End::CutShort { filtered });
            }
            "response.failed" => self.end = Some(End::Failed(event["response"]["error"].clone())),
            "error" => {
                let error = if event["error"].is_object() { &event["error"] } else { event };
                self.end = Some(End::Failed(error.clone()));
            }
            _ => {}
        }
    }

    fn finish(mut self, route: Route, model: &str) -> super::Result<Answer> {
        match self.end {
            Some(End::Completed) => {}
            Some(End::CutShort { filtered: true }) => return Err(AiError::Blocked),
            Some(End::CutShort { filtered: false }) => return Err(AiError::CutShort),
            Some(End::Failed(error)) => return Err(failure(None, &error, route, model)),
            None => return Err(AiError::Interrupted),
        }
        // Stable: items without a place keep the order they came in.
        self.items.sort_by_key(|(place, _)| *place);
        let items: Vec<Value> = self.items.into_iter().map(|(_, item)| item).collect();
        let text = items.iter().filter_map(said).collect::<Vec<_>>().join("\n\n");
        let calls: Vec<ToolCall> =
            items.iter().filter(|item| item["type"] == "function_call").filter_map(call).collect();
        if text.is_empty() && calls.is_empty() {
            return Err(AiError::CutShort);
        }
        Ok(Answer { text, calls, replay: Replay { family: Family::OpenAi, items } })
    }
}

/// The text of a message item, a refusal's included.
fn said(item: &Value) -> Option<String> {
    let parts = item["content"].as_array().filter(|_| item["type"] == "message")?;
    let text: String = parts
        .iter()
        .filter_map(|part| part["text"].as_str().or_else(|| part["refusal"].as_str()))
        .collect::<String>()
        .trim()
        .to_owned();
    (!text.is_empty()).then_some(text)
}

fn call(item: &Value) -> Option<ToolCall> {
    let name = item["name"].as_str()?;
    // In a namespace the name may come with it in front.
    let bare = name.strip_prefix(NAMESPACE).map_or(name, |rest| rest.trim_start_matches(['.', '_', ':', '/']));
    let arguments = item["arguments"].as_str().unwrap_or_default();
    Some(ToolCall {
        id: item["call_id"].as_str().map(str::to_owned),
        name: bare.to_owned(),
        // What does not parse is passed on as it is: the tool says that its arguments are not valid.
        arguments: serde_json::from_str(arguments).unwrap_or_else(|_| Value::from(arguments)),
    })
}

fn refused(response: &Response, route: Route, model: &str) -> (AiError, Option<Duration>) {
    let body = response.value();
    // Refused before the stream opened, the route of a plan answers `{"detail": …}`.
    let error = if body["error"].is_object() { body["error"].clone() } else { json!({ "message": body["detail"] }) };
    let wait = response.header("retry-after").and_then(|v| v.trim().parse().ok()).map(Duration::from_secs);
    (failure(Some(response.status), &error, route, model), wait)
}

/// What an error object (and the status it came with, unless it came inside a stream) means.
fn failure(status: Option<u16>, error: &Value, route: Route, model: &str) -> AiError {
    let code = error["code"].as_str().or_else(|| error["type"].as_str()).unwrap_or_default();
    let known = match code {
        "insufficient_quota" | "credit_balance_exhausted" | "billing_hard_limit_reached" | "billing_not_active" => {
            Some(AiError::NoCredit)
        }
        code if code.contains("spend_limit") => Some(AiError::NoCredit),
        "model_not_found" => Some(AiError::UnknownModel(model.to_owned())),
        "rate_limit_exceeded" | "slow_down" => Some(AiError::Busy),
        "server_is_overloaded" | "server_error" => Some(AiError::Overloaded),
        "content_policy_violation" => Some(AiError::Blocked),
        "subscription_sharing_usage_limit_exceeded" => Some(AiError::PlanLimit),
        "subscription_sharing_user_not_eligible" | "subscription_sharing_route_not_supported" => {
            Some(AiError::PlanNotEligible)
        }
        "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" => {
            Some(AiError::PlanUnavailable)
        }
        "subscription_sharing_invalid_user" => Some(AiError::SignInAgain),
        "chatpass_v2_scope_not_authorized" | "chatpass_v2_invalid_authorization_context" => {
            Some(AiError::PlanNotShared)
        }
        _ if error["param"].as_str().is_some_and(|param| param.starts_with("reasoning")) => {
            Some(AiError::EffortRefused(model.to_owned()))
        }
        _ => None,
    };
    if let Some(known) = known {
        return known;
    }
    match (status, route) {
        (Some(401), Route::Key) => AiError::BadKey,
        (Some(401), Route::Plan) => AiError::SignInAgain,
        (Some(403), Route::Plan) => AiError::PlanNotEligible,
        (Some(503), Route::Plan) => AiError::PlanUnavailable,
        (Some(404), _) => AiError::UnknownModel(model.to_owned()),
        (Some(429), _) => AiError::Busy,
        (Some(status), _) if status >= 500 => AiError::Overloaded,
        (status, _) => AiError::Service {
            status: status.unwrap_or_default(),
            message: error["message"].as_str().unwrap_or(code).chars().take(300).collect(),
        },
    }
}

/// The models a key can use: those of the last generations that hold a conversation, the newest first.
pub(super) fn models(http: &Http, base: &str, key: &str) -> Tried<Vec<Model>> {
    let answer = list(http, base, key, Route::Key)?;
    let mut found: Vec<(i64, String)> = answer["data"].as_array().map_or_default(|models| {
        models
            .iter()
            .filter_map(|model| Some((model["created"].as_i64().unwrap_or_default(), model["id"].as_str()?.to_owned())))
            .filter(|(_, id)| holds_a_conversation(id))
            .collect()
    });
    found.sort_by(|a, b| b.cmp(a));
    let model = |id: String| Model { efforts: Service::OpenAi.efforts(&id).to_vec(), name: id.clone(), id };
    Ok(found.into_iter().map(|(_, id)| model(id)).collect())
}

/// The models a ChatGPT plan offers.
pub(super) fn plan_models(http: &Http, base: &str, token: &str) -> Tried<Vec<Model>> {
    let answer = list(http, base, token, Route::Plan)?;
    Ok(answer["models"].as_array().map_or_default(|models| {
        models
            .iter()
            .filter(|model| model["visibility"].as_str().is_none_or(|shown| shown == "list"))
            .filter_map(|model| {
                let id = model["slug"].as_str()?.to_owned();
                Some(Model {
                    name: model["display_name"].as_str().unwrap_or(&id).to_owned(),
                    efforts: plan_efforts(model).unwrap_or_else(|| Service::ChatGpt.efforts(&id).to_vec()),
                    id,
                })
            })
            .collect()
    }))
}

/// The levels the list of a plan names for a model, when it does.
fn plan_efforts(model: &Value) -> Option<Vec<Effort>> {
    let named = model["supported_reasoning_levels"].as_array()?;
    let mut efforts: Vec<Effort> =
        named.iter().filter_map(|level| level["effort"].as_str().and_then(Effort::parse)).collect();
    efforts.sort_unstable();
    Some(efforts)
}

fn list(http: &Http, base: &str, token: &str, route: Route) -> Tried<Value> {
    let response =
        http.send(&Request::get(format!("{base}/models")).bearer(token)).map_err(|error| (error.into(), None))?;
    if response.is_success() { Ok(response.value()) } else { Err(refused(&response, route, "")) }
}

fn holds_a_conversation(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("gpt-") else { return false };
    let generation: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let recent = generation.parse::<f32>().is_ok_and(|generation| generation >= OLDEST_GENERATION);
    recent && !OTHER_MODELS.iter().any(|part| id.contains(part)) && !is_dated(id)
}

/// `gpt-6.2-sol-2026-09-01`: a frozen copy of a model that is listed under its own name too.
fn is_dated(id: &str) -> bool {
    let end: Vec<&str> = id.rsplitn(4, '-').collect();
    matches!(end.as_slice(), [day, month, year, _]
        if day.len() == 2 && month.len() == 2 && year.len() == 4
            && [day, month, year].iter().all(|part| part.bytes().all(|b| b.is_ascii_digit())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_mode_gets_every_property_required_and_the_optional_ones_nullable() {
        let schema = json!({
            "type": "object",
            "properties": {
                "id": { "type": "string" },
                "side": { "type": "string", "enum": ["buy", "sell"] },
                "tags": { "type": "array", "items": { "type": "string" } },
            },
            "required": ["id"],
        });
        let strict = strict(&schema);
        assert_eq!(strict["required"], json!(["id", "side", "tags"]));
        assert_eq!(strict["properties"]["id"]["type"], json!("string"));
        assert_eq!(strict["properties"]["side"], json!({ "type": ["string", "null"], "enum": ["buy", "sell", null] }));
        assert_eq!(strict["properties"]["tags"]["type"], json!(["array", "null"]));
        assert_eq!(strict["additionalProperties"], json!(false));
    }

    #[test]
    fn a_name_is_read_with_or_without_its_namespace() {
        for name in ["add_trade", "journal.add_trade", "journal__add_trade"] {
            let item = json!({ "type": "function_call", "call_id": "c", "name": name, "arguments": "{}" });
            assert_eq!(call(&item).expect("a call").name, "add_trade");
        }
    }

    #[test]
    fn the_models_offered_hold_a_conversation() {
        for good in ["gpt-6.2-sol", "gpt-6-luna", "gpt-5.5"] {
            assert!(holds_a_conversation(good), "{good}");
        }
        for other in ["gpt-4o", "gpt-6.2-sol-2026-09-01", "gpt-image-2", "gpt-6-realtime", "whisper-1", "o3"] {
            assert!(!holds_a_conversation(other), "{other}");
        }
    }
}
