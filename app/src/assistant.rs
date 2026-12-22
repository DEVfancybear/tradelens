//! The AI assistant, from the app's side: whether it is on, which service answers and with what
//! access, the conversation ([`talk`]) and the texts written on request ([`compose`]).
//!
//! It is off until the trader turns it on, and nothing is sent before that. The service, the model and
//! what is shared are settings of this device (`ai.`); the keys and the ChatGPT session are in the
//! operating system's credential store.
//!
//! Nothing here touches a signal off the UI thread: the network and the credential store are used in
//! `blocking`, every task runs under the root's owner, so that leaving a page stops nothing.

pub(crate) mod compose;
mod reveal;
pub(crate) mod talk;

use talk::Forgot;

use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use nsh_core::prelude::*;
use tradelens_cloud::{
    CloudError,
    ai::{
        Access, AiError, Client, Effort, Model, Service,
        chatgpt::{ChatGpt, Endpoints, Secrets, SignOut},
    },
    auth::SignInOptions,
};
use tradelens_core::{
    Db, DbError,
    assistant::{Context, Picture, Share},
    i18n::Lang,
};

use crate::{
    cloud::{Env, open_in_browser},
    i18n,
    store::{Store, store},
    zone,
};

/// What the assistant needs before it can be asked something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Missing {
    /// The trader has not turned it on.
    TurnedOn,
    /// The service chosen has no key, or nobody is signed in to it.
    Access(Service),
}

/// `1` once the trader turned the assistant on.
const ON_SETTING: &str = "ai.on";
/// The service that answers ([`Service::key`]).
const SERVICE_SETTING: &str = "ai.service";
/// Before the key of a service: the model chosen for it.
const MODEL_SETTING: &str = "ai.model.";
/// Before the key of a service: how long its model thinks ([`Effort::key`]), empty for the model's own.
const EFFORT_SETTING: &str = "ai.effort.";
/// `1` when the assistant may see amounts of money, and what the trader wrote.
const MONEY_SETTING: &str = "ai.share_money";
const NOTES_SETTING: &str = "ai.share_notes";
/// How long the browser has for signing in: choosing another account or a code by e-mail takes a while.
const SIGN_IN_WAIT: Duration = Duration::from_mins(10);
/// Another address for the services and the sign-in (a test server).
pub const URL_SETTING: &str = "ai.url";

/// The names the API keys are kept under.
fn key_secret(service: Service) -> Option<&'static str> {
    match service {
        Service::OpenAi => Some("openai-key"),
        Service::Gemini => Some("gemini-key"),
        Service::ChatGpt => None,
    }
}

/// What the trader chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Config {
    pub(crate) on: bool,
    pub(crate) service: Service,
    /// The model chosen for a service, by its key.
    models: BTreeMap<String, String>,
    /// The level of thinking chosen for a service, by its key; none leaves it to the model.
    efforts: BTreeMap<String, Effort>,
    pub(crate) share: Share,
    url: Option<String>,
    env: Env,
}

impl Config {
    fn read(db: &Db) -> Result<Self, DbError> {
        let given = |key: &str| Ok::<_, DbError>(db.setting(key)?.filter(|value| !value.trim().is_empty()));
        let is_on = |key: &str| Ok::<_, DbError>(given(key)?.as_deref() == Some("1"));
        let (mut models, mut efforts) = (BTreeMap::new(), BTreeMap::new());
        for service in Service::ALL {
            if let Some(model) = given(&format!("{MODEL_SETTING}{}", service.key()))? {
                models.insert(service.key().to_owned(), model);
            }
            if let Some(effort) =
                given(&format!("{EFFORT_SETTING}{}", service.key()))?.as_deref().and_then(Effort::parse)
            {
                efforts.insert(service.key().to_owned(), effort);
            }
        }
        Ok(Self {
            on: is_on(ON_SETTING)?,
            service: given(SERVICE_SETTING)?.as_deref().and_then(Service::parse).unwrap_or(Service::ChatGpt),
            models,
            efforts,
            share: Share { money: is_on(MONEY_SETTING)?, notes: is_on(NOTES_SETTING)? },
            url: given(URL_SETTING)?,
            env: Env::read(db)?,
        })
    }

