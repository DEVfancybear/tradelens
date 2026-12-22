//! "Sign in with ChatGPT": the trader lets TradeLens use their ChatGPT plan, so that the assistant
//! needs no API key.
//!
//! An app without a server registers itself while the trader signs in: it asks as
//! [`FIRST_CLIENT_ID`], and the redirect brings back the client id issued to this installation, which
//! it uses from then on. The flow is the one of [`crate::auth`] otherwise: the system browser, PKCE and
//! a redirect to the loopback address.
//!
//! The access token lives in memory only. The refresh token, which changes at each use, and who
//! signed in are kept as [`Secrets`].

use std::net::TcpListener;
use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{AiError, Result};
use crate::CloudError;
use crate::auth::{SignInOptions, Tokens, pkce_challenge, random_token, wait_for_redirect};
use crate::http::{Http, Request, Response, query, unix_now};
use crate::token_store::KeyringStore;

/// The client id of an installation that has none yet.
const FIRST_CLIENT_ID: &str = "dynamic_agent_client";
/// What OpenAI calls the app on the consent page the first time.
const APP_NAME: &str = "TradeLens";
/// What the tokens are for.
const RESOURCE: &str = "https://api.openai.com/v1";
/// The permission to use the plan: the trader can sign in without giving it.
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// The path of the redirect: fixed, only the port may change from one sign-in to the next.
const REDIRECT_PATH: &str = "/auth/callback";
const ISSUER: &str = "https://auth.openai.com";
/// What the lifetime of an access token is taken for when the answer does not say.
const LIFETIME_SECS: i64 = 3600;

/// The names of the secrets.
const REFRESH_SECRET: &str = "chatgpt-refresh";
const CLIENT_SECRET: &str = "chatgpt-client";
const HOST_SECRET: &str = "chatgpt-host";

/// Answers of the token endpoint after which only a new sign-in helps.
const DEAD_SESSION: [&str; 6] = [
    "invalid_grant",
    "invalid_refresh_token",
    "token_expired",
    "refresh_token_expired",
    "refresh_token_invalidated",
    "refresh_token_reused",
];

/// Where secrets are kept between runs, by name: the credential store of the operating system.
pub trait Secrets: Send + Sync {
    /// # Errors
    ///
    /// [`CloudError::Store`] when the store cannot be read.
    fn load(&self, name: &str) -> crate::Result<Option<String>>;

    /// # Errors
    ///
    /// [`CloudError::Store`] when the store cannot be written.
    fn save(&self, name: &str, secret: &str) -> crate::Result<()>;

    /// Forgets a secret; one that is not there is not an error.
    ///
    /// # Errors
    ///
    /// [`CloudError::Store`] when the store cannot be written.
    fn clear(&self, name: &str) -> crate::Result<()>;
}

impl Secrets for KeyringStore {
    fn load(&self, name: &str) -> crate::Result<Option<String>> {
        self.load_secret(name)
    }

    fn save(&self, name: &str, secret: &str) -> crate::Result<()> {
        self.save_secret(name, secret)
    }

    fn clear(&self, name: &str) -> crate::Result<()> {
        self.clear_secret(name)
    }
}

/// OpenAI's addresses; replaced in tests by a local server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    /// The document that says where a session is ended.
    pub discovery: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: format!("{ISSUER}/api/accounts/authorize"),
            token: format!("{ISSUER}/api/accounts/oauth/token"),
            discovery: format!("{ISSUER}/.well-known/openid-configuration"),
        }
    }
}

/// Who signed in, and the client id OpenAI issued for them here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Registration {
    client_id: String,
    email: String,
}

/// Whether OpenAI confirmed that a session was ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignOut {
    Confirmed,
    /// The app forgot the session, but OpenAI could not be told: the trader can end it on their
    /// ChatGPT account's own page.
    Unconfirmed,
}

/// The ChatGPT session of this installation. Share it between threads in an [`Arc`]: refreshes are
/// serialised, since each one ends the refresh token before it.
pub struct ChatGpt {
    secrets: Arc<dyn Secrets>,
    endpoints: Endpoints,
    http: Http,
    current: Mutex<Option<Tokens>>,
}

impl std::fmt::Debug for ChatGpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatGpt").field("endpoints", &self.endpoints).finish_non_exhaustive()
    }
}

impl ChatGpt {
    pub fn new(secrets: Arc<dyn Secrets>) -> Self {
        Self { secrets, endpoints: Endpoints::default(), http: Http::default(), current: Mutex::new(None) }
    }

