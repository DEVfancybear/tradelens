//! Google's Gemini API (`generateContent`), asked with a key.

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::{
    AiError, Answer, Ask, Effort, Family, Message, Model, Replay, Service, ToolCall, Tried, Watch, first_image_sent,
    image_label,
};
use crate::http::{Http, Request, Response, encode_path};

pub(super) const BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";

const KEY_HEADER: &str = "x-goog-api-key";
/// Parts of the names of models that do something else than hold a conversation.
const OTHER_MODELS: [&str; 8] =
    ["image", "tts", "audio", "live", "embedding", "robotics", "computer-use", "deep-research"];

pub(super) fn ask(http: &Http, base: &str, key: &str, ask: &Ask<'_>, watch: &mut Watch<'_>) -> Tried<Answer> {
    let url = format!("{base}/models/{}:generateContent", encode_path(ask.model));
    let request = Request::post(url).header(KEY_HEADER, key).json(&body(ask));
    let response = http.send(&request).map_err(|error| (error.into(), None))?;
    if watch.go_on().is_break() {
        return Err((AiError::Stopped, None));
    }
    if !response.is_success() {
        return Err(refused(&response, ask.model, ask.effort));
    }
    let answer = read(&response.value()).map_err(|failure| (failure, None))?;
    watch.text(&answer.text);
    Ok(answer)
}

fn body(ask: &Ask<'_>) -> Value {
    let mut body = json!({
        "systemInstruction": { "parts": [{ "text": ask.instructions }] },
        "contents": contents(ask.messages),
    });
    if let Some(effort) = ask.effort {
        body["generationConfig"] = json!({ "thinkingConfig": { "thinkingLevel": effort.key() } });
    }
    if !ask.tools.is_empty() {
        let declared: Vec<Value> = ask
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "parametersJsonSchema": tool.parameters,
                })
            })
            .collect();
        body["tools"] = json!([{ "functionDeclarations": declared }]);
    }
    body
}

/// The conversation as turns of the user and of the model.
fn contents(messages: &[Message]) -> Vec<Value> {
    let first_sent = first_image_sent(messages);
    let mut turns = Vec::new();
    // The results of tools another service asked for mean nothing here: its text alone is told.
    let mut foreign = false;
    for message in messages {
        match message {
            Message::User { text, images } => {
                let mut parts = Vec::new();
                for image in images {
                    parts.push(json!({ "text": image_label(image, first_sent) }));
                    if image.number >= first_sent {
                        parts.push(json!({ "inlineData": { "mimeType": image.mime, "data": image.base64() } }));
                    }
                }
                if !text.is_empty() {
                    parts.push(json!({ "text": text }));
                }
                turns.push(json!({ "role": "user", "parts": parts }));
            }
            Message::Model(answer) => {
                foreign = answer.replay.family != Family::Gemini;
                if !foreign {
                    turns.push(json!({ "role": "model", "parts": answer.replay.items }));
                } else if !answer.text.is_empty() {
                    turns.push(json!({ "role": "model", "parts": [{ "text": answer.text }] }));
                }
            }
            Message::Results(results) if !foreign => {
                let parts: Vec<Value> = results
                    .iter()
                    .map(|result| {
                        let mut response = Map::new();
                        if let Some(id) = &result.id {
                            response.insert("id".to_owned(), json!(id));
                        }
                        response.insert("name".to_owned(), json!(result.name));
                        response.insert("response".to_owned(), result.content.clone());
                        json!({ "functionResponse": response })
                    })
                    .collect();
                turns.push(json!({ "role": "user", "parts": parts }));
            }
            Message::Results(_) => {}
        }
    }
    turns
}

fn read(body: &Value) -> super::Result<Answer> {
    let candidate = &body["candidates"][0];
    let parts: Vec<Value> = candidate["content"]["parts"].as_array().cloned().unwrap_or_default();
    let text = parts
        .iter()
        // A summary of its thoughts is not what it says.
        .filter(|part| part["thought"] != true)
        .filter_map(|part| part["text"].as_str())
        .collect::<String>()
        .trim()
        .to_owned();
    let calls: Vec<ToolCall> = parts
        .iter()
        .filter_map(|part| {
            let call = part.get("functionCall")?;
            Some(ToolCall {
                id: call["id"].as_str().map(str::to_owned),
                name: call["name"].as_str()?.to_owned(),
                arguments: call["args"].clone(),
            })
        })
        .collect();
    if text.is_empty() && calls.is_empty() {
        let blocked = body["promptFeedback"]["blockReason"].is_string()
            || matches!(
                candidate["finishReason"].as_str(),
                Some("SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII")
            );
        return Err(if blocked { AiError::Blocked } else { AiError::CutShort });
    }
    if candidate["finishReason"] == "MAX_TOKENS" && calls.is_empty() {
        return Err(AiError::CutShort);
    }
    Ok(Answer { text, calls, replay: Replay { family: Family::Gemini, items: parts } })
}

fn refused(response: &Response, model: &str, effort: Option<Effort>) -> (AiError, Option<Duration>) {
    let body = response.value();
    let error = &body["error"];
    let details = error["details"].as_array().map_or(&[][..], Vec::as_slice);
    let reason = |wanted: &str| details.iter().any(|detail| detail["reason"] == wanted);
    let message = error["message"].as_str().unwrap_or_default();
    let failure = match response.status {
        // A wrong key is a bad request here.
        400 if reason("API_KEY_INVALID") || message.contains("API key not valid") => AiError::BadKey,
        // The service has no code of its own for a level the model does not take.
        400 if effort.is_some() && message.to_ascii_lowercase().contains("thinking") => {
            AiError::EffortRefused(model.to_owned())
        }
        401 | 403 => AiError::BadKey,
        402 => AiError::NoCredit,
        404 => AiError::UnknownModel(model.to_owned()),
        // The quota of a day does not come back in a few seconds.
        429 if message.to_ascii_lowercase().contains("per day") => AiError::NoCredit,
        429 => AiError::Busy,
        status if status >= 500 => AiError::Overloaded,
        status => AiError::Service { status, message: message.chars().take(300).collect() },
    };
    // `"retryDelay": "17s"`
    let wait = details.iter().find_map(|detail| detail["retryDelay"].as_str());
    let wait = wait.and_then(|text| text.trim_end_matches('s').parse::<f64>().ok());
    (failure, wait.and_then(|secs| Duration::try_from_secs_f64(secs).ok()))
}

/// The models a key can use to hold a conversation, as the service orders them.
pub(super) fn models(http: &Http, base: &str, key: &str) -> Tried<Vec<Model>> {
    let request = Request::get(format!("{base}/models?pageSize=1000")).header(KEY_HEADER, key);
    let response = http.send(&request).map_err(|error| (error.into(), None))?;
    if !response.is_success() {
        return Err(refused(&response, "", None));
    }
    let answer = response.value();
    let talks = |model: &Value| {
        model["supportedGenerationMethods"]
            .as_array()
            .is_some_and(|methods| methods.iter().any(|method| method == "generateContent"))
    };
    Ok(answer["models"].as_array().map_or_default(|models| {
        models
            .iter()
            .filter(|model| talks(model))
            .filter_map(|model| {
                let id = model["name"].as_str()?.trim_start_matches("models/").to_owned();
                let wanted = id.starts_with("gemini-") && !OTHER_MODELS.iter().any(|part| id.contains(part));
                wanted.then(|| Model {
                    name: model["displayName"].as_str().unwrap_or(&id).to_owned(),
                    efforts: Service::Gemini.efforts(&id).to_vec(),
                    id,
                })
            })
            .collect()
    }))
}