    /// The model asked: the one chosen, or the service's usual one.
    pub(crate) fn model(&self) -> String {
        self.models.get(self.service.key()).cloned().unwrap_or_else(|| self.service.default_model().to_owned())
    }

    /// How long the model is to think; `None` leaves it to the model.
    pub(crate) fn effort(&self) -> Option<Effort> {
        self.efforts.get(self.service.key()).copied()
    }
}

/// What the app can get in with.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Keys {
    /// The e-mail address of who signed in with ChatGPT.
    pub(crate) chatgpt: Option<String>,
    openai: bool,
    gemini: bool,
}

impl Keys {
    fn look(env: &Env, session: &ChatGpt) -> Self {
        // A credential store that cannot be read has nothing to offer; using a key says why.
        let has = |service| key_secret(service).is_some_and(|name| matches!(Secrets::load(env, name), Ok(Some(_))));
        Self { chatgpt: session.account().ok().flatten(), openai: has(Service::OpenAi), gemini: has(Service::Gemini) }
    }

    pub(crate) fn has(&self, service: Service) -> bool {
        match service {
            Service::ChatGpt => self.chatgpt.is_some(),
            Service::OpenAi => self.openai,
            Service::Gemini => self.gemini,
        }
    }
}

/// What the settings are waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Phase {
    #[default]
    Idle,
    /// The trader is on OpenAI's page in the browser.
    SigningIn,
    SigningOut,
    /// Asking the service whether the access works.
    Checking,
}

/// How the last thing asked of the settings went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Notice {
    /// The access works, with this many models.
    Works(usize),
    /// Signed out here, while OpenAI could not be told.
    SignOutUnconfirmed,
    Failed(AiError),
    /// A setting could not be stored.
    NotStored(String),
}

/// The handle to the assistant, made once by [`provide`].
#[derive(Clone, Copy)]
pub(crate) struct Assistant {
    /// `None` until the settings are read.
    pub(crate) config: Signal<Option<Config>>,
    /// `None` until the credential store is read.
    pub(crate) keys: Signal<Option<Keys>>,
    /// The models a service offered when it was last asked.
    pub(crate) models: Signal<Vec<(Service, Vec<Model>)>>,
    pub(crate) phase: Signal<Phase>,
    pub(crate) notice: Signal<Option<Notice>>,
    pub(crate) talk: talk::Talk,
    written: Signal<Vec<compose::Text>>,
    /// One for the whole run: each renewal of the session ends the token before it.
    session: Stored<Option<Arc<ChatGpt>>>,
    cancel: Stored<Option<Arc<AtomicBool>>>,
    /// The root's owner: what was asked goes on when its page is left.
    owner: Owner,
    store: Store,
}

impl std::fmt::Debug for Assistant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Assistant").finish_non_exhaustive()
    }
}

/// Makes the assistant for everything under the caller and reads its settings. Call it once, in the
/// root.
pub(crate) fn provide() {
    let assistant = Assistant {
        config: signal(None),
        keys: signal(None),
        models: signal(Vec::new()),
        phase: signal(Phase::Idle),
        notice: signal(None),
        talk: talk::Talk::new(),
        written: signal(Vec::new()),
        session: stored(None),
        cancel: stored(None),
        owner: Owner::current(),
        store: store(),
    };
    provide_context(assistant);
    // Only this handle changes these settings, so they are read once, and again when a restore puts
    // another database in place.
    effect(move || {
        if assistant.store.is_ready() {
            let _ = assistant.store.replaced();
            untracked(|| assistant.read_settings());
        }
    });
}