    #[must_use]
    pub fn with_endpoints(mut self, endpoints: Endpoints) -> Self {
        self.endpoints = endpoints;
        self
    }

    /// The e-mail address of who is signed in, `None` when nobody is.
    ///
    /// # Errors
    ///
    /// [`AiError::Other`] when the credential store cannot be read.
    pub fn account(&self) -> Result<Option<String>> {
        if self.secrets.load(REFRESH_SECRET)?.is_none() {
            return Ok(None);
        }
        Ok(Some(self.registration()?.map_or_default(|known| known.email)))
    }

    /// Opens OpenAI's page through `open_browser`, waits for the trader to come back from it, and
    /// keeps the session. Returns their e-mail address.
    ///
    /// # Errors
    ///
    /// [`AiError::Stopped`] when the trader cancels, here or there; [`AiError::PlanNotShared`] when
    /// they signed in without letting the app use their plan; [`AiError::Other`] when the wait times
    /// out or OpenAI refuses.
    pub fn sign_in(&self, options: &SignInOptions, open_browser: impl FnOnce(&str)) -> Result<String> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|e| CloudError::Network(crate::tr!("cloud.auth.port_failed", error = e)))?;
        listener.set_nonblocking(true).map_err(|e| CloudError::Network(e.to_string()))?;
        let port = listener.local_addr().map_err(|e| CloudError::Network(e.to_string()))?.port();
        let redirect_uri = format!("http://127.0.0.1:{port}{REDIRECT_PATH}");

        let known = self.registration()?;
        let host = self.host_id()?;
        let (verifier, state, nonce) = (random_token(32)?, random_token(16)?, random_token(16)?);
        let attempt = Attempt { redirect_uri: &redirect_uri, host: &host, state: &state, nonce: &nonce };
        open_browser(&self.authorize_url(&attempt, &pkce_challenge(&verifier), known.as_ref()));

        let redirect = wait_for_redirect(&listener, &state, options)?;
        let client_id = redirect
            .get("client_id")
            .map(str::to_owned)
            .or_else(|| known.map(|known| known.client_id))
            .ok_or_else(|| CloudError::Auth(crate::tr!("cloud.ai.no_client_issued")))?;
        let answer = self.token(&[
            ("grant_type", "authorization_code"),
            ("client_id", &client_id),
            ("code", redirect.code()),
            ("code_verifier", &verifier),
            ("redirect_uri", &redirect_uri),
            ("resource", RESOURCE),
        ])?;
        let who = Who::read(answer.id_token.as_deref().unwrap_or_default());
        who.check(&client_id, &nonce)?;
        let granted = answer.scope.as_deref().or_else(|| redirect.get("scope")).unwrap_or_default();
        let shared = granted.split_whitespace().any(|scope| scope == PLAN_SCOPE);
        let (tokens, refresh_token) = answer.tokens()?;
        if !shared {
            // Of no use to the app: OpenAI is told to end it.
            self.end(&client_id, &refresh_token);
            return Err(AiError::PlanNotShared);
        }
        let mut current = locked(&self.current);
        self.keep(&Registration { client_id, email: who.email.clone() })?;
        self.secrets.save(REFRESH_SECRET, &refresh_token)?;
        *current = Some(tokens);
        Ok(who.email)
    }

    /// Ends the session at OpenAI and forgets it here, whatever OpenAI answers.
    ///
    /// # Errors
    ///
    /// [`AiError::Other`] when the credential store cannot be changed.
    pub fn sign_out(&self) -> Result<SignOut> {
        let mut current = locked(&self.current);
        *current = None;
        let ended = match (self.registration()?, self.secrets.load(REFRESH_SECRET)?) {
            (Some(known), Some(refresh_token)) => self.end(&known.client_id, &refresh_token),
            _ => SignOut::Confirmed,
        };
        self.secrets.clear(REFRESH_SECRET)?;
        // The client id goes too: it belongs to the account that signed out.
        self.secrets.clear(CLIENT_SECRET)?;
        Ok(ended)
    }

    /// An access token good for the next minute.
    pub(super) fn access_token(&self) -> Result<String> {
        let mut current = locked(&self.current);
        match current.as_ref() {
            Some(tokens) if !tokens.is_expired(unix_now()) => Ok(tokens.access_token.clone()),
            _ => self.renew(&mut current),
        }
    }

    /// Another access token than `rejected`, which was refused.
    pub(super) fn renewed_after_rejection(&self, rejected: &str) -> Result<String> {
        let mut current = locked(&self.current);
        match current.as_ref() {
            // Another thread has renewed it already.
            Some(tokens) if tokens.access_token != rejected && !tokens.is_expired(unix_now()) => {
                Ok(tokens.access_token.clone())
            }
            _ => self.renew(&mut current),
        }
    }

    fn renew(&self, current: &mut Option<Tokens>) -> Result<String> {
        let saved = self.secrets.load(REFRESH_SECRET)?;
        let (Some(known), Some(refresh_token)) = (self.registration()?, saved) else {
            return Err(AiError::SignInAgain);
        };
        let answer = self.token(&[
            ("grant_type", "refresh_token"),
            ("client_id", &known.client_id),
            ("refresh_token", &refresh_token),
            ("resource", RESOURCE),
        ]);
        let (tokens, fresh) = match answer {
            Ok(answer) => {
                TokenAnswer { refresh_token: answer.refresh_token.or(Some(refresh_token)), ..answer }.tokens()?
            }
            Err(AiError::SignInAgain) => {
                // Over for good; the client id stays, for the next sign-in.
                *current = None;
                self.secrets.clear(REFRESH_SECRET)?;
                return Err(AiError::SignInAgain);
            }
            Err(other) => return Err(other),
        };
        self.secrets.save(REFRESH_SECRET, &fresh)?;
        let token = tokens.access_token.clone();
        *current = Some(tokens);
        Ok(token)
    }

    fn authorize_url(&self, attempt: &Attempt<'_>, challenge: &str, known: Option<&Registration>) -> String {
        let mut pairs = vec![
            ("client_id", known.map_or(FIRST_CLIENT_ID, |known| &known.client_id)),
            ("ext_agent_host_id", attempt.host),
            ("response_type", "code"),
            ("redirect_uri", attempt.redirect_uri),
            ("scope", SCOPES),
            ("resource", RESOURCE),
            ("state", attempt.state),
            ("nonce", attempt.nonce),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
        ];
        match known {
            None => pairs.push(("agent_name_hint", APP_NAME)),
            Some(known) if !known.email.is_empty() => pairs.push(("login_hint", &known.email)),
            Some(_) => {}
        }
        format!("{}?{}", self.endpoints.authorize, query(&pairs))
    }

    /// Asks the token endpoint. A session that is over is [`AiError::SignInAgain`].
    fn token(&self, fields: &[(&str, &str)]) -> Result<TokenAnswer> {
        let response = self.http.send(&Request::post(&self.endpoints.token).form(fields))?;
        if response.is_success() {
            return Ok(response.json()?);
        }
        let (code, words) = refusal(&response);
        if DEAD_SESSION.contains(&code.as_str()) && fields.contains(&("grant_type", "refresh_token")) {
            return Err(AiError::SignInAgain);
        }
        Err(CloudError::Auth(words).into())
    }

    /// Tells OpenAI that a session is over. Best effort: signing out always works.
    fn end(&self, client_id: &str, refresh_token: &str) -> SignOut {
        let ended = self.http.send(&Request::get(&self.endpoints.discovery)).and_then(|document| {
            let document = document.ok()?.value();
            let url = document["revocation_endpoint"].as_str().unwrap_or_default();
            let fields = [("token", refresh_token), ("token_type_hint", "refresh_token"), ("client_id", client_id)];
            self.http.send(&Request::post(url).form(&fields))?.ok()
        });
        match ended {
            Ok(_) => SignOut::Confirmed,
            Err(error) => {
                log::warn!("OpenAI was not told that the ChatGPT session is over: {error}");
                SignOut::Unconfirmed
            }
        }
    }

    fn registration(&self) -> Result<Option<Registration>> {
        // What cannot be read any more is as good as nothing: the trader signs in again.
        Ok(self.secrets.load(CLIENT_SECRET)?.and_then(|json| serde_json::from_str(&json).ok()))
    }

    fn keep(&self, registration: &Registration) -> Result<()> {
        let json = serde_json::to_string(registration).map_err(|e| CloudError::Store(e.to_string()))?;
        Ok(self.secrets.save(CLIENT_SECRET, &json)?)
    }

    /// What this installation calls itself: random, made once, saying nothing about the machine.
    fn host_id(&self) -> Result<String> {
        if let Some(known) = self.secrets.load(HOST_SECRET)? {
            return Ok(known);
        }
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes).map_err(|e| CloudError::Auth(crate::tr!("cloud.auth.no_random", error = e)))?;
        let id = format!("urn:uuid:{}", uuid_v4(bytes));
        self.secrets.save(HOST_SECRET, &id)?;
        Ok(id)
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("lock poisoned")
}

