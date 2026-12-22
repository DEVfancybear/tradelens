//! The AI assistant's side of the network: one question to a language model, answered with text or
//! with the tools it wants run ([`Client::ask`]), and the models an access can use
//! ([`Client::models`]).
//!
//! Three ways in ([`Access`]), chosen by the trader and never switched for them, since each is billed
//! its own way: an OpenAI API key, the trader's ChatGPT plan ([`chatgpt`]), a Gemini API key. What the
//! tools are and do is the core's ([`tradelens_core::assistant`]); running them is the caller's.
//!
//! What is sent is what the caller puts in [`Ask`]: this module adds nothing of the journal, and
//! logs neither keys nor what is said.

pub mod chatgpt;
mod effort;
mod gemini;
mod openai;

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use effort::Effort;
use serde_json::Value;
use tradelens_core::assistant::Tool;

use crate::CloudError;
use crate::http::{Http, RetryPolicy};

/// A model may think for minutes before the first byte of an answer that is not streamed, longer the
/// higher its [`Effort`]; the trader can stop waiting.
const READ_TIMEOUT: Duration = Duration::from_mins(10);
/// A busy service is asked twice more, a few seconds apart: the trader is waiting.
const RETRY: RetryPolicy =
    RetryPolicy { max_attempts: 3, base_delay: Duration::from_secs(2), max_delay: Duration::from_secs(15) };
/// How many images of a conversation are sent again with each question, the latest ones: each costs
/// as much every time. The older ones are only named.
const IMAGES_SENT: usize = 8;

/// The service that answers, and how it is paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    /// The OpenAI API with the trader's key, billed by use.
    OpenAi,
    /// The trader's ChatGPT plan, through "Sign in with ChatGPT".
    ChatGpt,
    /// The Gemini API with the trader's key, with a free tier.
    Gemini,
}

impl Service {
    pub const ALL: [Self; 3] = [Self::ChatGpt, Self::OpenAi, Self::Gemini];

    /// A short stable name, for the settings.
    pub fn key(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::ChatGpt => "chatgpt",
            Self::Gemini => "gemini",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|service| service.key() == key.trim())
    }

    /// The model used until the trader picks another: the balanced one, which reads images.
    pub fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi | Self::ChatGpt => "gpt-6.2-sol",
            Self::Gemini => "gemini-3.8-flash",
        }
    }
}

/// What lets the app ask a service.
#[derive(Clone)]
pub enum Access {
    OpenAiKey(String),
    ChatGpt(Arc<chatgpt::ChatGpt>),
    GeminiKey(String),
}

impl Access {
    pub fn service(&self) -> Service {
        match self {
            Self::OpenAiKey(_) => Service::OpenAi,
            Self::ChatGpt(_) => Service::ChatGpt,
            Self::GeminiKey(_) => Service::Gemini,
        }
    }
}

impl std::fmt::Debug for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Access({}, <redacted>)", self.service().key())
    }
}

/// Why a question got no answer, in words for the trader.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AiError {
    #[error("{}", crate::tr!("cloud.ai.error.bad_key"))]
    BadKey,
    #[error("{}", crate::tr!("cloud.ai.error.no_credit"))]
    NoCredit,
    #[error("{}", crate::tr!("cloud.ai.error.busy"))]
    Busy,
    #[error("{}", crate::tr!("cloud.ai.error.overloaded"))]
    Overloaded,
    #[error("{}", crate::tr!("cloud.ai.error.unknown_model", model = .0))]
    UnknownModel(String),
    /// The model does not take the [`Effort`] chosen.
    #[error("{}", crate::tr!("cloud.ai.error.effort_refused", model = .0))]
    EffortRefused(String),
    /// The service would not answer this (its safety rules).
    #[error("{}", crate::tr!("cloud.ai.error.blocked"))]
    Blocked,
    /// The answer was too long, or came back empty.
    #[error("{}", crate::tr!("cloud.ai.error.cut_short"))]
    CutShort,
    /// The connection ended in the middle of the answer.
    #[error("{}", crate::tr!("cloud.ai.error.interrupted"))]
    Interrupted,
    /// The trader stopped it: not an error to show.
    #[error("{}", crate::tr!("cloud.ai.error.stopped"))]
    Stopped,
    /// Nobody is signed in with ChatGPT, or the session ended.
    #[error("{}", crate::tr!("cloud.ai.error.sign_in_again"))]
    SignInAgain,
    /// The trader signed in without letting the app use their plan.
    #[error("{}", crate::tr!("cloud.ai.error.plan_not_shared"))]
    PlanNotShared,
    #[error("{}", crate::tr!("cloud.ai.error.plan_limit"))]
    PlanLimit,
    #[error("{}", crate::tr!("cloud.ai.error.plan_not_eligible"))]
    PlanNotEligible,
    #[error("{}", crate::tr!("cloud.ai.error.plan_unavailable"))]
    PlanUnavailable,
    #[error("{}", crate::tr!("cloud.ai.error.service", status = .status, message = .message))]
    Service { status: u16, message: String },
    /// Anything of the network, the sign-in or the credential store, already in words.
    #[error("{0}")]
    Other(String),
}

