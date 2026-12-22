//! The assistant's clients against a local server that plays OpenAI and Gemini.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use tradelens_cloud::ai::chatgpt::{ChatGpt, Endpoints, Secrets, SignOut};
use tradelens_cloud::ai::{Access, AiError, Ask, Client, Effort, Image, Message, Service};
use tradelens_cloud::{CloudError, RetryPolicy};
use tradelens_core::assistant::{self, Tool};

use crate::auth::{params_of, quick, visit};
use crate::mock::{Mock, Reply, Seen};

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 1, 2, 3];
/// The same bytes in base64.
const PNG_BASE64: &str = "iVBORwECAw==";

/// Secrets in memory, as the credential store keeps them.
#[derive(Default)]
struct Kept(Mutex<HashMap<String, String>>);

impl Kept {
    fn get(&self, name: &str) -> Option<String> {
        self.0.lock().expect("lock").get(name).cloned()
    }

    fn put(&self, name: &str, secret: &str) {
        self.0.lock().expect("lock").insert(name.to_owned(), secret.to_owned());
    }
}

impl Secrets for Kept {
    fn load(&self, name: &str) -> Result<Option<String>, CloudError> {
        Ok(self.get(name))
    }

    fn save(&self, name: &str, secret: &str) -> Result<(), CloudError> {
        self.put(name, secret);
        Ok(())
    }

    fn clear(&self, name: &str) -> Result<(), CloudError> {
        self.0.lock().expect("lock").remove(name);
        Ok(())
    }
}

/// `kept` as the session takes it.
fn secrets(kept: &Arc<Kept>) -> Arc<dyn Secrets> {
    Arc::<Kept>::clone(kept)
}

/// A stream of server-sent events, closed the way the service closes it.
fn stream(events: &[Value]) -> Reply {
    let body: Vec<String> = events
        .iter()
        .map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap_or("message")))
        .collect();
    Reply::status(200).header("Content-Type", "text/event-stream").body(body.concat().into_bytes())
}

/// The events of an answer made of `items`, whose text comes in two pieces.
fn answer_of(text: &str, items: &[Value]) -> Vec<Value> {
    let half = text.chars().count() / 2;
    let (start, end): (String, String) = (text.chars().take(half).collect(), text.chars().skip(half).collect());
    let mut events = vec![json!({ "type": "response.created" })];
    for piece in [start, end] {
        events.push(json!({ "type": "response.output_text.delta", "delta": piece }));
    }
    for (place, item) in items.iter().enumerate() {
        events.push(json!({ "type": "response.output_item.done", "output_index": place, "item": item }));
    }
    events.push(json!({ "type": "response.completed", "response": { "output": [] } }));
    events
}

fn said(text: &str) -> Value {
    json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }] })
}

fn called(name: &str, arguments: &Value) -> Value {
    json!({ "type": "function_call", "id": "fc_1", "call_id": "call_1", "name": name, "arguments": arguments.to_string() })
}

fn user(text: &str) -> Message {
    Message::User { text: text.into(), images: Vec::new() }
}

fn client(access: Access, mock: &Mock) -> Client {
    Client::new(access).with_base_url(&mock.base).with_retry(RetryPolicy::NONE)
}

/// Asks, and gives the pieces of text that came with the answer.
fn ask(
    client: &Client,
    messages: &[Message],
    tools: &[Tool],
) -> (Result<tradelens_cloud::ai::Answer, AiError>, Vec<String>) {
    let mut pieces = Vec::new();
    let ask = Ask { model: "the-model", effort: None, instructions: "Be brief.", messages, tools };
    let answer = client.ask(&ask, &AtomicBool::new(false), &mut |piece| pieces.push(piece.to_owned()));
    (answer, pieces)
}