/// What one sign-in is recognised by.
struct Attempt<'a> {
    redirect_uri: &'a str,
    host: &'a str,
    state: &'a str,
    nonce: &'a str,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: Option<i64>,
    /// The permissions given, separated by spaces.
    scope: Option<String>,
}

impl TokenAnswer {
    /// The access token to keep in memory, and the refresh token to store.
    fn tokens(self) -> Result<(Tokens, String)> {
        let refresh_token =
            self.refresh_token.ok_or_else(|| CloudError::Auth(crate::tr!("cloud.ai.no_refresh_token")))?;
        let expires_at = unix_now() + self.expires_in.unwrap_or(LIFETIME_SECS);
        Ok((Tokens { access_token: self.access_token, refresh_token: None, expires_at }, refresh_token))
    }
}

/// The code and the words of a refusal: `{"error": "invalid_grant", …}` or `{"error": {"code": …}}`.
fn refusal(response: &Response) -> (String, String) {
    let body = response.value();
    let code = body["error"].as_str().or_else(|| body["error"]["code"].as_str()).unwrap_or_default().to_owned();
    let words = body["error_description"].as_str().or_else(|| body["error"]["message"].as_str());
    let words = match words {
        Some(words) => words.to_owned(),
        None if code.is_empty() => crate::tr!("cloud.auth.service_error", status = response.status),
        None => code.clone(),
    };
    (code, words)
}