impl From<CloudError> for AiError {
    fn from(error: CloudError) -> Self {
        match error {
            CloudError::Cancelled => Self::Stopped,
            CloudError::SignedOut => Self::SignInAgain,
            other => Self::Other(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, AiError>;

/// An image of the conversation, as the service gets it.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// Its place in the conversation, counted from 1: what the tools call it by.
    pub number: usize,
    bytes: Arc<[u8]>,
    mime: &'static str,
}

impl Image {
    /// An image the services read (PNG, JPEG, WebP, GIF), told by its first bytes; `None` for
    /// anything else, whatever its name says.
    pub fn new(number: usize, bytes: impl Into<Arc<[u8]>>) -> Option<Self> {
        let bytes: Arc<[u8]> = bytes.into();
        let mime = match &*bytes {
            [0x89, b'P', b'N', b'G', ..] => "image/png",
            [0xff, 0xd8, 0xff, ..] => "image/jpeg",
            [b'G', b'I', b'F', b'8', ..] => "image/gif",
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
            _ => return None,
        };
        Some(Self { number, bytes, mime })
    }

    fn base64(&self) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(&self.bytes)
    }
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}, {}, {} bytes)", self.number, self.mime, self.bytes.len())
    }
}

/// One turn of a conversation.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    User {
        text: String,
        images: Vec<Image>,
    },
    Model(Answer),
    /// What the tools a [`Message::Model`] asked for said, in the same order.
    Results(Vec<ToolResult>),
}

/// What the model said: text, tools to run, or both.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub text: String,
    pub calls: Vec<ToolCall>,
    replay: Replay,
}

/// The answer as the service wrote it, sent back to it as it was: its reasoning is signed.
#[derive(Debug, Clone, PartialEq)]
struct Replay {
    family: Family,
    items: Vec<Value>,
}

/// Services that read each other's answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    OpenAi,
    Gemini,
}

/// A tool the model wants run.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    /// What the service knows the call by, when it names one.
    id: Option<String>,
    pub name: String,
    pub arguments: Value,
}

impl ToolCall {
    /// The answer to this call.
    pub fn result(&self, content: Value) -> ToolResult {
        ToolResult { id: self.id.clone(), name: self.name.clone(), content }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolResult {
    id: Option<String>,
    name: String,
    /// A JSON object.
    content: Value,
}

/// A question: the conversation so far, ending with what the model is to answer.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    pub model: &'a str,
    /// How long it thinks; `None` leaves it to the model.
    pub effort: Option<Effort>,
    pub instructions: &'a str,
    pub messages: &'a [Message],
    pub tools: &'a [Tool],
}

/// A model an access can use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    /// What the service calls it.
    pub name: String,
    /// The levels of thinking it takes, from the least to the most; none when it takes no level.
    pub efforts: Vec<Effort>,
}

/// What an answer is told as it comes.
struct Watch<'a> {
    on_text: &'a mut dyn FnMut(&str),
    stop: &'a AtomicBool,
    /// Text was passed on: the question is not asked again, the trader would read it twice.
    said: bool,
}

impl Watch<'_> {
    fn text(&mut self, piece: &str) {
        if !piece.is_empty() {
            self.said = true;
            (self.on_text)(piece);
        }
    }

    fn go_on(&self) -> ControlFlow<()> {
        if self.stop.load(Ordering::Relaxed) { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    }
}

/// Asks one service. It blocks on the network: use it from a background thread.
#[derive(Debug, Clone)]
pub struct Client {
    access: Access,
    base_url: Option<String>,
    http: Http,
    retry: RetryPolicy,
}

impl Client {
    pub fn new(access: Access) -> Self {
        Self { access, base_url: None, http: Http::patient(READ_TIMEOUT), retry: RETRY }
    }