/// The assistant's handle; read while building, never in a listener.
pub(crate) fn assistant() -> Assistant {
    use_context::<Assistant>().expect("the root provides the assistant")
}

impl Assistant {
    /// Whether the trader turned it on (tracked).
    pub(crate) fn is_on(self) -> bool {
        self.config.with(|config| config.as_ref().is_some_and(|config| config.on))
    }

    /// Whether a question can be asked: it is on, and there is access to the service chosen (tracked).
    pub(crate) fn is_ready(self) -> bool {
        self.missing().is_none()
    }

    /// What keeps a question from being asked; `None` when nothing does (tracked).
    pub(crate) fn missing(self) -> Option<Missing> {
        self.config.with(|config| match config {
            Some(config) if config.on => {
                let has_access = self.keys.with(|keys| keys.as_ref().is_some_and(|keys| keys.has(config.service)));
                (!has_access).then_some(Missing::Access(config.service))
            }
            _ => Some(Missing::TurnedOn),
        })
    }

    fn read_settings(self) {
        // After a restore, those read before are another database's.
        self.config.set(None);
        self.owner.run(move || {
            self.store.read(Config::read, move |read| match read {
                Ok(config) => {
                    self.config.set(Some(config));
                    self.look_for_keys();
                }
                Err(error) => self.notice.set(Some(Notice::NotStored(error))),
            });
        });
    }

    fn look_for_keys(self) {
        let Some((env, session)) = self.credentials() else { return };
        self.owner.run(move || {
            spawn(async move {
                if let Ok(found) = blocking(move || Keys::look(&env, &session)).await {
                    self.keys.set(Some(found));
                }
            });
        });
    }

    /// Where the secrets are, and the ChatGPT session; `None` before the settings are read.
    fn credentials(self) -> Option<(Env, Arc<ChatGpt>)> {
        let config = self.config.get_untracked()?;
        let session = self.session.get().unwrap_or_else(|| {
            let session = ChatGpt::new(Arc::new(config.env.clone()));
            let session = Arc::new(match &config.url {
                Some(url) => session.with_endpoints(Endpoints {
                    authorize: format!("{url}/authorize"),
                    token: format!("{url}/token"),
                    discovery: format!("{url}/discovery"),
                }),
                None => session,
            });
            self.session.replace(Some(Arc::clone(&session)));
            session
        });
        Some((config.env, session))
    }

    /// Changes the settings here at once, and stores `key`. Nothing before they are read: the read under
    /// way would put back on screen what is no longer stored.
    fn choose(self, key: String, value: impl Into<String>, change: impl FnOnce(&mut Config)) {
        if self.config.with_untracked(Option::is_none) {
            return;
        }
        self.config.update(|config| {
            if let Some(config) = config {
                change(config);
            }
        });
        let value = value.into();
        self.store.writer().run(
            move |db| db.set_setting(&key, &value),
            move |stored| {
                if let Err(error) = stored {
                    self.notice.set(Some(Notice::NotStored(error)));
                }
            },
        );
    }

    /// Turns the assistant on or off. Off, a question under way is asked no further.
    pub(crate) fn turn(self, on: Switch) {
        if on == Switch::Off {
            self.stop();
        }
        self.choose(ON_SETTING.to_owned(), on.stored(), |config| config.on = on == Switch::On);
    }

    /// Has `service` answer. It is not told what was said to the one before it.
    pub(crate) fn use_service(self, service: Service) {
        if self.config.with_untracked(|config| config.as_ref().is_some_and(|config| config.service != service)) {
            self.forget(Forgot::OtherService);
        }
        self.notice.set(None);
        self.choose(SERVICE_SETTING.to_owned(), service.key(), |config| config.service = service);
    }

    pub(crate) fn use_model(self, model: String) {
        let Some(service) = self.config.with_untracked(|config| config.as_ref().map(|config| config.service)) else {
            return;
        };
        let stored = model.clone();
        self.choose(format!("{MODEL_SETTING}{}", service.key()), stored, |config| {
            config.models.insert(service.key().to_owned(), model);
        });
        self.keep_effort_taken();
    }