#[test]
fn openai_reads_an_image_and_asks_for_a_tool_then_gets_its_result() {
    let reasoning = json!({ "type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "sealed" });
    let turns = Mutex::new(0);
    let first = vec![reasoning, called("get_trade", &json!({ "id": "7:12", "fields": null }))];
    let mock = {
        let first = first.clone();
        Mock::start(move |_, _| {
            let mut turn = turns.lock().expect("lock");
            *turn += 1;
            if *turn == 1 {
                stream(&answer_of("", &first))
            } else {
                stream(&answer_of("Xong rồi", &[said("Xong rồi")]))
            }
        })
    };
    let client = client(Access::OpenAiKey("sk-test".into()), &mock);
    let image = Image::new(1, PNG).expect("a PNG");
    let mut messages = vec![Message::User { text: "Đọc ảnh này".into(), images: vec![image] }];

    let (answer, pieces) = ask(&client, &messages, assistant::tools().as_slice());
    let answer = answer.expect("asks for a tool");
    assert_eq!((answer.text.as_str(), pieces.len()), ("", 0));
    let [call] = answer.calls.as_slice() else { panic!("one call: {:?}", answer.calls) };
    assert_eq!((call.name.as_str(), &call.arguments), ("get_trade", &json!({ "id": "7:12", "fields": null })));
    let result = call.result(json!({ "symbol": "USDJPY" }));
    messages.extend([Message::Model(answer), Message::Results(vec![result])]);
    let (answer, pieces) = ask(&client, &messages, assistant::tools().as_slice());
    assert_eq!(answer.expect("answers").text, "Xong rồi");
    assert_eq!(pieces.concat(), "Xong rồi");

    let sent = mock.requests_to("/responses");
    assert_eq!(sent[0].header("Authorization"), Some("Bearer sk-test"));
    let body = sent[0].json();
    assert_eq!((&body["store"], &body["stream"]), (&json!(false), &json!(true)));
    assert_eq!((&body["model"], &body["instructions"]), (&json!("the-model"), &json!("Be brief.")));
    let content = &body["input"][0]["content"];
    assert_eq!(content[0], json!({ "type": "input_text", "text": "[image 1]" }));
    assert_eq!(content[1]["image_url"], json!(format!("data:image/png;base64,{PNG_BASE64}")));
    assert_eq!(content[2]["text"], json!("Đọc ảnh này"));
    let tool = &body["tools"][0];
    assert_eq!((&tool["type"], &tool["strict"]), (&json!("function"), &json!(true)));
    let properties = tool["parameters"]["properties"].as_object().expect("properties").len();
    assert_eq!(tool["parameters"]["required"].as_array().map(Vec::len), Some(properties), "strict mode");
    // The answer goes back as it came, its sealed reasoning included, and the tool's word after it.
    let input = sent[1].json()["input"].clone();
    assert_eq!(input.as_array().map(Vec::len), Some(4), "{input}");
    assert_eq!([&input[1], &input[2]], [&first[0], &first[1]]);
    assert_eq!(
        input[3],
        json!({ "type": "function_call_output", "call_id": "call_1", "output": "{\"symbol\":\"USDJPY\"}" })
    );
}

#[test]
fn gemini_reads_an_image_and_asks_for_a_tool_then_gets_its_result() {
    let call = json!({ "functionCall": { "id": "g1", "name": "get_trade", "args": { "id": "7:12" } }, "thoughtSignature": "sealed" });
    let turns = Mutex::new(0);
    let mock = {
        let call = call.clone();
        Mock::start(move |_, _| {
            let mut turn = turns.lock().expect("lock");
            *turn += 1;
            let parts = if *turn == 1 {
                json!([call])
            } else {
                json!([{ "text": "nghĩ thầm", "thought": true }, { "text": "Xong rồi\n" }])
            };
            Reply::ok(
                &json!({ "candidates": [{ "content": { "role": "model", "parts": parts }, "finishReason": "STOP" }] }),
            )
        })
    };
    let client = client(Access::GeminiKey("AIza-test".into()), &mock);
    let image = Image::new(1, PNG).expect("a PNG");
    let mut messages = vec![Message::User { text: "Đọc ảnh này".into(), images: vec![image] }];

    let (answer, _) = ask(&client, &messages, assistant::tools().as_slice());
    let answer = answer.expect("asks for a tool");
    assert_eq!((answer.calls[0].name.as_str(), &answer.calls[0].arguments), ("get_trade", &json!({ "id": "7:12" })));
    let result = answer.calls[0].result(json!({ "symbol": "USDJPY" }));
    messages.extend([Message::Model(answer), Message::Results(vec![result])]);
    let (answer, pieces) = ask(&client, &messages, assistant::tools().as_slice());
    assert_eq!(answer.expect("answers").text, "Xong rồi");
    assert_eq!(pieces, ["Xong rồi"], "what it thought is not what it says");

    let sent = mock.requests_to("/models/the-model:generateContent");
    assert_eq!(sent[0].header("x-goog-api-key"), Some("AIza-test"));
    assert!(!sent[0].url.contains("AIza"), "the key is never in an address");
    let body = sent[0].json();
    assert_eq!(body["systemInstruction"]["parts"][0]["text"], json!("Be brief."));
    let parts = &body["contents"][0]["parts"];
    assert_eq!(parts[1], json!({ "inlineData": { "mimeType": "image/png", "data": PNG_BASE64 } }));
    let declared = body["tools"][0]["functionDeclarations"].as_array().expect("tools");
    assert_eq!(declared.len(), assistant::tools().len());
    assert_eq!(declared[0]["parametersJsonSchema"], assistant::tools()[0].parameters);
    let contents = sent[1].json()["contents"].clone();
    assert_eq!(contents[1], json!({ "role": "model", "parts": [call] }), "sent back signed");
    assert_eq!(
        contents[2]["parts"][0]["functionResponse"],
        json!({ "id": "g1", "name": "get_trade", "response": { "symbol": "USDJPY" } })
    );
}

#[test]
fn another_service_is_told_only_what_was_said() {
    let openai = Mock::start(|_, _| {
        stream(&answer_of("Để xem", &[said("Để xem"), called("get_trade", &json!({ "id": "7:12" }))]))
    });
    let (answer, _) = ask(&client(Access::OpenAiKey("k".into()), &openai), &[user("Lệnh nào lỗ?")], &[]);
    let answer = answer.expect("answers");
    let result = answer.calls[0].result(json!({ "symbol": "USDJPY" }));
    let messages = [user("Lệnh nào lỗ?"), Message::Model(answer), Message::Results(vec![result]), user("Còn gì nữa?")];

    let gemini =
        Mock::start(|_, _| Reply::ok(&json!({ "candidates": [{ "content": { "parts": [{ "text": "Hết" }] } }] })));
    ask(&client(Access::GeminiKey("k".into()), &gemini), &messages, &[]).0.expect("answers");
    let body = gemini.requests()[0].json();
    let roles: Vec<&str> =
        body["contents"].as_array().expect("turns").iter().filter_map(|turn| turn["role"].as_str()).collect();
    assert_eq!(roles, ["user", "model", "user"]);
    assert_eq!(body["contents"][1]["parts"], json!([{ "text": "Để xem" }]));
}

/// What `reply` comes to for the trader.
fn failure(access: Access, reply: &Reply) -> AiError {
    let reply = reply.clone();
    let mock = Mock::start(move |_, _| reply.clone());
    ask(&client(access, &mock), &[user("?")], &[]).0.expect_err("refused")
}

#[test]
fn each_refusal_says_what_can_be_done() {
    let openai = |status: u16, code: &str| {
        failure(
            Access::OpenAiKey("k".into()),
            &Reply::json(status, &json!({ "error": { "code": code, "message": "In English." } })),
        )
    };
    assert_eq!(openai(401, "invalid_api_key"), AiError::BadKey);
    assert_eq!(openai(429, "insufficient_quota"), AiError::NoCredit);
    assert_eq!(openai(429, "credit_balance_exhausted"), AiError::NoCredit);
    assert_eq!(openai(429, "rate_limit_exceeded"), AiError::Busy);
    assert_eq!(openai(404, "model_not_found"), AiError::UnknownModel("the-model".into()));
    assert_eq!(openai(503, "server_is_overloaded"), AiError::Overloaded);
    assert_eq!(openai(400, "bad"), AiError::Service { status: 400, message: "In English.".into() });

    let gemini = |status: u16, body: Value| failure(Access::GeminiKey("k".into()), &Reply::json(status, &body));
    let invalid = json!({ "error": { "message": "API key not valid.", "details": [{ "reason": "API_KEY_INVALID" }] } });
    assert_eq!(gemini(400, invalid), AiError::BadKey);
    assert_eq!(gemini(429, json!({ "error": { "status": "RESOURCE_EXHAUSTED" } })), AiError::Busy);
    assert_eq!(gemini(404, json!({})), AiError::UnknownModel("the-model".into()));
    assert_eq!(gemini(200, json!({ "promptFeedback": { "blockReason": "SAFETY" } })), AiError::Blocked);
    assert_eq!(gemini(200, json!({ "candidates": [{ "finishReason": "MAX_TOKENS" }] })), AiError::CutShort);
}

#[test]
fn the_level_of_thinking_is_asked_for_only_when_one_is_chosen() {
    let mock = Mock::start(|req, _| {
        if req.path() == "/responses" {
            stream(&answer_of("Ừ", &[said("Ừ")]))
        } else {
            Reply::ok(&json!({ "candidates": [{ "content": { "parts": [{ "text": "Ừ" }] } }] }))
        }
    });
    let sent = |access: Access, effort: Option<Effort>| {
        let question = [user("?")];
        let asked = Ask { model: "m", effort, instructions: "", messages: &question, tools: &[] };
        client(access, &mock).ask(&asked, &AtomicBool::new(false), &mut |_| {}).expect("answers");
        mock.requests().last().expect("asked").json()
    };
    let (openai, gemini) = (|| Access::OpenAiKey("k".into()), || Access::GeminiKey("k".into()));
    assert_eq!(sent(openai(), Some(Effort::XHigh))["reasoning"], json!({ "effort": "xhigh" }));
    assert_eq!(sent(openai(), None).get("reasoning"), None);
    let thinking = json!({ "thinkingConfig": { "thinkingLevel": "low" } });
    assert_eq!(sent(gemini(), Some(Effort::Low))["generationConfig"], thinking);
    assert_eq!(sent(gemini(), None).get("generationConfig"), None);
}

#[test]
fn a_level_the_model_does_not_take_is_said_as_such() {
    let refused = |access: Access, error: Value| {
        let mock = Mock::start(move |_, _| Reply::json(400, &json!({ "error": error })));
        let question = [user("?")];
        let asked = Ask { model: "m", effort: Some(Effort::Max), instructions: "", messages: &question, tools: &[] };
        client(access, &mock).ask(&asked, &AtomicBool::new(false), &mut |_| {}).expect_err("refused")
    };
    let expected = AiError::EffortRefused("m".into());
    let openai = json!({ "code": "unsupported_value", "param": "reasoning.effort", "message": "Unsupported value." });
    assert_eq!(refused(Access::OpenAiKey("k".into()), openai), expected);
    let gemini = json!({ "status": "INVALID_ARGUMENT", "message": "Thinking level is not supported for this model." });
    assert_eq!(refused(Access::GeminiKey("k".into()), gemini), expected);
}

#[test]
fn an_answer_that_breaks_off_is_not_taken_for_whole() {
    let failing = |events: &[Value]| failure(Access::OpenAiKey("k".into()), &stream(events));
    let mut broken = answer_of("Một nửa", &[said("Một nửa")]);
    broken.pop();
    assert_eq!(failing(&broken), AiError::Interrupted, "no closing event");
    let incomplete = |reason: &str| json!({ "type": "response.incomplete", "response": { "incomplete_details": { "reason": reason } } });
    assert_eq!(failing(&[incomplete("max_output_tokens")]), AiError::CutShort);
    assert_eq!(failing(&[incomplete("content_filter")]), AiError::Blocked);
    let failed = json!({ "type": "response.failed", "response": { "error": { "code": "insufficient_quota" } } });
    assert_eq!(failing(&[failed]), AiError::NoCredit);
    assert_eq!(failing(&[json!({ "type": "error", "code": "rate_limit_exceeded" })]), AiError::Busy);
}

#[test]
fn a_busy_service_is_asked_again_and_a_stop_is_heard() {
    let turns = Mutex::new(0);
    let mock = Mock::start(move |_, _| {
        let mut turn = turns.lock().expect("lock");
        *turn += 1;
        if *turn == 1 {
            Reply::json(429, &json!({ "error": { "code": "rate_limit_exceeded" } })).header("Retry-After", "0")
        } else {
            stream(&answer_of("Đây", &[said("Đây")]))
        }
    });
    let client = Client::new(Access::OpenAiKey("k".into())).with_base_url(&mock.base);
    assert_eq!(ask(&client, &[user("?")], &[]).0.expect("answers the second time").text, "Đây");
    assert_eq!(mock.requests().len(), 2);

    let stop = AtomicBool::new(false);
    let question = [user("?")];
    let asked = Ask { model: "m", effort: None, instructions: "", messages: &question, tools: &[] };
    let stopped = client.ask(&asked, &stop, &mut |_| stop.store(true, Ordering::Relaxed));
    assert_eq!(stopped, Err(AiError::Stopped));
}

#[test]
fn the_models_offered_can_hold_the_conversation() {
    let mock = Mock::start(|req, _| match (req.path(), req.header("x-goog-api-key")) {
        ("/models", Some(_)) => {
            let model = |name: &str, does: &str| json!({ "name": format!("models/{name}"), "displayName": name.to_uppercase(), "supportedGenerationMethods": [does] });
            Reply::ok(&json!({ "models": [
                model("gemini-3.5-flash-lite", "generateContent"),
                model("gemini-3.8-flash", "generateContent"),
                model("gemini-3.8-flash-image", "generateContent"),
                model("gemini-embedding-2", "embedContent"),
            ] }))
        }
        ("/models", None) => Reply::ok(&json!({ "data": [
            { "id": "gpt-6.1-terra", "created": 5 },
            { "id": "gpt-image-2", "created": 9 },
            { "id": "gpt-6.3-astra", "created": 8 },
            { "id": "gpt-6.2-sol", "created": 7 },
            { "id": "whisper-1", "created": 1 },
        ] })),
        _ => Reply::status(404),
    });
    let ids = |access: Access| -> Vec<String> {
        client(access, &mock).models().expect("lists").into_iter().map(|model| model.id).collect()
    };
    assert_eq!(ids(Access::OpenAiKey("k".into())), ["gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.1-terra"]);
    assert_eq!(ids(Access::GeminiKey("k".into())), ["gemini-3.8-flash", "gemini-3.5-flash-lite"]);
}

// --- the ChatGPT plan -----------------------------------------------------------------

fn endpoints(base: &str) -> Endpoints {
    Endpoints {
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        discovery: format!("{base}/discovery"),
    }
}

/// The server of a plan: hands out `at-1`, `at-2`… and `rt-1`, `rt-2`…, takes only the last ones, and
/// signs in with the permissions of `scope`. The nonce of the sign-in is told through `nonce`.
fn plan_mock(scope: &'static str, nonce: Arc<Mutex<String>>) -> Mock {
    let issued = Mutex::new(0);
    Mock::start(move |req: &Seen, base| {
        let mut issued = issued.lock().expect("lock");
        match req.path() {
            "/token" => {
                let refresh = req.form_value("refresh_token");
                if refresh.is_some_and(|token| token != format!("rt-{issued}")) {
                    return Reply::json(400, &json!({ "error": "refresh_token_reused" }));
                }
                *issued += 1;
                let claims = json!({
                    "iss": "https://auth.openai.com", "aud": "oaiapp_7", "email": "trader@example.com",
                    "nonce": *nonce.lock().expect("lock"),
                });
                Reply::ok(&json!({
                    "access_token": format!("at-{issued}"),
                    "refresh_token": format!("rt-{issued}"),
                    "id_token": format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims.to_string())),
                    "expires_in": 3600,
                    "scope": scope,
                }))
            }
            "/discovery" => Reply::ok(&json!({ "revocation_endpoint": format!("{base}/revoke") })),
            "/revoke" => Reply::status(200),
            _ if req.header("Authorization") != Some(&format!("Bearer at-{issued}")) => {
                Reply::json(401, &json!({ "detail": "Unauthorized" }))
            }
            "/responses" => stream(&answer_of("Chào", &[said("Chào")])),
            "/models" => Reply::ok(&json!({ "models": [
                { "slug": "gpt-6.1-sol", "display_name": "GPT-6.1 Sol", "visibility": "list",
                  "supported_reasoning_levels": [{ "effort": "high" }, { "effort": "low" }, { "effort": "new" }] },
                { "slug": "gpt-hidden", "display_name": "Hidden", "visibility": "hide" },
                { "slug": "gpt-6.2-sol", "display_name": "GPT-6.2 Sol", "visibility": "list" },
            ] })),
            _ => Reply::status(404),
        }
    })
}