    /// Another address than the service's own, for tests.
    #[must_use]
    pub fn with_base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = Some(url.into().trim_end_matches('/').to_owned());
        self
    }

    /// How a busy service is asked again.
    #[must_use]
    pub fn with_retry(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    pub fn service(&self) -> Service {
        self.access.service()
    }

    /// Asks `ask`. `on_text` gets the text as it is written, piece by piece where the service streams;
    /// the answer has all of it. Setting `stop` from another thread ends the wait at the next piece.
    ///
    /// # Errors
    ///
    /// [`AiError`] says what the trader can do about it; [`AiError::Stopped`] when `stop` was set.
    pub fn ask(&self, ask: &Ask<'_>, stop: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> Result<Answer> {
        let mut watch = Watch { on_text, stop, said: false };
        let mut attempt = 1;
        loop {
            let (failure, wait) = match self.once(ask, &mut watch) {
                Ok(answer) => return Ok(answer),
                Err(failure) => failure,
            };
            let again = matches!(failure, AiError::Busy | AiError::Overloaded | AiError::PlanUnavailable);
            if !again || watch.said || attempt >= self.retry.max_attempts {
                return Err(failure);
            }
            self.pause(attempt, wait, stop)?;
            attempt += 1;
        }
    }

    /// The models the access can use for the assistant, the default one first when it is among them.
    /// It also tells whether the access works at all.
    ///
    /// # Errors
    ///
    /// [`AiError`], as [`Client::ask`].
    pub fn models(&self) -> Result<Vec<Model>> {
        let mut models = match &self.access {
            Access::OpenAiKey(key) => openai::models(&self.http, &self.base(openai::BASE_URL), key),
            Access::ChatGpt(session) => {
                with_session(session, |token| openai::plan_models(&self.http, &self.base(openai::BASE_URL), token))
            }
            Access::GeminiKey(key) => gemini::models(&self.http, &self.base(gemini::BASE_URL), key),
        }
        .map_err(|(failure, _)| failure)?;
        models.sort_by_key(|model| model.id != self.service().default_model());
        Ok(models)
    }

    fn base(&self, own: &str) -> String {
        self.base_url.clone().unwrap_or_else(|| own.to_owned())
    }

    fn once(&self, ask: &Ask<'_>, watch: &mut Watch<'_>) -> Tried<Answer> {
        match &self.access {
            Access::OpenAiKey(key) => {
                openai::ask(&self.http, &self.base(openai::BASE_URL), key, openai::Route::Key, ask, watch)
            }
            Access::ChatGpt(session) => with_session(session, |token| {
                openai::ask(&self.http, &self.base(openai::BASE_URL), token, openai::Route::Plan, ask, watch)
            }),
            Access::GeminiKey(key) => gemini::ask(&self.http, &self.base(gemini::BASE_URL), key, ask, watch),
        }
    }

    /// Waits before the next try, a moment at a time so that a stop is heard.
    fn pause(&self, attempt: u32, asked: Option<Duration>, stop: &AtomicBool) -> Result<()> {
        const MOMENT: Duration = Duration::from_millis(100);
        let mut left = self.retry.delay(attempt, asked);
        while !left.is_zero() {
            if stop.load(Ordering::Relaxed) {
                return Err(AiError::Stopped);
            }
            let nap = left.min(MOMENT);
            std::thread::sleep(nap);
            left -= nap;
        }
        Ok(())
    }
}

/// Runs `call` with the session's token, and once more with a new one when it was refused.
fn with_session<T>(session: &chatgpt::ChatGpt, mut call: impl FnMut(&str) -> Tried<T>) -> Tried<T> {
    let token = session.access_token().map_err(|failure| (failure, None))?;
    match call(&token) {
        Err((AiError::SignInAgain, _)) => {
            let fresh = session.renewed_after_rejection(&token).map_err(|failure| (failure, None))?;
            call(&fresh)
        }
        done => done,
    }
}

/// The outcome of one try; a failure says how long the service asks to wait, when it does.
type Tried<T> = std::result::Result<T, (AiError, Option<Duration>)>;

/// The number of the first image that is sent again: the ones before it are only named.
fn first_image_sent(messages: &[Message]) -> usize {
    let mut numbers: Vec<usize> = messages
        .iter()
        .flat_map(|message| match message {
            Message::User { images, .. } => images.as_slice(),
            _ => &[],
        })
        .map(|image| image.number)
        .collect();
    numbers.sort_unstable();
    let skipped = numbers.len().saturating_sub(IMAGES_SENT);
    numbers.get(skipped).copied().unwrap_or_default()
}

/// What an image is announced with, so that the model can call it by its number.
fn image_label(image: &Image, first_sent: usize) -> String {
    if image.number < first_sent {
        format!("[image {}, sent earlier in the conversation]", image.number)
    } else {
        format!("[image {}]", image.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_told_by_its_bytes() {
        let png = Image::new(1, vec![0x89, b'P', b'N', b'G', 0]).expect("a PNG");
        assert_eq!((png.mime, png.number), ("image/png", 1));
        assert_eq!(Image::new(1, b"RIFF1234WEBPVP8 ".to_vec()).expect("a WebP").mime, "image/webp");
        assert_eq!(Image::new(1, b"%PDF-1.7".to_vec()), None);
        assert_eq!(Image::new(1, Vec::new()), None);
    }

    #[test]
    fn only_the_latest_images_are_sent_again() {
        let user = |number: usize| Message::User {
            text: String::new(),
            images: vec![Image::new(number, vec![0xff, 0xd8, 0xff]).expect("a JPEG")],
        };
        assert_eq!(first_image_sent(&[]), 0);
        assert_eq!(first_image_sent(&(1..=3).map(user).collect::<Vec<_>>()), 1);
        assert_eq!(first_image_sent(&(1..=10).map(user).collect::<Vec<_>>()), 3);
    }

    #[test]
    fn a_service_is_stored_by_its_key_and_an_access_hides_its_secret() {
        for service in Service::ALL {
            assert_eq!(Service::parse(service.key()), Some(service));
        }
        assert_eq!(Service::parse("claude"), None);
        assert!(!format!("{:?}", Access::GeminiKey("AIza-secret".into())).contains("secret"));
    }
}