    /// Has the model think for as long as `effort` says; `None` leaves it to the model.
    pub(crate) fn use_effort(self, effort: Option<Effort>) {
        let Some(service) = self.config.with_untracked(|config| config.as_ref().map(|config| config.service)) else {
            return;
        };
        let stored = effort.map_or("", Effort::key);
        self.choose(format!("{EFFORT_SETTING}{}", service.key()), stored, |config| {
            match effort {
                Some(effort) => config.efforts.insert(service.key().to_owned(), effort),
                None => config.efforts.remove(service.key()),
            };
        });
    }

    /// The service that answers and its model, named as the service names it once it was asked for its
    /// models (tracked).
    pub(crate) fn answering(self) -> Option<(Service, String)> {
        let (service, chosen) =
            self.config.with(|config| config.as_ref().map(|config| (config.service, config.model())))?;
        let name = self.offered(service, &chosen, |model| model.name.clone());
        Some((service, name.unwrap_or(chosen)))
    }

    /// Something of `model` as `service` listed it, if it was asked (tracked).
    fn offered<T>(self, service: Service, model: &str, read: impl FnOnce(&Model) -> T) -> Option<T> {
        self.models.with(|all| {
            let (_, models) = all.iter().find(|(known, _)| *known == service)?;
            models.iter().find(|offered| offered.id == model).map(read)
        })
    }

    /// The levels of thinking the model chosen takes: as the service listed them, else as its name
    /// tells (tracked).
    pub(crate) fn efforts(self) -> Vec<Effort> {
        let Some((service, chosen)) =
            self.config.with(|config| config.as_ref().map(|config| (config.service, config.model())))
        else {
            return Vec::new();
        };
        self.offered(service, &chosen, |model| model.efforts.clone())
            .unwrap_or_else(|| service.efforts(&chosen).to_vec())
    }

    /// Goes back to the model's own level when the model chosen does not take the one chosen.
    fn keep_effort_taken(self) {
        let chosen = self.config.with_untracked(|config| config.as_ref().and_then(Config::effort));
        if chosen.is_some_and(|effort| !untracked(|| self.efforts()).contains(&effort)) {
            self.use_effort(None);
        }
    }

    pub(crate) fn share_money(self, on: Switch) {
        self.forget_if_off(on);
        self.choose(MONEY_SETTING.to_owned(), on.stored(), |config| config.share.money = on == Switch::On);
    }

    pub(crate) fn share_notes(self, on: Switch) {
        self.forget_if_off(on);
        self.choose(NOTES_SETTING.to_owned(), on.stored(), |config| config.share.notes = on == Switch::On);
    }

    /// What is no longer shared is not sent again either, as part of the conversation so far.
    fn forget_if_off(self, on: Switch) {
        if on == Switch::Off {
            self.forget(Forgot::LessShared);
        }
    }

    /// Opens OpenAI's page in the browser and waits for the trader to come back from it.
    pub(crate) fn sign_in(self) {
        let Some((_, session)) = self.credentials().filter(|_| self.phase.get_untracked() == Phase::Idle) else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel.replace(Some(Arc::clone(&cancel)));
        self.begin(Phase::SigningIn);
        self.owner.run(move || {
            spawn(async move {
                let options = SignInOptions { cancel, timeout: SIGN_IN_WAIT };
                let signed_in = answered(blocking(move || session.sign_in(&options, open_in_browser)).await);
                self.cancel.replace(None);
                self.phase.set(Phase::Idle);
                match signed_in {
                    Ok(email) => {
                        self.keys.update(|keys| keys.get_or_insert_default().chatgpt = Some(email));
                        self.check();
                    }
                    Err(AiError::Stopped) => {}
                    Err(failure) => self.notice.set(Some(Notice::Failed(failure))),
                }
            });
        });
    }