/// Signs in as a trader who agrees to everything; gives what the consent page was asked with.
fn sign_in(session: &ChatGpt, nonce: &Mutex<String>) -> (Result<String, AiError>, HashMap<String, String>) {
    let mut asked = HashMap::new();
    let mut browser: Option<JoinHandle<String>> = None;
    let signed_in = session.sign_in(&quick(), |url| {
        asked = params_of(url);
        nonce.lock().expect("lock").clone_from(&asked["nonce"]);
        let (redirect, state) = (asked["redirect_uri"].clone(), asked["state"].clone());
        browser = Some(thread::spawn(move || {
            let base = redirect.strip_suffix("/auth/callback").expect("the fixed path");
            visit(base, &format!("/auth/callback?code=the-code&state={state}&client_id=oaiapp_7"))
        }));
    });
    let page = browser.expect("the browser opened").join().expect("the fake browser finished");
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    (signed_in, asked)
}

const ALL_SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

#[test]
fn signing_in_with_chatgpt_lets_the_plan_answer() {
    let nonce = Arc::new(Mutex::new(String::new()));
    let mock = plan_mock(ALL_SCOPES, Arc::clone(&nonce));
    let kept = Arc::new(Kept::default());
    let session = Arc::new(ChatGpt::new(secrets(&kept)).with_endpoints(endpoints(&mock.base)));
    assert_eq!(session.account(), Ok(None));

    let (signed_in, asked) = sign_in(&session, &nonce);
    assert_eq!(signed_in.as_deref(), Ok("trader@example.com"));
    assert_eq!(session.account(), Ok(Some("trader@example.com".into())));
    assert_eq!(asked["client_id"], "dynamic_agent_client");
    assert_eq!(asked["agent_name_hint"], "TradeLens");
    assert_eq!(asked["scope"], ALL_SCOPES);
    assert_eq!(asked["resource"], "https://api.openai.com/v1");
    assert!(asked["ext_agent_host_id"].starts_with("urn:uuid:"), "{asked:?}");
    let exchange = &mock.requests_to("/token")[0];
    assert_eq!(exchange.form_value("client_id").as_deref(), Some("oaiapp_7"), "the one just issued");
    assert_eq!(exchange.form_value("redirect_uri").as_ref(), Some(&asked["redirect_uri"]));

    let client = client(Access::ChatGpt(Arc::clone(&session)), &mock);
    assert_eq!(client.service(), Service::ChatGpt);
    let models = client.models().expect("lists");
    assert_eq!(models.iter().map(|model| model.id.as_str()).collect::<Vec<_>>(), ["gpt-6.2-sol", "gpt-6.1-sol"]);
    assert_eq!(models[0].efforts, Service::ChatGpt.efforts("gpt-6.2-sol"), "told by its name");
    assert_eq!(models[1].efforts, [Effort::Low, Effort::High], "told by the list");
    let (answer, _) = ask(&client, &[user("Chào")], assistant::tools().as_slice());
    assert_eq!(answer.expect("answers").text, "Chào");
    let body = mock.requests_to("/responses")[0].json();
    let group = &body["tools"][0];
    assert_eq!((&group["type"], &group["name"]), (&json!("namespace"), &json!("journal")));
    assert_eq!(group["tools"].as_array().map(Vec::len), Some(assistant::tools().len()));

    assert_eq!(session.sign_out(), Ok(SignOut::Confirmed));
    assert_eq!(mock.requests_to("/revoke")[0].form_value("token").as_deref(), Some("rt-1"));
    assert_eq!(session.account(), Ok(None));
    assert_eq!(kept.0.lock().expect("lock").keys().collect::<Vec<_>>(), ["chatgpt-host"], "nothing of the account");
    assert_eq!(client.models(), Err(AiError::SignInAgain));
}