/// What the id token says of who signed in.
///
/// It comes straight from the token endpoint over TLS, which is what vouches for it (`OpenID` Connect
/// Core, section 3.1.3.7): its signature is not checked again.
#[derive(Debug, PartialEq, Eq)]
struct Who {
    email: String,
    issuer: Option<String>,
    audience: Vec<String>,
    nonce: Option<String>,
}

impl Who {
    fn read(id_token: &str) -> Self {
        let payload = id_token.split('.').nth(1).unwrap_or_default();
        let claims: Value = URL_SAFE_NO_PAD
            .decode(payload.trim_end_matches('='))
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default();
        let text = |claim: &Value| claim.as_str().map(str::to_owned);
        let audience = match &claims["aud"] {
            Value::Array(all) => all.iter().filter_map(text).collect(),
            one => text(one).into_iter().collect(),
        };
        Self {
            email: text(&claims["email"]).unwrap_or_default(),
            issuer: text(&claims["iss"]),
            audience,
            nonce: text(&claims["nonce"]),
        }
    }

    /// Whether the token was made by OpenAI, for this client, in answer to this attempt.
    fn check(&self, client_id: &str, nonce: &str) -> Result<()> {
        let issued = self.issuer.as_deref().is_some_and(|issuer| issuer.trim_end_matches('/') == ISSUER);
        let for_us = self.audience.iter().any(|audience| audience == client_id);
        if issued && for_us && self.nonce.as_deref() == Some(nonce) {
            return Ok(());
        }
        log::warn!("the id token does not match: issuer {issued}, audience {for_us}");
        Err(CloudError::Auth(crate::tr!("cloud.ai.identity_mismatch")).into())
    }
}

/// Random bytes as the text of a version 4 UUID (RFC 9562).
fn uuid_v4(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let value = u128::from_be_bytes(bytes);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        value >> 96,
        (value >> 80) & 0xffff,
        (value >> 64) & 0xffff,
        (value >> 48) & 0xffff,
        value & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_named_by_a_version_4_uuid() {
        assert_eq!(uuid_v4([0xff; 16]), "ffffffff-ffff-4fff-bfff-ffffffffffff");
        assert_eq!(uuid_v4([0; 16]), "00000000-0000-4000-8000-000000000000");
    }

    #[test]
    fn an_identity_for_another_client_or_attempt_is_refused() {
        let claims = r#"{"iss":"https://auth.openai.com","aud":["oaiapp_1"],"nonce":"n","email":"a@example.com"}"#;
        let who = Who::read(&format!("head.{}.sign", URL_SAFE_NO_PAD.encode(claims)));
        assert_eq!(who.email, "a@example.com");
        assert_eq!(who.check("oaiapp_1", "n"), Ok(()));
        assert!(who.check("oaiapp_2", "n").is_err(), "another client");
        assert!(who.check("oaiapp_1", "m").is_err(), "another attempt");
        assert!(Who::read("not a token").check("oaiapp_1", "n").is_err());
    }
}