    /// Stops waiting for the browser.
    pub(crate) fn cancel_sign_in(self) {
        if let Some(flag) = self.cancel.get() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn sign_out(self) {
        let Some((_, session)) = self.credentials().filter(|_| self.phase.get_untracked() == Phase::Idle) else {
            return;
        };
        self.begin(Phase::SigningOut);
        self.owner.run(move || {
            spawn(async move {
                let signed_out = answered(blocking(move || session.sign_out()).await);
                self.phase.set(Phase::Idle);
                self.notice.set(match signed_out {
                    Ok(SignOut::Confirmed) => None,
                    Ok(SignOut::Unconfirmed) => Some(Notice::SignOutUnconfirmed),
                    Err(failure) => Some(Notice::Failed(failure)),
                });
                self.look_for_keys();
            });
        });
    }

    /// Keeps the API key of the service chosen, then sees whether it works.
    pub(crate) fn save_key(self, key: String) {
        self.change_key(move |env, name| Secrets::save(env, name, &key));
    }

    /// Forgets the API key of the service chosen.
    pub(crate) fn forget_key(self) {
        self.change_key(Secrets::clear);
    }

    fn change_key(self, change: impl FnOnce(&Env, &'static str) -> Result<(), CloudError> + Send + 'static) {
        let Some(config) = self.config.get_untracked() else { return };
        let (Some(name), Some((env, session))) = (key_secret(config.service), self.credentials()) else { return };
        self.notice.set(None);
        self.owner.run(move || {
            spawn(async move {
                let changed = blocking(move || {
                    change(&env, name)?;
                    Ok::<_, CloudError>(Keys::look(&env, &session))
                })
                .await;
                match answered(changed) {
                    Ok(keys) => {
                        let has_key = keys.has(config.service);
                        self.keys.set(Some(keys));
                        if has_key {
                            self.check();
                        }
                    }
                    Err(failure) => self.notice.set(Some(Notice::Failed(failure))),
                }
            });
        });
    }

    /// Asks the service chosen which models it offers, which also tells whether the access works. A
    /// model it no longer offers gives way to the first of them.
    pub(crate) fn check(self) {
        if self.phase.get_untracked() != Phase::Idle {
            return;
        }
        let Some(caller) = self.caller() else { return };
        self.begin(Phase::Checking);
        self.owner.run(move || {
            spawn(async move {
                let service = caller.service;
                let found = answered(blocking(move || caller.client()?.models()).await);
                self.phase.set(Phase::Idle);
                match found {
                    Ok(models) => {
                        self.notice.set(Some(Notice::Works(models.len())));
                        self.offer(service, models);
                    }
                    Err(failure) => self.fail(failure),
                }
            });
        });
    }

    fn offer(self, service: Service, models: Vec<Model>) {
        let chosen = self
            .config
            .with_untracked(|config| config.as_ref().filter(|config| config.service == service).map(Config::model));
        let gone = chosen.is_some_and(|chosen| models.iter().all(|model| model.id != chosen));
        let first = models.first().map(|model| model.id.clone());
        self.models.update(|all| {
            all.retain(|(known, _)| *known != service);
            all.push((service, models));
        });
        match first.filter(|_| gone) {
            Some(first) => self.use_model(first),
            None => self.keep_effort_taken(),
        }
    }

    /// Shows a failure in the settings; a ChatGPT session that ended is one the app no longer has.
    fn fail(self, failure: AiError) {
        self.lost(&failure);
        self.notice.set(Some(Notice::Failed(failure)));
    }

    fn lost(self, failure: &AiError) {
        if *failure == AiError::SignInAgain {
            self.look_for_keys();
        }
    }

    fn begin(self, phase: Phase) {
        batch(|| {
            self.phase.set(phase);
            self.notice.set(None);
        });
    }

    /// What a background thread asks the service with; `None` before the settings are read.
    fn caller(self) -> Option<Caller> {
        let (env, session) = self.credentials()?;
        let config = self.config.get_untracked()?;
        let (model, effort) = (config.model(), config.effort());
        Some(Caller { service: config.service, model, effort, url: config.url, env, session })
    }

    /// What the tools and the instructions know of the moment, but for what the database says
    /// ([`Moment::context`]).
    fn moment(self) -> Moment {
        Moment {
            account: self.store.accounts.get_untracked().id(),
            share: self.config.with_untracked(|config| config.as_ref().map_or_default(|config| config.share)),
            lang: untracked(i18n::language),
            local_offset_min: zone::local_offset_min(),
        }
    }
}

/// Whether something the trader switches is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Switch {
    On,
    Off,
}

impl From<bool> for Switch {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

impl Switch {
    /// As the settings store it.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "1",
            Self::Off => "0",
        }
    }
}