#[test]
fn a_session_is_renewed_with_the_token_that_replaces_the_last_one() {
    let nonce = Arc::new(Mutex::new(String::new()));
    let mock = plan_mock(ALL_SCOPES, Arc::clone(&nonce));
    let kept = Arc::new(Kept::default());
    let session = ChatGpt::new(secrets(&kept)).with_endpoints(endpoints(&mock.base));
    sign_in(&session, &nonce).0.expect("signs in");

    // The next start of the app has the refresh token only.
    let session = Arc::new(ChatGpt::new(secrets(&kept)).with_endpoints(endpoints(&mock.base)));
    let client = client(Access::ChatGpt(Arc::clone(&session)), &mock);
    client.models().expect("renewed first");
    client.models().expect("the same token is still good");
    assert_eq!(kept.get("chatgpt-refresh").as_deref(), Some("rt-2"));
    let renewal = &mock.requests_to("/token")[1];
    assert_eq!(renewal.form_value("grant_type").as_deref(), Some("refresh_token"));
    assert_eq!(renewal.form_value("client_id").as_deref(), Some("oaiapp_7"));
    assert_eq!(renewal.form_value("resource").as_deref(), Some("https://api.openai.com/v1"));
    assert_eq!(mock.requests_to("/token").len(), 2);

    // Ended elsewhere: the trader signs in again, as the client they were given.
    kept.put("chatgpt-refresh", "rt-old");
    let session = ChatGpt::new(secrets(&kept)).with_endpoints(endpoints(&mock.base));
    let client = self::client(Access::ChatGpt(Arc::new(session)), &mock);
    assert_eq!(client.models(), Err(AiError::SignInAgain));
    assert_eq!(kept.get("chatgpt-refresh"), None);
    let session = ChatGpt::new(kept).with_endpoints(endpoints(&mock.base));
    let (_, asked) = sign_in(&session, &nonce);
    assert_eq!(asked["client_id"], "oaiapp_7");
    assert_eq!(asked["login_hint"], "trader@example.com");
    assert!(!asked.contains_key("agent_name_hint"));
}