/// The access of a service, to be taken from the credential store on a blocking thread.
#[derive(Debug, Clone)]
struct Caller {
    service: Service,
    model: String,
    effort: Option<Effort>,
    url: Option<String>,
    env: Env,
    session: Arc<ChatGpt>,
}

impl Caller {
    fn client(&self) -> Result<Client, AiError> {
        let key = |service: Service| -> Result<String, AiError> {
            let name = key_secret(service).ok_or(AiError::BadKey)?;
            Secrets::load(&self.env, name)?.ok_or(AiError::BadKey)
        };
        let client = Client::new(match self.service {
            Service::OpenAi => Access::OpenAiKey(key(Service::OpenAi)?),
            Service::Gemini => Access::GeminiKey(key(Service::Gemini)?),
            Service::ChatGpt => Access::ChatGpt(Arc::clone(&self.session)),
        });
        Ok(match &self.url {
            Some(url) => client.with_base_url(url),
            None => client,
        })
    }
}

/// The part of a [`Context`] the UI thread knows.
#[derive(Debug, Clone, Copy)]
struct Moment {
    account: Option<i64>,
    share: Share,
    lang: Lang,
    local_offset_min: i32,
}

impl Moment {
    /// The whole context, with the clock the database says times are shown on.
    fn context(self, db: &Db, pictures: Vec<Picture>) -> Result<Context, DbError> {
        Ok(Context {
            now_utc_ms: chrono::Utc::now().timestamp_millis(),
            local_offset_min: self.local_offset_min,
            display: zone::time_display(db)?,
            account: self.account,
            pictures,
            share: self.share,
            lang: self.lang,
        })
    }
}

/// The outcome of a task on a blocking thread: one that panicked is a failure like another.
fn answered<T, E: std::fmt::Display>(outcome: Result<Result<T, impl Into<AiError>>, E>) -> Result<T, AiError> {
    match outcome {
        Ok(done) => done.map_err(Into::into),
        Err(stopped) => Err(AiError::Other(t!("assistant.stopped", error = stopped))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_assistant_is_off_and_shares_nothing_until_the_trader_says_so() {
        let mut db = Db::in_memory().expect("a memory database opens");
        let config = Config::read(&db).expect("reads");
        assert!(!config.on);
        assert_eq!(config.share, Share::default());
        assert_eq!((config.service, config.model().as_str()), (Service::ChatGpt, Service::ChatGpt.default_model()));

        assert_eq!(config.effort(), None, "left to the model");

        for (key, value) in [
            (ON_SETTING, "1"),
            (SERVICE_SETTING, "gemini"),
            ("ai.model.gemini", "gemini-9"),
            ("ai.effort.gemini", "high"),
            ("ai.effort.chatgpt", ""),
            (NOTES_SETTING, "1"),
        ] {
            db.set_setting(key, value).expect("stored");
        }
        let config = Config::read(&db).expect("reads");
        assert!(config.on);
        assert_eq!((config.service, config.model().as_str()), (Service::Gemini, "gemini-9"));
        assert_eq!(config.effort(), Some(Effort::High));
        assert_eq!(config.share, Share { money: false, notes: true });
    }
}