#[test]
fn signing_in_without_the_plan_keeps_nothing() {
    let nonce = Arc::new(Mutex::new(String::new()));
    let mock = plan_mock("openid profile email offline_access", Arc::clone(&nonce));
    let kept = Arc::new(Kept::default());
    let session = ChatGpt::new(secrets(&kept)).with_endpoints(endpoints(&mock.base));
    assert_eq!(sign_in(&session, &nonce).0, Err(AiError::PlanNotShared));
    assert_eq!(kept.get("chatgpt-refresh"), None);
    assert_eq!(mock.requests_to("/revoke").len(), 1, "OpenAI is told to end it");
}

#[test]
fn the_limits_of_a_plan_are_told_apart() {
    for (code, expected) in [
        ("subscription_sharing_usage_limit_exceeded", AiError::PlanLimit),
        ("subscription_sharing_user_not_eligible", AiError::PlanNotEligible),
        ("subscription_sharing_usage_unavailable", AiError::PlanUnavailable),
        ("chatpass_v2_scope_not_authorized", AiError::PlanNotShared),
    ] {
        let failed = json!({ "type": "response.failed", "response": { "error": { "code": code } } });
        let nonce = Arc::new(Mutex::new(String::new()));
        let auth = plan_mock(ALL_SCOPES, Arc::clone(&nonce));
        let session = ChatGpt::new(Arc::new(Kept::default())).with_endpoints(endpoints(&auth.base));
        sign_in(&session, &nonce).0.expect("signs in");
        assert_eq!(failure(Access::ChatGpt(Arc::new(session)), &stream(&[failed])), expected, "{code}");
    }
}
