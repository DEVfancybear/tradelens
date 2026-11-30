//! The MT5 connection as the app runs it: the accounts the trader signed in to, each kept connected
//! by a [`Link`] on a thread of its own, and what the screens show of them.
//!
//! A link's thread writes each poll's deals into the database itself and bumps the revision when
//! something changed ([`store::data_changed`]), so the pages read again; what the screens show of
//! the connection (its state, the open positions) comes back to the UI thread through a channel
//! that a short timer empties. A position that opens while connected puts the plan prompt on screen.
//!
//! The accounts are kept in the `mt5.accounts` setting, their passwords in the operating system's
//! credential store (`Env::save_secret`, in memory for tests and the demo).

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use tradelens_core::{AccountInfo, Db, DbError, DealBatch, TradeKey, journal::EntryPlan};
use tradelens_mt5::{
    AccountRef, Event, Levels, Link, LinkSettings, LinkState, Login, Mt5Error, Opener, Password, Position,
    install::{self, Install},
    installer, memory,
    python::{self, Python},
    runtime,
};

use crate::{
    cloud::Env,
    pages::entry_plan::{self, PlanRequest},
    store::{self, SharedDb, Store, Writer, store, writer},
    ui::controls::root_owner,
};

/// The accounts signed in to, as JSON (`[{login, server, terminal}]`).
pub(crate) const ACCOUNTS_SETTING: &str = "mt5.accounts";
/// `memory`: terminals are the broker in memory (`tradelens_mt5::memory`), for tests and the demo.
pub(crate) const MODE_SETTING: &str = "mt5.mode";
/// The Python to run the worker with, when the one found is not the one wanted.
pub(crate) const PYTHON_SETTING: &str = "mt5.python";
/// `0`: a position that opens does not put the plan prompt on screen.
pub(crate) const PROMPT_SETTING: &str = "mt5.plan_prompt";

/// The connection's settings that belong to this machine: a restore from another one keeps them.
pub(crate) const LOCAL_SETTINGS: [&str; 4] = [ACCOUNTS_SETTING, MODE_SETTING, PYTHON_SETTING, PROMPT_SETTING];

/// What the deals a link writes are stored as (`deals.source`): an MT5 feed, so they are not editable.
const SOURCE: &str = "mt5";

/// How often the timer takes what the links' threads said.
const DRAIN_EVERY: Duration = Duration::from_millis(250);

/// How often a connected account's equity is written to the database. It moves with every tick
/// while a position is open, and each write is a change the cloud sync uploads; the card shows the
/// live figure anyway.
const EQUITY_EVERY: Duration = Duration::from_mins(5);

/// The name of an account's password in the credential store.
fn secret_name(account: &AccountRef) -> String {
    format!("mt5:{account}")
}

/// Whether a sign-in's password is kept for the next start of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PasswordChoice {
    /// Kept in the operating system's credential store (on Windows, Credential Manager encrypts it
    /// for the Windows user); the account connects on its own at the next start.
    Remember,
    /// Used for this run only, and any password kept before is removed: the next start asks for it.
    ThisRunOnly,
}

/// What a sign-in keeps once it has logged in: the account always, its password when asked to.
#[derive(Debug, Clone)]
enum Keep {
    WithPassword(Password),
    /// The password is used until the app closes (kept in memory), never in the credential store.
    ForThisRun(Password),
}

/// What the connection holds for sign-ins, on the UI thread.
#[derive(Debug, Default)]
struct Pending {
    /// What a sign-in that has not logged in yet keeps, by link, once that link has.
    by_link: BTreeMap<u64, Keep>,
    /// The passwords of the accounts signed in to for this run only: what "Kết nối lại" and a
    /// restore log in with, since the credential store holds none for them.
    this_run: BTreeMap<AccountRef, Password>,
}

impl Keep {
    fn of(choice: PasswordChoice, password: &Password) -> Self {
        match choice {
            PasswordChoice::Remember => Self::WithPassword(password.clone()),
            PasswordChoice::ThisRunOnly => Self::ForThisRun(password.clone()),
        }
    }
}

/// An account signed in to, as the setting keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    login: String,
    server: String,
    /// The installed `terminal64.exe` the account's portable copy was made from.
    #[serde(default)]
    terminal: PathBuf,
    /// The trader signed out of it: it stays offered in the Terminal MT5 select (with its password,
    /// when one is kept) but does not connect by itself at the next start.
    #[serde(default)]
    signed_out: bool,
}

impl Saved {
    fn account(&self) -> AccountRef {
        AccountRef::new(&self.login, &self.server)
    }

    /// `live` as the setting keeps it while signed in to.
    fn of(live: &Live) -> Self {
        Self {
            login: live.account.login.clone(),
            server: live.account.server.clone(),
            terminal: live.terminal.clone(),
            signed_out: false,
        }
    }
}

/// A password kept for an account, and how: what choosing the account puts in the sign-in form.
#[derive(Debug, Clone)]
pub(crate) struct KeptPassword {
    pub(crate) password: Password,
    pub(crate) choice: PasswordChoice,
}

/// What the machine has for the connection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Setup {
    /// The machine has been looked at (Python, terminals).
    pub(crate) checked: bool,
    /// Terminals are the broker in memory: nothing else is needed.
    pub(crate) demo: bool,
    pub(crate) python: Option<Python>,
    pub(crate) installs: Vec<Install>,
}

impl Setup {
    /// Whether only Python (or its `MetaTrader5` package) is missing, which the app installs itself.
    pub(crate) fn needs_python(&self) -> bool {
        !self.demo && cfg!(windows) && self.checked && self.python.as_ref().is_none_or(|python| !python.has_package)
    }

    /// Whether no MetaTrader 5 terminal was found, which the app installs with MetaQuotes'
    /// installer ([`installer`]).
    pub(crate) fn needs_terminal(&self) -> bool {
        !self.demo && cfg!(windows) && self.checked && self.installs.is_empty()
    }

    /// Why an account cannot be connected yet; `None` when it can.
    pub(crate) fn missing(&self) -> Option<Notice> {
        if self.demo {
            return None;
        }
        if !cfg!(windows) {
            return Some(Notice::NotWindows);
        }
        if !self.checked {
            return Some(Notice::CheckingMachine);
        }
        match &self.python {
            None => Some(Notice::NoPython),
            Some(python) if !python.has_package => Some(Notice::NoPackage(python.version.clone())),
            Some(_) => None,
        }
    }
}

/// Where an account's connection stands, for the screens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Status {
    /// Making the account's portable terminal (the first time) and starting it.
    Preparing,
    Connecting,
    Connected,
    /// The terminal could not be reached; the link tries again by itself.
    Retrying(Notice),
    /// The server refused the login.
    Refused(Notice),
    Stopped,
}

/// What the trader last did with an account of the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Session {
    /// Signed in to: connected, or on its way, with a card.
    SignedIn,
    /// Signed out of ("Đăng xuất"): its link is stopped and no card shows it, but it stays kept
    /// (offered in the Terminal MT5 select) until it is signed in to again or forgotten.
    SignedOut,
    /// Forgotten (the select's ✕): it goes once its link has stopped.
    Removing,
}

/// An account of the connection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Live {
    pub(crate) account: AccountRef,
    /// The installed terminal its portable copy is made from.
    terminal: PathBuf,
    /// Kept in the settings and the credential store (after its first login).
    saved: bool,
    session: Session,
    /// The link this account listens to: what an older link of the account still says is ignored.
    link_id: Option<u64>,
    /// Its terminal is being made ready (or an older link is being stopped): a second start waits.
    starting: bool,
    pub(crate) status: Status,
    pub(crate) info: Option<AccountInfo>,
    /// The account's id in the database, once a poll has been stored.
    pub(crate) account_id: Option<i64>,
    pub(crate) positions: Vec<Position>,
    /// The positions the link has already seen (each puts the plan prompt on screen once): a
    /// position missing from one poll does not count as new when it shows again.
    seen: BTreeSet<i64>,
    /// When the last poll arrived, milliseconds since 1970 on the machine's clock.
    pub(crate) polled_at: Option<i64>,
}

impl Live {
    /// An account not kept yet: it is once its first login succeeds.
    fn new(account: AccountRef, terminal: PathBuf) -> Self {
        Self {
            account,
            terminal,
            saved: false,
            session: Session::SignedIn,
            link_id: None,
            starting: false,
            status: Status::Preparing,
            info: None,
            account_id: None,
            positions: Vec::new(),
            seen: BTreeSet::new(),
            polled_at: None,
        }
    }

    /// The trader forgot it: it goes once its link has stopped.
    fn removing(&self) -> bool {
        self.session == Session::Removing
    }

    /// The trader signed out of it: kept, but neither connected nor shown with a card.
    fn signed_out(&self) -> bool {
        self.session == Session::SignedOut
    }

    /// The trader signed in to it: connected, or on its way, with a card.
    fn is_signed_in(&self) -> bool {
        self.session == Session::SignedIn
    }

    /// `Exness Demo (52012345)`, or the login and the server before the first login.
    pub(crate) fn title(&self) -> String {
        match self.info.as_ref().map(|info| info.name.trim()).filter(|name| !name.is_empty()) {
            Some(name) => format!("{name} ({})", self.account.login),
            None => format!("{} · {}", self.account.login, self.account.server),
        }
    }
}

/// The connection as the screens see it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct State {
    pub(crate) setup: Setup,
    pub(crate) accounts: Vec<Live>,
    /// A position that opens puts the plan prompt on screen.
    pub(crate) prompt_plans: bool,
    /// What the connection is busy with (installing the package, checking the machine).
    pub(crate) busy: Option<Busy>,
    /// Why the last sign-in or setting up failed.
    pub(crate) error: Option<Notice>,
    /// The settings were read: the saved accounts are being connected.
    pub(crate) loaded: bool,
    env: Option<Env>,
    python_choice: Option<PathBuf>,
}

impl State {
    pub(crate) fn live(&self, account: &AccountRef) -> Option<&Live> {
        self.accounts.iter().find(|live| live.account == *account)
    }

    fn live_mut(&mut self, account: &AccountRef) -> Option<&mut Live> {
        self.accounts.iter_mut().find(|live| live.account == *account)
    }

    /// The account whose current link is `id`.
    fn of_link(&self, id: u64) -> Option<&Live> {
        self.accounts.iter().find(|live| live.link_id == Some(id))
    }

    fn of_link_mut(&mut self, id: u64) -> Option<&mut Live> {
        self.accounts.iter_mut().find(|live| live.link_id == Some(id))
    }

    /// The connected account the database knows as `account_id`, and its position `ticket`.
    pub(crate) fn position(&self, account_id: i64, ticket: i64) -> Option<(&Live, &Position)> {
        self.accounts
            .iter()
            .filter(|live| live.account_id == Some(account_id) && live.status == Status::Connected)
            .find_map(|live| live.positions.iter().find(|p| p.ticket == ticket).map(|p| (live, p)))
    }

    /// The accounts signed in to (connected or on their way), each shown with a card; not those the
    /// trader signed out of.
    pub(crate) fn signed_in(&self) -> impl Iterator<Item = &Live> {
        self.accounts.iter().filter(|live| !live.signed_out())
    }

    /// How many accounts are connected.
    pub(crate) fn connected(&self) -> usize {
        self.accounts.iter().filter(|live| live.status == Status::Connected).count()
    }
}

/// What a link's thread tells the UI thread, tagged with the link it comes from.
#[derive(Debug)]
enum Heard {
    State(u64, LinkState),
    Polled(Polled),
}

/// A poll as the UI thread hears it: the account's id once its deals are stored, and what the card
/// shows. `first` is the first poll since the login: its positions were open before.
#[derive(Debug)]
struct Polled {
    link: u64,
    account_id: Option<i64>,
    info: AccountInfo,
    positions: Vec<Position>,
    first: bool,
}

/// Whether terminals are MetaTrader or the broker in memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Terminal,
    Demo,
}

/// How Python is made ready: the package into a Python of the machine (for the user), or the app's
/// own Python (installed when missing) with the pinned packages.
#[derive(Debug)]
enum Plan {
    Package(Python),
    Private,
}

/// A size as the busy line says it: `12,6 MB` (`12.6 MB`).
fn megabytes(bytes: u64) -> String {
    let tenths = bytes.saturating_add(50_000) / 100_000;
    t!("mt5.megabytes", whole = tenths / 10, tenth = tenths % 10)
}

/// What the connection is busy with. Kept as a code, not words, so that the card says it in the
/// language chosen when it is shown: [`Busy::text`], on the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Busy {
    /// Looking at the machine for Python and terminals.
    Checking,
    /// Downloading MetaQuotes' installer of this many bytes.
    DownloadingInstaller(u64),
    /// MetaQuotes' installer is running.
    InstallingTerminal,
    /// `pip` is putting the package into a Python of the machine.
    InstallingPackage,
    /// Downloading the app's own Python of this many bytes.
    DownloadingPython(u64),
    /// Putting the package into the app's own Python.
    InstallingPrivatePackage,
    /// Looking at Python again once it was installed.
    CheckingAgain,
}

impl Busy {
    /// The words for the trader; call it on the UI thread.
    pub(crate) fn text(&self) -> String {
        match self {
            Self::Checking => t!("mt5.busy.checking"),
            Self::DownloadingInstaller(size) => t!("mt5.busy.download_installer", size = megabytes(*size)),
            Self::InstallingTerminal => t!("mt5.busy.install_terminal"),
            Self::InstallingPackage => t!("mt5.busy.install_package"),
            Self::DownloadingPython(size) => t!("mt5.busy.download_python", size = megabytes(*size)),
            Self::InstallingPrivatePackage => t!("mt5.busy.install_private_package"),
            Self::CheckingAgain => t!("mt5.busy.recheck"),
        }
    }
}

/// A line the connection says to the trader: why something cannot be done or failed. It is a code
/// with its facts, not words: it is made where the app's text cannot be read (a blocking thread) and
/// kept while the language may change, so [`Notice::text`] makes the words on the UI thread. What
/// the crates already worded (the worker's, the installer's) is carried as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Notice {
    /// The connection only runs on Windows.
    NotWindows,
    /// The machine is still being looked at.
    CheckingMachine,
    /// No Python: the app can install its own.
    NoPython,
    /// A Python (this version) without the `MetaTrader5` package.
    NoPackage(String),
    /// No Python was found when a terminal was to be prepared.
    PythonNotFound,
    /// The app has no data folder to run the connection in.
    NoFolder,
    /// The worker's script could not be written.
    ScriptFailed(String),
    /// The account's terminal could not be copied.
    CopyFailed(String),
    /// The thread preparing the terminal stopped.
    PrepareStopped(String),
    /// The setting of the accounts cannot be read (its parse error), so nothing writes over it.
    SettingBroken(String),
    /// Looking at the machine failed.
    CheckFailed(String),
    /// The account could not be kept, for this reason.
    KeepFailed(Box<Notice>),
    /// No password is kept for an account.
    NoPassword,
    /// The settings are not read yet.
    NotLoaded,
    /// The account number is not made of digits.
    LoginDigits,
    /// The sign-in form has a field empty.
    Incomplete,
    /// The account is being connected already.
    AlreadyStarting,
    /// Something installs or checks: sign in later.
    BusyLogin,
    /// The machine is being looked at: try again.
    CheckingRetry,
    /// The database is not open yet.
    NoDatabase,
    /// Something installs or checks: try again later.
    BusyRetry,
    /// The app has no data folder to put the installer in.
    NoInstallerFolder,
    /// Python is installing: try again later.
    Installing,
    /// The app has no data folder to install Python in.
    NoPythonFolder,
    /// Python was installed but cannot be used yet.
    Unusable,
    /// No MetaTrader 5 terminal to sign in with.
    NoTerminal,
    /// The server refused the login.
    LoginRefused(String),
    /// The terminal refused a request.
    Refused(String),
    /// The terminal cannot be reached.
    Unreachable(String),
    /// An order was sent and not answered.
    Uncertain(String),
    /// Words that were already made.
    Words(String),
}

impl From<&Mt5Error> for Notice {
    fn from(error: &Mt5Error) -> Self {
        match error {
            Mt5Error::LoginRefused(message) => Self::LoginRefused(message.clone()),
            Mt5Error::Refused { message, .. } => Self::Refused(message.clone()),
            Mt5Error::Unreachable(message) => Self::Unreachable(message.clone()),
            Mt5Error::Uncertain(message) => Self::Uncertain(message.clone()),
            Mt5Error::Setup(message) => Self::Words(message.clone()),
        }
    }
}

impl Notice {
    /// The words for the trader; call it on the UI thread.
    pub(crate) fn text(&self) -> String {
        match self {
            // On a Mac it says what to use instead: MT5's own report, imported.
            Self::NotWindows if cfg!(target_os = "macos") => t!("mt5.notice.not_on_macos"),
            Self::NotWindows => t!("mt5.notice.not_windows"),
            Self::CheckingMachine => t!("mt5.notice.checking_machine"),
            Self::NoPython => t!("mt5.notice.no_python", version = runtime::VERSION),
            Self::NoPackage(version) => t!("mt5.notice.no_package", version = version),
            Self::PythonNotFound => t!("mt5.notice.python_not_found"),
            Self::NoFolder => t!("mt5.notice.no_folder"),
            Self::ScriptFailed(error) => t!("mt5.notice.script_failed", error = error),
            Self::CopyFailed(error) => t!("mt5.notice.copy_failed", error = error),
            Self::PrepareStopped(error) => t!("mt5.notice.prepare_stopped", error = error),
            Self::SettingBroken(error) => t!("mt5.notice.setting_broken", setting = ACCOUNTS_SETTING, error = error),
            Self::CheckFailed(error) => t!("mt5.notice.check_failed", error = error),
            Self::KeepFailed(why) => t!("mt5.notice.keep_failed", error = why.text()),
            Self::NoPassword => t!("mt5.notice.no_password"),
            Self::NotLoaded => t!("mt5.notice.not_loaded"),
            Self::LoginDigits => t!("mt5.notice.login_digits"),
            Self::Incomplete => t!("mt5.notice.incomplete"),
            Self::AlreadyStarting => t!("mt5.notice.already_starting"),
            Self::BusyLogin => t!("mt5.notice.busy_login"),
            Self::CheckingRetry => t!("mt5.notice.checking_retry"),
            Self::NoDatabase => t!("mt5.notice.no_database"),
            Self::BusyRetry => t!("mt5.notice.busy_retry"),
            Self::NoInstallerFolder => t!("mt5.notice.no_installer_folder"),
            Self::Installing => t!("mt5.notice.installing"),
            Self::NoPythonFolder => t!("mt5.notice.no_python_folder"),
            Self::Unusable => t!("mt5.notice.unusable"),
            Self::NoTerminal => t!("mt5.notice.no_terminal"),
            Self::LoginRefused(message) => t!("mt5.notice.login_refused", message = message),
            Self::Refused(message) => t!("mt5.notice.refused", message = message),
            Self::Unreachable(message) => t!("mt5.notice.unreachable", message = message),
            Self::Uncertain(message) => t!("mt5.notice.uncertain", message = message),
            Self::Words(words) => words.clone(),
        }
    }
}

/// Takes the app's copy of MetaTrader 5 into `setup`, first among the terminals; what to tell the
/// trader: why it did not work, or that MetaQuotes' copy in `Program Files` is still there.
fn take_installed(setup: &mut Setup, installed: Result<installer::Installed, Mt5Error>) -> Option<Notice> {
    match installed {
        Ok(installed) => {
            setup.installs.retain(|install| install.terminal != installed.install.terminal);
            setup.installs.insert(0, installed.install);
            installed.left_behind.map(Notice::Words)
        }
        Err(error) => Some(Notice::from(&error)),
    }
}

/// Whether a position that opens puts the plan prompt on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlanPrompt {
    Ask,
    Skip,
}

type Links = Arc<Mutex<BTreeMap<AccountRef, Arc<Link>>>>;

/// Downloads an installer into a folder: [`installer::download`].
type Download = Arc<dyn Fn(&Path) -> Result<PathBuf, Mt5Error> + Send + Sync>;
/// Runs a downloaded installer and copies MetaTrader 5 into the connection's folder (the second
/// path): [`installer::run`].
type RunInstaller = Arc<dyn Fn(&Path, &Path) -> Result<installer::Installed, Mt5Error> + Send + Sync>;

/// How MetaTrader 5 is put on a machine without it: MetaQuotes' installer, downloaded then run.
/// The tests give steps that touch neither the network nor the machine.
#[derive(Clone)]
pub(crate) struct TerminalSetup {
    download: Download,
    run: RunInstaller,
}

impl TerminalSetup {
    fn official() -> Self {
        Self { download: Arc::new(installer::download), run: Arc::new(installer::run) }
    }
}

impl std::fmt::Debug for TerminalSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalSetup").finish_non_exhaustive()
    }
}

/// The connection's handle; `Copy`, provided once by the root.
#[derive(Clone, Copy)]
pub(crate) struct Mt5 {
    pub(crate) state: Signal<State>,
    links: Stored<Links>,
    /// What the links' threads tell the UI thread: the sending half is given to each link.
    heard: Stored<(Sender<Heard>, Receiver<Heard>)>,
    /// What sign-ins keep: by link until it logs in, and the passwords used for this run only.
    pending: Stored<Pending>,
    /// The id the next link gets.
    next_link: Stored<u64>,
    store: Store,
    write: Writer,
    owner: Owner,
    terminal_setup: Stored<TerminalSetup>,
}

impl std::fmt::Debug for Mt5 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mt5").finish_non_exhaustive()
    }
}

/// Provides the connection to what the root makes after it, and connects the saved accounts once
/// the database is open. Call after the store and the root owner.
pub(crate) fn provide() {
    provide_with(TerminalSetup::official());
}

/// [`provide`], with `terminal_setup` installing MetaTrader 5.
fn provide_with(terminal_setup: TerminalSetup) {
    let (sender, receiver) = mpsc::channel();
    let mt5 = Mt5 {
        state: signal(State { prompt_plans: true, ..State::default() }),
        links: stored(Links::default()),
        heard: stored((sender, receiver)),
        pending: stored(Pending::default()),
        next_link: stored(1),
        store: store(),
        write: writer(),
        owner: root_owner(),
        terminal_setup: stored(terminal_setup),
    };
    provide_context(mt5);
    set_interval(DRAIN_EVERY, move || mt5.drain());
    let started = stored(false);
    effect(move || {
        if mt5.store.is_ready() && !started.get() {
            started.replace(true);
            untracked(|| mt5.load());
        }
    });
    // A restore replaces the database: each link read only from its newest deal, which the restored
    // data may not have yet, so every kept account logs in again and reads its whole history.
    let restores = stored(mt5.store.replaced());
    effect(move || {
        let now = mt5.store.replaced();
        if now != restores.get() {
            restores.replace(now);
            untracked(|| mt5.read_everything_again());
        }
    });
}

/// The connection; read while building, never in a listener.
pub(crate) fn mt5() -> Mt5 {
    use_context::<Mt5>().expect("the root provides the MT5 connection")
}

/// What the settings hold for the connection.
#[derive(Debug)]
struct Config {
    env: Env,
    saved: Vec<Saved>,
    demo: bool,
    python: Option<PathBuf>,
    prompt: bool,
}

/// The accounts the setting keeps; the inner error when the setting cannot be read, so that nothing
/// writes over it.
fn saved_accounts(db: &Db) -> Result<Result<Vec<Saved>, Notice>, DbError> {
    Ok(match db.setting(ACCOUNTS_SETTING)? {
        None => Ok(Vec::new()),
        Some(json) if json.trim().is_empty() => Ok(Vec::new()),
        Some(json) => serde_json::from_str(&json).map_err(|error| Notice::SettingBroken(error.to_string())),
    })
}

fn read_config(db: &Db) -> Result<Config, DbError> {
    let saved = saved_accounts(db)?.unwrap_or_else(|error| {
        log::error!("mt5: {error:?}");
        Vec::new()
    });
    let demo = db.setting(MODE_SETTING)?.as_deref() == Some("memory")
        || std::env::var("TRADELENS_MT5").is_ok_and(|v| v.trim().eq_ignore_ascii_case("memory"));
    Ok(Config {
        env: Env::read(db)?,
        saved,
        demo,
        python: db.setting(PYTHON_SETTING)?.filter(|p| !p.trim().is_empty()).map(PathBuf::from),
        prompt: db.setting(PROMPT_SETTING)?.as_deref() != Some("0"),
    })
}

/// Rewrites the kept accounts with `change`; refuses (inner error) when the setting cannot be read.
fn change_saved(db: &mut Db, change: impl FnOnce(&mut Vec<Saved>)) -> Result<Result<(), Notice>, DbError> {
    let mut saved = match saved_accounts(db)? {
        Ok(saved) => saved,
        Err(error) => return Ok(Err(error)),
    };
    change(&mut saved);
    let json = serde_json::to_string(&saved).map_err(|error| DbError::Invalid(error.to_string()))?;
    db.set_setting(ACCOUNTS_SETTING, &json)?;
    Ok(Ok(()))
}

/// The folder the connection keeps its files in (the worker's scripts, the portable terminals),
/// next to the database; `None` when the app keeps its data in memory. Call it on the UI thread:
/// NSH tells the data folder only there (on a blocking thread it panics: no reactive runtime).
pub(crate) fn folder() -> Option<PathBuf> {
    Store::database_path().and_then(|path| path.parent().map(|dir| dir.join("mt5")))
}

/// The folder, under the connection's, of the portable copy the app makes for each account.
const COPIES_DIR: &str = "terminals";

/// How many times removing a portable copy is tried before it is given up, and how long apart. On
/// Windows a file just written or just closed (the terminal that has only now exited, an antivirus
/// scanning a new `terminal64.exe`) is held for a moment and the first removal fails.
const REMOVE_TRIES: u32 = 20;
const REMOVE_RETRY_AFTER: Duration = Duration::from_millis(500);

/// Removes the portable copy of `account` under `root`, trying again while Windows holds a file of it.
/// Runs on a blocking thread: it sleeps between tries.
fn remove_copy_retrying(root: &Path, account: &AccountRef) -> std::io::Result<()> {
    let mut tried = 1;
    loop {
        match install::remove_copy(root, account) {
            Err(error) if tried < REMOVE_TRIES => {
                log::debug!("mt5: the portable terminal is held ({error}), trying again");
                tried += 1;
                std::thread::sleep(REMOVE_RETRY_AFTER);
            }
            done => return done,
        }
    }
}

/// The portable copy of each account kept (and not being forgotten), with the account as the
/// settings keep it, once each: what the trader may choose to fill in an account's login and
/// server. `files` is the connection's [`folder`].
pub(crate) fn kept_copies(state: &State, files: &Path) -> Vec<(AccountRef, PathBuf)> {
    let root = files.join(COPIES_DIR);
    let mut seen = BTreeSet::new();
    state
        .accounts
        .iter()
        .filter(|live| live.saved && !live.removing())
        .map(|live| (live.account.clone(), install::copy_folder(&root, &live.account).join(install::TERMINAL_EXE)))
        .filter(|(_, copy)| seen.insert(compared(copy)))
        .collect()
}

/// Whether `terminal` is one of the portable copies the app made for an account (under
/// `mt5/terminals`): it names that account, but it is no terminal to copy for another. Call it on
/// the UI thread, as [`folder`].
pub(crate) fn is_own_copy(terminal: &Path) -> bool {
    folder().is_some_and(|files| is_copy_in(terminal, &files))
}

/// Whether `terminal` lies under the portable terminals of the connection's folder `files`, compared
/// as Windows compares paths (without case or the kind of slash).
fn is_copy_in(terminal: &Path, files: &Path) -> bool {
    compared(terminal).starts_with(&format!("{}\\", compared(&files.join(COPIES_DIR))))
}

/// A path as Windows compares it: without case or the kind of slash.
fn compared(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Where the app's own Python goes ([`runtime`]) under the connection's folder `files`.
fn runtime_in(files: &Path) -> PathBuf {
    files.join("runtime")
}

/// Looks at the machine: the Python to use and the terminals installed, the app's own first. `files`
/// is the connection's [`folder`] (the app's own Python and MetaTrader are under it), found on the
/// UI thread: the data folder is the engine's to tell. Blocks for seconds.
fn look(mode: Mode, python: Option<&Path>, files: Option<&Path>) -> Setup {
    if mode == Mode::Demo {
        return Setup { checked: true, demo: true, python: None, installs: Vec::new() };
    }
    if !cfg!(windows) {
        return Setup { checked: true, ..Setup::default() };
    }
    let private = files.map(|files| runtime::executable(&runtime_in(files)));
    let installs = machine_installs(files.and_then(installer::own), install::find_installs(), files);
    Setup { checked: true, demo: false, python: python::find(python, private.as_deref()), installs }
}

/// The terminals to copy for an account: the app's own MetaTrader first, then those `found` on the
/// machine, without the app's copies for accounts under `files`. A copy started once outside
/// `/portable` left a MetaQuotes data folder pointing back to it, sometimes with its path in lower
/// case; [`kept_copies`] offers each account's copy instead, named as the settings keep it.
fn machine_installs(own: Option<Install>, found: Vec<Install>, files: Option<&Path>) -> Vec<Install> {
    let is_copy = |install: &Install| files.is_some_and(|files| is_copy_in(&install.terminal, files));
    own.into_iter().chain(found.into_iter().filter(|install| !is_copy(install))).collect()
}

/// What it takes to start a link: the terminals to open and the login.
struct Prepared {
    open: Opener,
    login: Login,
}

/// Makes the account's portable terminal and the worker's scripts (or nothing, in the demo).
/// `folder` is the connection's ([`folder`]), found on the UI thread. Blocks: the first copy of a
/// terminal takes a while.
fn prepare(
    setup: &Setup,
    folder: Option<&Path>,
    account: &AccountRef,
    terminal: &Path,
    password: Password,
) -> Result<Prepared, Notice> {
    if setup.demo {
        // Any login works in the demo: the first sign-in opens a sample account with that password.
        memory::Broker::named(&account.server).open_demo_account(
            &account.login,
            password.expose(),
            chrono::Utc::now().timestamp_millis(),
        );
        let login = Login { account: account.clone(), password, terminal: terminal.to_path_buf() };
        return Ok(Prepared { open: memory::opener(), login });
    }
    if let Some(why) = setup.missing() {
        return Err(why);
    }
    let python = setup.python.clone().ok_or(Notice::PythonNotFound)?;
    let folder = folder.ok_or(Notice::NoFolder)?;
    let script =
        python::install_scripts(&folder.join("scripts")).map_err(|error| Notice::ScriptFailed(error.to_string()))?;
    let root = folder.join(COPIES_DIR);
    let copy =
        install::portable_copy(terminal, &root, account).map_err(|error| Notice::CopyFailed(error.to_string()))?;
    // Each later login (a retry after a failure) first takes a server list the machine may have
    // learned since: the trader signs in to the server in their own terminal, as the failure asks.
    let open = python::opener(python, script);
    let (source, wanted) = (terminal.to_path_buf(), account.clone());
    let refreshing: Opener = std::sync::Arc::new(move |login: &Login| {
        install::refresh_server_list(&source, &root, &wanted);
        open(login)
    });
    Ok(Prepared { open: refreshing, login: Login { account: account.clone(), password, terminal: copy } })
}

/// Stores a poll's deals; bumps the revision when something changed. The account's id, `None`
/// when the database refused (logged: the next poll tries again).
fn store_poll(db: &SharedDb, batch: &DealBatch) -> Option<i64> {
    let Ok(mut db) = db.lock() else {
        log::error!("mt5 {}: the database lock is poisoned, the deals are not stored", batch.account.login);
        return None;
    };
    match db.upsert_batch(batch, SOURCE) {
        Ok(report) => {
            if report.inserted + report.updated > 0 {
                store::data_changed();
            }
            Some(report.account_id)
        }
        Err(error) => {
            log::error!("mt5 {}: the deals could not be stored: {error}", batch.account.login);
            None
        }
    }
}

/// An error of the connection, in words for the trader; call it on the UI thread.
pub(crate) fn describe(error: &Mt5Error) -> String {
    Notice::from(error).text()
}

/// The plan prompt of a position that just opened.
fn plan_request(live: &Live, account_id: i64, position: &Position) -> PlanRequest {
    let level = |v: f64| (v > 0.0).then_some(v);
    PlanRequest {
        target: TradeKey { account_id, position_id: position.ticket, segment: 0 },
        symbol: position.symbol.clone(),
        side: position.side.side(),
        volume: Some(position.volume),
        origin: t!("mt5.position_opened", title = live.title(), ticket = position.ticket),
        seed: EntryPlan {
            entry: level(position.open_price),
            stop_loss: level(position.sl),
            take_profit: level(position.tp),
            ..EntryPlan::default()
        },
        playbook_id: None,
    }
}

/// The listener of link `id`: stores each poll's deals on the link's thread (equity at most every
/// [`EQUITY_EVERY`]) and passes what the screens show to the UI thread.
fn listener(id: u64, db: SharedDb, sender: Sender<Heard>) -> tradelens_mt5::Listener {
    let equity_written = Mutex::new(None::<Instant>);
    Arc::new(move |event: Event| {
        let heard = match event {
            Event::State(_, state) => Heard::State(id, state),
            Event::Polled { poll, first, .. } => {
                let mut batch = poll.batch();
                if let Ok(mut written) = equity_written.lock() {
                    if written.is_some_and(|at| at.elapsed() < EQUITY_EVERY) {
                        batch.account.equity = None;
                    } else {
                        *written = Some(Instant::now());
                    }
                }
                let account_id = store_poll(&db, &batch);
                Heard::Polled(Polled { link: id, account_id, info: poll.account, positions: poll.positions, first })
            }
        };
        // The app may be closing: nobody hears it then.
        drop(sender.send(heard));
    })
}

impl Mt5 {
    /// Reads the settings, looks at the machine and connects the saved accounts.
    fn load(self) {
        self.store.read(read_config, move |config| match config {
            Ok(config) => {
                let saved = config.saved.clone();
                self.state.update(|state| {
                    state.env = Some(config.env);
                    state.prompt_plans = config.prompt;
                    state.python_choice.clone_from(&config.python);
                    state.setup.demo = config.demo;
                    state.loaded = true;
                    state.accounts = saved
                        .iter()
                        .map(|saved| Live {
                            saved: true,
                            session: if saved.signed_out { Session::SignedOut } else { Session::SignedIn },
                            status: if saved.signed_out { Status::Stopped } else { Status::Preparing },
                            ..Live::new(saved.account(), saved.terminal.clone())
                        })
                        .collect();
                });
                // An account signed out of stays offered, but only a sign-in connects it again.
                let saved: Vec<Saved> = saved.into_iter().filter(|saved| !saved.signed_out).collect();
                // Looking at the machine starts programs (each Python candidate): only when an account
                // is kept, else when the connection's card is first shown ([`Mt5::look_once`]).
                if !saved.is_empty() {
                    // Python first (installed again if the app's own is gone), then the logins.
                    self.check_then(move || {
                        let accounts: Vec<AccountRef> = saved.iter().map(Saved::account).collect();
                        self.ensure_python(
                            move || self.connect_saved(saved),
                            move |why| {
                                for account in &accounts {
                                    self.set_status(account, Status::Retrying(why.clone()));
                                }
                            },
                        );
                    });
                }
            }
            Err(error) => self.state.update(|state| state.error = Some(Notice::Words(error))),
        });
    }

    /// Looks at the machine again (after the trader installed something).
    pub(crate) fn check_again(self) {
        self.check_then(|| {});
    }

    /// Looks at the machine unless it was looked at (or is being) already: the card calls it when
    /// shown, so that an app without MT5 accounts never starts Python to find out.
    pub(crate) fn look_once(self) {
        let (looked, busy, loaded) =
            self.state.with_untracked(|state| (state.setup.checked, state.busy.is_some(), state.loaded));
        if loaded && !looked && !busy {
            self.check_again();
        }
    }

    fn check_then(self, then: impl FnOnce() + 'static) {
        let (mode, python) = self.state.with_untracked(|state| {
            (if state.setup.demo { Mode::Demo } else { Mode::Terminal }, state.python_choice.clone())
        });
        let files = folder();
        self.state.update(|state| state.busy = Some(Busy::Checking));
        self.owner.run(move || {
            spawn(async move {
                let looked = blocking(move || look(mode, python.as_deref(), files.as_deref())).await;
                self.state.update(|state| {
                    match looked {
                        Ok(setup) => state.setup = setup,
                        Err(error) => {
                            state.error = Some(Notice::CheckFailed(error.to_string()));
                        }
                    }
                    state.busy = None;
                });
                then();
            });
        });
    }

    /// Connects each saved account with the password the credential store keeps for it.
    fn connect_saved(self, saved: Vec<Saved>) {
        // Signed in to for this run only: its password is in memory, not in the credential store.
        let (in_memory, saved): (Vec<_>, Vec<_>) = saved
            .into_iter()
            .partition(|saved| self.pending.with(|Pending { this_run: run, .. }| run.contains_key(&saved.account())));
        for saved in in_memory {
            let password = self.pending.with(|Pending { this_run: run, .. }| run.get(&saved.account()).cloned());
            if let Some(password) = password {
                self.start(saved.account(), saved.terminal, password, None);
            }
        }
        let Some(env) = self.state.with_untracked(|state| state.env.clone()) else { return };
        self.owner.run(move || {
            spawn(async move {
                let passwords = blocking(move || {
                    saved
                        .into_iter()
                        .map(|saved| (env.load_secret(&secret_name(&saved.account())), saved))
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default();
                for (password, saved) in passwords {
                    match password {
                        Ok(Some(password)) => {
                            self.start(saved.account(), saved.terminal, Password::new(password), None);
                        }
                        Ok(None) => self.set_status(&saved.account(), Status::Refused(Notice::NoPassword)),
                        Err(error) => self.set_status(&saved.account(), Status::Refused(Notice::Words(error))),
                    }
                }
            });
        });
    }

    fn set_status(self, account: &AccountRef, status: Status) {
        self.state.update(|state| {
            if let Some(live) = state.live_mut(account) {
                live.status = status;
            }
        });
    }

    /// Signs in to `account` with `password`, running it in a copy of the installed `terminal`.
    /// The account is kept once this login succeeds, with its password when `choice` says so.
    pub(crate) fn sign_in(self, account: AccountRef, terminal: PathBuf, password: &str, choice: PasswordChoice) {
        let refuse = |why: Notice| self.state.update(|state| state.error = Some(why));
        if !self.state.with_untracked(|state| state.loaded) {
            return refuse(Notice::NotLoaded);
        }
        if account.login.is_empty() || !account.login.chars().all(|c| c.is_ascii_digit()) {
            return refuse(Notice::LoginDigits);
        }
        // A copy made for another account is no terminal to copy: only MetaTrader itself is.
        if is_own_copy(&terminal) {
            return refuse(Notice::NoTerminal);
        }
        if account.server.is_empty() || password.is_empty() {
            return refuse(Notice::Incomplete);
        }
        if self.state.with_untracked(|state| state.live(&account).is_some_and(|live| live.starting)) {
            return refuse(Notice::AlreadyStarting);
        }
        if self.state.with_untracked(|state| state.busy.is_some()) {
            return refuse(Notice::BusyLogin);
        }
        if self.state.with_untracked(|state| !state.setup.demo && !state.setup.checked) {
            return refuse(Notice::CheckingRetry);
        }
        self.state.update(|state| {
            state.error = None;
            match state.live_mut(&account) {
                Some(live) => {
                    live.terminal.clone_from(&terminal);
                    if live.removing() {
                        live.session = Session::SignedIn;
                    }
                }
                None => state.accounts.push(Live::new(account.clone(), terminal.clone())),
            }
        });
        // Python first (installed by the app when the machine has none), then the login. What the
        // trader chose is done once it logs in: the password kept (for a new account, and as the new
        // one of an account kept), or the one kept before removed.
        let password = Password::new(password);
        let keep = Keep::of(choice, &password);
        let wanted = account.clone();
        self.ensure_python(
            move || self.start(account, terminal, password, Some(keep)),
            move |why| {
                self.state.update(|state| {
                    state.accounts.retain(|live| live.saved || live.account != wanted);
                    state.error = Some(why);
                });
            },
        );
    }

    /// Makes the account's terminal ready, then starts a new link for it once the old one (if any)
    /// has stopped: two workers never drive one portable terminal. `keep` is what to keep once this
    /// link logs in. A start while another is making the terminal ready is dropped.
    fn start(self, account: AccountRef, terminal: PathBuf, password: Password, keep: Option<Keep>) {
        if self.state.with_untracked(|state| state.live(&account).is_none_or(|live| live.starting)) {
            return;
        }
        let Some(db) = self.store.database() else {
            return self.set_status(&account, Status::Retrying(Notice::NoDatabase));
        };
        let id = self.next_link.with(|next| {
            *next += 1;
            *next - 1
        });
        let old = self.links.with(|links| links.lock().expect("lock poisoned").remove(&account));
        self.state.update(|state| {
            if let Some(live) = state.live_mut(&account) {
                live.link_id = Some(id);
                if live.signed_out() {
                    live.session = Session::SignedIn;
                }
                live.starting = true;
                live.status = Status::Preparing;
                live.seen.clear();
            }
        });
        if let Some(keep) = keep {
            self.pending.with(|Pending { by_link: pending, .. }| pending.insert(id, keep));
        }
        let setup = self.state.with_untracked(|state| state.setup.clone());
        let sender = self.heard.with(|(sender, _)| sender.clone());
        let files = folder();
        self.owner.run(move || {
            spawn(async move {
                let wanted = account.clone();
                let prepared = blocking(move || {
                    if let Some(old) = old {
                        old.stop_and_wait();
                    }
                    prepare(&setup, files.as_deref(), &wanted, &terminal, password)
                })
                .await
                .unwrap_or_else(|error| Err(Notice::PrepareStopped(error.to_string())));
                // The trader may have forgotten the account, signed out of it, or started it again,
                // meanwhile.
                let (current, forgotten) = self.state.with_untracked(|state| {
                    (state.of_link(id).is_some_and(Live::is_signed_in), state.live(&account).is_none())
                });
                if !current {
                    self.pending.with(|Pending { by_link: pending, .. }| pending.remove(&id));
                    self.state.update(|state| {
                        if let Some(live) = state.of_link_mut(id) {
                            live.starting = false;
                        }
                    });
                    // `forget` leaves a terminal being made ready alone: the copy just made goes now.
                    if forgotten {
                        self.remove_copy(&account, None);
                    }
                    return;
                }
                match prepared {
                    Ok(prepared) => {
                        let link = Link::start(
                            prepared.login,
                            prepared.open,
                            LinkSettings::default(),
                            listener(id, db, sender),
                        );
                        self.links.with(|links| links.lock().expect("lock poisoned").insert(account, Arc::new(link)));
                        self.state.update(|state| {
                            if let Some(live) = state.of_link_mut(id) {
                                live.starting = false;
                            }
                        });
                    }
                    Err(why) => {
                        self.pending.with(|Pending { by_link: pending, .. }| pending.remove(&id));
                        // A new sign-in that cannot start is not listed: the form says why.
                        self.state.update(|state| {
                            state.accounts.retain(|live| live.saved || live.link_id != Some(id));
                            if let Some(live) = state.of_link_mut(id) {
                                live.starting = false;
                                live.status = Status::Retrying(why.clone());
                            }
                            state.error = Some(why);
                        });
                    }
                }
            });
        });
    }

    fn stop_link(self, account: &AccountRef) {
        let link = self.links.with(|links| links.lock().expect("lock poisoned").remove(account));
        if let Some(link) = link {
            link.stop();
        }
    }

    fn link(self, account: &AccountRef) -> Option<Arc<Link>> {
        self.links.with(|links| links.lock().expect("lock poisoned").get(account).cloned())
    }

    /// Logs in again every kept account that is not being started, so that each new link reads the
    /// account's whole history into the database (after a restore replaced it).
    fn read_everything_again(self) {
        let kept: Vec<Saved> = self.state.with_untracked(|state| {
            state
                .accounts
                .iter()
                .filter(|live| live.saved && !live.starting && live.is_signed_in())
                .map(Saved::of)
                .collect()
        });
        if !kept.is_empty() {
            log::info!("mt5: the database was replaced, {} account(s) read again", kept.len());
            self.connect_saved(kept);
        }
    }

    /// Logs in to `account` again with the password kept for it.
    pub(crate) fn reconnect(self, account: &AccountRef) {
        let saved = self.state.with_untracked(|state| state.live(account).map(Saved::of));
        if let Some(saved) = saved {
            self.connect_saved(vec![saved]);
        }
    }

    /// Forgets `account` (the ✕ of its row in the Terminal MT5 select): stops it, removes it from the
    /// settings and its password from the credential store; its portable terminal is removed once
    /// the link has stopped.
    pub(crate) fn forget(self, account: &AccountRef) {
        let (signed_out, starting) = self.state.with_untracked(|state| {
            state.live(account).map_or((false, false), |live| (live.signed_out(), live.starting))
        });
        // The link of an account signed out of is stopping already: nothing waits for it to say so.
        let running = !signed_out && self.link(account).is_some();
        self.pending.with(|Pending { this_run: run, .. }| run.remove(account));
        self.state.update(|state| {
            if let Some(live) = state.live_mut(account) {
                live.session = Session::Removing;
            }
            if !running {
                state.accounts.retain(|live| live.account != *account);
            }
        });
        if running {
            self.stop_link(account);
        } else {
            let stopping = self.links.with(|links| links.lock().expect("lock poisoned").remove(account));
            // A terminal still being made ready is removed by `start` once it is ready.
            if !starting {
                self.remove_copy(account, stopping);
            }
        }
        let wanted = account.clone();
        let env = self.state.with_untracked(|state| state.env.clone());
        self.write.run(
            move |db: &mut Db| {
                if let Err(error) = change_saved(db, |saved| saved.retain(|kept| kept.account() != wanted))? {
                    return Ok(Err(error));
                }
                Ok(env.map_or(Ok(()), |env| env.clear_secret(&secret_name(&wanted)).map_err(Notice::Words)))
            },
            move |result| {
                if let Err(error) = result.map_err(Notice::Words).and_then(|cleared| cleared) {
                    self.state.update(|state| state.error = Some(error));
                }
            },
        );
    }

    /// Signs out of `account` ("Đăng xuất"): stops its link and takes its card off, but keeps the
    /// account and the password kept for it, so that the Terminal MT5 select still offers it and
    /// choosing it fills the sign-in form again; it no longer connects by itself at the next start.
    /// An account not kept yet (its first login has not succeeded) is forgotten instead.
    pub(crate) fn sign_out(self, account: &AccountRef) {
        let Some(link_id) = self.state.with_untracked(|state| {
            state.live(account).filter(|live| live.saved && !live.removing()).map(|live| live.link_id)
        }) else {
            return self.forget(account);
        };
        // A late login of the link signed out of keeps nothing.
        if let Some(id) = link_id {
            self.pending.with(|Pending { by_link: pending, .. }| pending.remove(&id));
        }
        self.state.update(|state| {
            if let Some(live) = state.live_mut(account) {
                live.session = Session::SignedOut;
                live.status = Status::Stopped;
                live.positions.clear();
            }
        });
        // Stopped but left in place: a sign-in again waits for it to end (`start`).
        if let Some(link) = self.link(account) {
            link.stop();
        }
        let wanted = account.clone();
        self.write.run(
            move |db: &mut Db| {
                change_saved(db, |saved| {
                    for kept in saved.iter_mut().filter(|kept| kept.account() == wanted) {
                        kept.signed_out = true;
                    }
                })
            },
            move |result| {
                if let Err(error) = result.map_err(Notice::Words).and_then(|changed| changed) {
                    self.state.update(|state| state.error = Some(error));
                }
            },
        );
    }

    /// The password kept for `account`: the one typed for this run (the credential store holds none
    /// then), else the credential store's. `done` is told on the UI thread, `None` when neither holds
    /// one; a credential store that cannot be read says why on the form.
    pub(crate) fn kept_password(self, account: &AccountRef, done: impl FnOnce(Option<KeptPassword>) + 'static) {
        let this_run = self.pending.with(|Pending { this_run: run, .. }| run.get(account).cloned());
        if let Some(password) = this_run {
            return done(Some(KeptPassword { password, choice: PasswordChoice::ThisRunOnly }));
        }
        let Some(env) = self.state.with_untracked(|state| state.env.clone()) else { return done(None) };
        let name = secret_name(account);
        self.owner.run(move || {
            spawn(async move {
                let loaded = blocking(move || env.load_secret(&name)).await;
                let found = match loaded.map_err(|error| error.to_string()).and_then(|loaded| loaded) {
                    Ok(found) => found,
                    Err(error) => {
                        self.state.update(|state| state.error = Some(Notice::Words(error)));
                        None
                    }
                };
                done(found.map(|password| KeptPassword {
                    password: Password::new(password),
                    choice: PasswordChoice::Remember,
                }));
            });
        });
    }

    /// Keeps `account` in the settings after a login, and its password in the credential store, or
    /// none there when the trader chose not to keep it.
    fn keep(self, account: &AccountRef, keep: Keep) {
        let Some(live) = self.state.with_untracked(|state| state.live(account).cloned()) else { return };
        let Some(env) = self.state.with_untracked(|state| state.env.clone()) else { return };
        let kept = Saved::of(&live);
        let wanted = account.clone();
        self.write.run(
            move |db: &mut Db| {
                let account = kept.account();
                if let Err(error) = change_saved(db, |saved| {
                    saved.retain(|other| other.account() != account);
                    saved.push(kept);
                })? {
                    return Ok(Err(error));
                }
                let name = secret_name(&wanted);
                let stored = match keep {
                    Keep::WithPassword(password) => env.save_secret(&name, password.expose()),
                    Keep::ForThisRun(_) => env.clear_secret(&name),
                };
                Ok(stored.map_err(Notice::Words))
            },
            move |result| {
                if let Err(error) = result.map_err(Notice::Words).and_then(|saved| saved) {
                    self.state.update(|state| state.error = Some(Notice::KeepFailed(Box::new(error))));
                }
            },
        );
    }

    /// Takes what the links' threads said and shows it.
    fn drain(self) {
        let heard: Vec<Heard> = self.heard.with(|(_, receiver)| receiver.try_iter().collect());
        for heard in heard {
            match heard {
                Heard::State(id, state) => self.on_state(id, state),
                Heard::Polled(polled) => self.on_poll(polled),
            }
        }
    }

    /// What link `id` says of itself; nothing when it is not the account's current link.
    fn on_state(self, id: u64, state: LinkState) {
        let Some(live) = self.state.with_untracked(|s| s.of_link(id).cloned()) else { return };
        // A link signed out of only has its end left to say.
        if live.signed_out() && !matches!(state, LinkState::Stopped) {
            return;
        }
        let account = &live.account;
        let set = |status: Status| {
            self.state.update(|s| {
                if let Some(live) = s.of_link_mut(id) {
                    live.status = status;
                }
            });
        };
        match state {
            LinkState::Connecting => set(Status::Connecting),
            LinkState::Connected(info) => {
                let keep = self.pending.with(|Pending { by_link: pending, .. }| pending.remove(&id));
                self.state.update(|s| {
                    if let Some(live) = s.of_link_mut(id) {
                        live.status = Status::Connected;
                        live.info = Some(info);
                        live.saved |= keep.is_some();
                    }
                });
                if let Some(keep) = keep {
                    self.pending.with(|Pending { this_run: run, .. }| match &keep {
                        Keep::ForThisRun(password) => run.insert(account.clone(), password.clone()),
                        Keep::WithPassword(_) => run.remove(account),
                    });
                    self.keep(account, keep);
                }
            }
            LinkState::Retrying(error) => set(Status::Retrying(Notice::from(&error))),
            LinkState::Refused(error) => {
                let keep = self.pending.with(|Pending { by_link: pending, .. }| pending.remove(&id));
                if live.saved {
                    self.pending.with(|Pending { this_run: run, .. }| run.remove(account));
                    if matches!(keep, Some(Keep::ForThisRun(_))) {
                        // Signing in again with "Lưu mật khẩu" unticked: none stays kept, even refused.
                        self.forget_password(account);
                    }
                    // An account kept before stays listed (with the password it had, unless the
                    // trader chose not to keep it), saying why.
                    set(Status::Refused(Notice::from(&error)));
                    self.state.update(|s| s.error = Some(Notice::from(&error)));
                } else {
                    // A first sign-in that failed: nothing is kept, the form says why.
                    self.stop_link(account);
                    self.state.update(|s| {
                        s.accounts.retain(|live| live.link_id != Some(id));
                        s.error = Some(Notice::from(&error));
                    });
                }
            }
            LinkState::Stopped => {
                if live.removing() {
                    self.state.update(|s| s.accounts.retain(|live| live.link_id != Some(id)));
                    self.remove_copy(account, None);
                } else {
                    set(Status::Stopped);
                }
            }
        }
    }

    /// Removes the password kept for `account` from the credential store: the trader chose not to
    /// keep it, even though this login was refused.
    fn forget_password(self, account: &AccountRef) {
        let Some(env) = self.state.with_untracked(|state| state.env.clone()) else { return };
        let name = secret_name(account);
        self.owner.run(move || {
            spawn(async move {
                let cleared = blocking(move || env.clear_secret(&name)).await;
                if let Some(error) = cleared.map_or_else(|error| Some(error.to_string()), Result::err) {
                    self.state.update(|state| state.error = Some(Notice::Words(error)));
                }
            });
        });
    }

    /// Removes the portable terminal of `account`, once `stopping` (a link stopped already, whose
    /// end nobody waits for otherwise) has ended.
    fn remove_copy(self, account: &AccountRef, stopping: Option<Arc<Link>>) {
        let Some(folder) = folder() else { return };
        let account = account.clone();
        self.owner.run(move || {
            spawn(async move {
                let removed = blocking(move || {
                    if let Some(link) = stopping {
                        link.stop_and_wait();
                    }
                    remove_copy_retrying(&folder.join(COPIES_DIR), &account)
                })
                .await;
                if let Ok(Err(error)) = removed {
                    log::warn!("mt5: the portable terminal could not be removed: {error}");
                }
            });
        });
    }

    /// What a poll of link `id` read; a position the link has not seen before puts the plan prompt
    /// on screen, unless it was already open when the link logged in.
    fn on_poll(self, polled: Polled) {
        let Polled { link, account_id, info, positions, first } = polled;
        let Some(live) = self.state.with_untracked(|s| s.of_link(link).cloned()) else { return };
        if live.removing() || live.signed_out() {
            return;
        }
        let opened: Vec<Position> = if first {
            Vec::new()
        } else {
            positions.iter().filter(|p| !live.seen.contains(&p.ticket)).cloned().collect()
        };
        let now = chrono::Utc::now().timestamp_millis();
        self.state.update(|s| {
            if let Some(live) = s.of_link_mut(link) {
                live.seen.extend(positions.iter().map(|p| p.ticket));
                live.info = Some(info);
                live.positions = positions;
                live.polled_at = Some(now);
                if account_id.is_some() {
                    live.account_id = account_id;
                }
            }
        });
        let prompt = self.state.with_untracked(|s| s.prompt_plans);
        if let (true, Some(account_id)) = (prompt, account_id.or(live.account_id)) {
            for position in &opened {
                entry_plan::enqueue(plan_request(&live, account_id, position));
            }
        }
    }

    /// Turns the plan prompt for new positions on or off, and keeps the choice.
    pub(crate) fn set_prompt_plans(self, prompt: PlanPrompt) {
        self.state.update(|state| state.prompt_plans = prompt == PlanPrompt::Ask);
        self.write.run(
            move |db: &mut Db| db.set_setting(PROMPT_SETTING, if prompt == PlanPrompt::Ask { "1" } else { "0" }),
            move |result| {
                if let Err(error) = result {
                    self.state.update(|state| state.error = Some(Notice::Words(error)));
                }
            },
        );
    }

    /// Makes Python ready: the button "Cài Python tự động" (or "Cài gói `MetaTrader5`").
    pub(crate) fn install_python(self) {
        self.state.update(|state| state.error = None);
        self.ensure_python(|| {}, move |why| self.state.update(|state| state.error = Some(why)));
    }

    /// Installs MetaTrader 5 with MetaQuotes' installer: the button "Cài MetaTrader 5 tự động".
    /// Downloads the installer into the connection's folder, runs it, copies what it installed into
    /// the connection's folder and removes MetaQuotes' copy (Windows asks the trader to allow both),
    /// then takes the app's copy, so that the form can sign in at once. Nothing is
    /// done in the demo, when a terminal was found already, or while something else installs. The
    /// connection is marked busy before this returns, so a second press while it runs is refused.
    pub(crate) fn install_terminal(self) {
        if !self.state.with_untracked(|state| state.setup.needs_terminal()) {
            return;
        }
        if self.state.with_untracked(|state| state.busy.is_some()) {
            return self.state.update(|state| state.error = Some(Notice::BusyRetry));
        }
        let Some(files) = folder() else {
            return self.state.update(|state| state.error = Some(Notice::NoInstallerFolder));
        };
        let downloads = files.join("installer");
        let TerminalSetup { download, run } = self.terminal_setup.with(|setup| setup.clone());
        let state = self.state;
        let busy = move |what: Busy| state.update(|s| s.busy = Some(what));
        state.update(|s| s.error = None);
        busy(Busy::DownloadingInstaller(installer::INSTALLER_SIZE));
        self.owner.run(move || {
            spawn(async move {
                fn stopped<T>(error: &dyn std::fmt::Display) -> Result<T, Mt5Error> {
                    Err(Mt5Error::Setup(t!("mt5.notice.install_stopped", error = error.to_string())))
                }
                let downloaded = blocking(move || download(&downloads)).await.unwrap_or_else(|e| stopped(&e));
                let installed = match downloaded {
                    Ok(installer) => {
                        busy(Busy::InstallingTerminal);
                        blocking(move || run(&installer, &files)).await.unwrap_or_else(|e| stopped(&e))
                    }
                    Err(error) => Err(error),
                };
                state.update(|s| {
                    s.busy = None;
                    // A press refused while installing said so meanwhile: the outcome replaces it.
                    s.error = take_installed(&mut s.setup, installed);
                });
            });
        });
    }

    /// Makes Python ready for the connection, then runs `then`: on a machine without Python the app
    /// installs its own ([`runtime`]), and its own gets the pinned packages; a Python of the machine
    /// without the package gets it for the user. `failed` hears why it could not.
    /// Nothing is installed in the demo or when Python is ready already. The connection is marked
    /// busy before this returns, so a second press while it runs is refused.
    fn ensure_python(self, then: impl FnOnce() + 'static, failed: impl FnOnce(Notice) + 'static) {
        let setup = self.state.with_untracked(|state| state.setup.clone());
        if !setup.needs_python() {
            return then();
        }
        if self.state.with_untracked(|state| state.busy.is_some()) {
            return failed(Notice::Installing);
        }
        let Some(files) = folder() else {
            return failed(Notice::NoPythonFolder);
        };
        let root = runtime_in(&files);
        let plan = match setup.python {
            Some(python) if !runtime::is_private(&python, &root) => Plan::Package(python),
            _ => Plan::Private,
        };
        let source = runtime::Source::official();
        let state = self.state;
        let busy = move |what: Busy| state.update(|s| s.busy = Some(what));
        busy(match &plan {
            Plan::Package(_) => Busy::InstallingPackage,
            Plan::Private => Busy::DownloadingPython(source.python.size),
        });
        let choice = self.state.with_untracked(|state| state.python_choice.clone());
        self.owner.run(move || {
            spawn(async move {
                let stopped = |error: &dyn std::fmt::Display| {
                    Err(Mt5Error::Setup(t!("mt5.notice.install_stopped", error = error.to_string())))
                };
                let installed = match plan {
                    Plan::Package(python) => {
                        blocking(move || python::install_package(&python)).await.unwrap_or_else(|e| stopped(&e))
                    }
                    Plan::Private => {
                        let (python_root, python_source) = (root.clone(), source.clone());
                        let python = blocking(move || runtime::install_python(&python_root, &python_source).map(drop))
                            .await
                            .unwrap_or_else(|e| stopped(&e));
                        match python {
                            Ok(()) => {
                                busy(Busy::InstallingPrivatePackage);
                                blocking(move || runtime::install_packages(&root, &source))
                                    .await
                                    .unwrap_or_else(|e| stopped(&e))
                            }
                            Err(error) => Err(error),
                        }
                    }
                };
                busy(Busy::CheckingAgain);
                // A look that could not run is not taken for a machine ready to connect.
                let looked = blocking(move || look(Mode::Terminal, choice.as_deref(), Some(&files))).await.ok();
                let ready = looked.as_ref().is_some_and(|setup| setup.checked && !setup.needs_python());
                self.state.update(|state| {
                    if let Some(setup) = looked {
                        state.setup = setup;
                    }
                    state.busy = None;
                });
                match (installed, ready) {
                    (_, true) => then(),
                    (Err(error), false) => failed(Notice::from(&error)),
                    (Ok(()), false) => failed(Notice::Unusable),
                }
            });
        });
    }

    /// Closes `volume` lots of position `ticket` of `account` (all of it when `None`); `done` hears
    /// how it went, in words.
    pub(crate) fn close(
        self,
        account: &AccountRef,
        ticket: i64,
        volume: Option<f64>,
        done: impl FnOnce(Result<(), String>) + 'static,
    ) {
        self.order(account, move |link| link.close(ticket, volume), done);
    }

    /// Puts `levels` on position `ticket` of `account`.
    pub(crate) fn modify(
        self,
        account: &AccountRef,
        ticket: i64,
        levels: Levels,
        done: impl FnOnce(Result<(), String>) + 'static,
    ) {
        self.order(account, move |link| link.modify(ticket, levels), done);
    }

    fn order(
        self,
        account: &AccountRef,
        ask: impl FnOnce(&Link) -> Result<(), Mt5Error> + Send + 'static,
        done: impl FnOnce(Result<(), String>) + 'static,
    ) {
        let connected =
            self.state.with_untracked(|state| state.live(account).is_some_and(|l| l.status == Status::Connected));
        let link = self.link(account).filter(|_| connected);
        let Some(link) = link else {
            return done(Err(t!("mt5.notice.not_connected")));
        };
        self.owner.run(move || {
            spawn(async move {
                let result = blocking(move || ask(&link)).await.unwrap_or_else(|error| {
                    Err(Mt5Error::Uncertain(t!("mt5.notice.order_stopped", error = error.to_string())))
                });
                done(result.map_err(|error| describe(&error)));
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_made_for_an_account_is_told_apart_from_a_terminal() {
        let files = Path::new(r"C:\Users\T\AppData\Roaming\vn.dat.tradelens\mt5");
        let copy =
            Path::new("c:/users/t/appdata/roaming/vn.dat.tradelens/mt5/terminals/434572098@exness/terminal64.exe");
        assert!(is_copy_in(copy, files), "the app's copy, whatever the case or the slashes");
        assert!(!is_copy_in(Path::new(r"C:\Program Files\MetaTrader 5\terminal64.exe"), files));
        assert!(!is_copy_in(&files.join("metatrader").join("terminal64.exe"), files), "the app's own MetaTrader");
        assert!(!is_copy_in(Path::new(r"C:\Users\T\AppData\Roaming\vn.dat.tradelens\mt5\terminals-old\x.exe"), files));
    }

    #[test]
    fn copies_found_through_metaquotes_are_not_offered_as_terminals() {
        let files = Path::new(r"C:\Users\T\AppData\Roaming\vn.dat.tradelens\mt5");
        let own = Install {
            terminal: files.join("metatrader").join("terminal64.exe"),
            name: "MetaTrader 5 (TradeLens)".into(),
        };
        let broker = Install::at(PathBuf::from(r"C:\Program Files\ICMarkets - MetaTrader 5\terminal64.exe"));
        // What the `origin.txt` of MetaQuotes' data folders named on the trader's machine: one copy
        // in its own case, the other in lower case from a start that lowered its path.
        let found = vec![
            broker.clone(),
            Install::at(files.join(r"terminals\434572089@Exness-MT5Trial7\terminal64.exe")),
            Install::at(PathBuf::from(
                r"c:\users\t\appdata\roaming\vn.dat.tradelens\mt5\terminals\434572098@exness-mt5trial7\terminal64.exe",
            )),
        ];
        assert_eq!(machine_installs(Some(own.clone()), found.clone(), Some(files)), vec![own, broker.clone()]);
        assert_eq!(machine_installs(None, found.clone(), None), found, "data in memory: no copies to know");
        assert_eq!(machine_installs(None, vec![broker.clone()], Some(files)), vec![broker]);
    }

    #[test]
    fn every_account_kept_is_offered_once_with_its_server_as_stored() {
        let files = Path::new(r"C:\data\mt5");
        let kept = |login: &str, server: &str| Live {
            saved: true,
            ..Live::new(AccountRef::new(login, server), PathBuf::from(r"C:\MT5\terminal64.exe"))
        };
        let state = State {
            accounts: vec![
                kept("434572089", "Exness-MT5Trial7"),
                // Signed in just now with the password kept.
                kept("434572098", "Exness-MT5Trial7"),
                // The same copy on Windows: offered once.
                kept("434572098", "exness-mt5trial7"),
                // Still signing in for the first time: not kept yet.
                Live::new(AccountRef::new("555", "Demo"), PathBuf::from(r"C:\MT5\terminal64.exe")),
                Live { session: Session::Removing, ..kept("777", "Demo") },
            ],
            ..State::default()
        };
        let offered: Vec<(String, PathBuf)> =
            kept_copies(&state, files).into_iter().map(|(account, copy)| (account.to_string(), copy)).collect();
        // Joined segment by segment, as the copies are: a `\` in one segment is no separator off Windows.
        let copy = |name: &str| files.join("terminals").join(name).join("terminal64.exe");
        assert_eq!(
            offered,
            vec![
                ("434572089@Exness-MT5Trial7".to_owned(), copy("434572089@Exness-MT5Trial7")),
                ("434572098@Exness-MT5Trial7".to_owned(), copy("434572098@Exness-MT5Trial7")),
            ]
        );
        assert!(offered.iter().all(|(_, copy)| is_copy_in(copy, files)), "each one is a copy, never a source");
    }

    #[test]
    fn an_account_signed_out_of_stays_offered_without_a_card() {
        let files = Path::new("/data/mt5");
        let account = |login: &str, session: Session| Live {
            saved: true,
            session,
            ..Live::new(AccountRef::new(login, "Demo"), PathBuf::from("/MT5/terminal64.exe"))
        };
        let state = State {
            accounts: vec![account("1", Session::SignedIn), account("2", Session::SignedOut)],
            ..State::default()
        };
        let offered: Vec<String> = kept_copies(&state, files).iter().map(|(account, _)| account.to_string()).collect();
        assert_eq!(offered, ["1@Demo", "2@Demo"], "signing out keeps the account in the select");
        let cards: Vec<&str> = state.signed_in().map(|live| live.account.login.as_str()).collect();
        assert_eq!(cards, ["1"], "only the account signed in to has a card");

        // What the setting keeps: written before this flag, an account reads back as signed in to.
        let old: Vec<Saved> =
            serde_json::from_str(r#"[{"login":"1","server":"Demo","terminal":"/MT5/terminal64.exe"}]"#)
                .expect("an older setting reads");
        assert!(!old[0].signed_out, "an older setting's account connects at the start");
    }

    #[test]
    fn what_is_missing_is_said_in_order() {
        let mut setup = Setup { checked: true, ..Setup::default() };
        if cfg!(windows) {
            assert_eq!(setup.missing(), Some(Notice::NoPython));
            assert!(setup.needs_python(), "without Python the app installs its own");
            setup.python =
                Some(Python { program: "python".into(), args: Vec::new(), version: "3.12".into(), has_package: false });
            assert!(matches!(setup.missing(), Some(Notice::NoPackage(version)) if version == "3.12"));
            assert!(setup.needs_python(), "a Python without the package gets it");
            setup.python.as_mut().expect("set above").has_package = true;
            assert_eq!(setup.missing(), None);
            assert!(!setup.needs_python());
        } else {
            assert_eq!(setup.missing(), Some(Notice::NotWindows));
        }
        assert_eq!(Setup { demo: true, ..Setup::default() }.missing(), None, "the demo needs nothing");
    }

    #[test]
    fn a_mac_is_told_the_connection_is_not_supported_and_what_to_use_instead() {
        let say = |lang| crate::i18n::with_text(lang, || Notice::NotWindows.text());
        let (vi, en) = (say(crate::i18n::Lang::Vi), say(crate::i18n::Lang::En));
        if cfg!(target_os = "macos") {
            assert!(vi.contains("không hỗ trợ trên macOS") && vi.contains("Import báo cáo MT5"), "{vi}");
            assert!(en.contains("not supported on macOS") && en.contains("Import MT5 report"), "{en}");
        } else {
            assert!(vi.contains("chỉ chạy trên Windows"), "{vi}");
            assert!(en.contains("only runs on Windows"), "{en}");
        }
    }

    #[test]
    fn what_the_connection_says_follows_the_language() {
        let say = |lang| {
            crate::i18n::with_text(lang, || {
                [
                    Notice::NoPassword.text(),
                    Notice::LoginRefused("bad password".into()).text(),
                    Notice::KeepFailed(Box::new(Notice::Words("disk full".into()))).text(),
                    Busy::DownloadingPython(12_600_000).text(),
                ]
            })
        };
        assert_eq!(
            say(crate::i18n::Lang::Vi),
            [
                "Mật khẩu của tài khoản này không được lưu: hãy đăng nhập lại.",
                "MT5 từ chối đăng nhập: bad password",
                "Không lưu được tài khoản MT5: disk full",
                "Đang tải Python cho TradeLens (12,6 MB)…",
            ]
        );
        assert_eq!(
            say(crate::i18n::Lang::En),
            [
                "This account's password is not saved: sign in again.",
                "MT5 refused the login: bad password",
                "Could not save the MT5 account: disk full",
                "Downloading Python for TradeLens (12.6 MB)…",
            ]
        );
    }

    #[test]
    fn metatrader_is_offered_only_when_no_terminal_was_found() {
        let mut setup = Setup { checked: true, ..Setup::default() };
        assert_eq!(setup.needs_terminal(), cfg!(windows), "a machine looked at without a terminal, on Windows");
        setup.installs = vec![Install::at(PathBuf::from("C:/MT5/terminal64.exe"))];
        assert!(!setup.needs_terminal(), "a terminal found is enough");
        assert!(!Setup { checked: true, demo: true, ..Setup::default() }.needs_terminal(), "the demo needs none");
        assert!(!Setup::default().needs_terminal(), "not before the machine is looked at");
    }

    #[test]
    fn what_the_installer_left_is_taken_or_said() {
        let picked = Install::at(PathBuf::from("D:/Broker MT5/terminal64.exe"));
        let mut setup = Setup { checked: true, installs: vec![picked.clone()], ..Setup::default() };
        let own = Install {
            terminal: "C:/data/mt5/metatrader/terminal64.exe".into(),
            name: "MetaTrader 5 (TradeLens)".into(),
        };
        let installed = installer::Installed { install: own.clone(), left_behind: None };
        assert_eq!(take_installed(&mut setup, Ok(installed.clone())), None, "nothing to say");
        assert_eq!(setup.installs, vec![own.clone(), picked.clone()], "the app's copy comes first");
        let left =
            installer::Installed { left_behind: Some("bản trong Program Files còn đó".into()), ..installed };
        assert_eq!(take_installed(&mut setup, Ok(left)), Some(Notice::Words("bản trong Program Files còn đó".into())));
        assert_eq!(setup.installs, vec![own.clone(), picked.clone()], "taken once");
        let refused = take_installed(&mut setup, Err(Mt5Error::Setup("Trình cài đã dừng".to_owned())));
        assert_eq!(refused, Some(Notice::Words("Trình cài đã dừng".into())));
        assert_eq!(setup.installs, vec![own, picked], "a failure keeps what was found");
    }

    /// `install_terminal` on the real engine, with steps that touch neither the network nor the
    /// machine: each waits until the test lets it go, so the busy lines can be read in turn.
    #[cfg(windows)]
    mod installing_metatrader {
        use std::{
            sync::atomic::{AtomicU8, Ordering},
            time::Duration,
        };

        use nsh_core::Size;
        use nsh_engine::{EngineConfig, Root};
        use nsh_testing::Headless;

        use super::*;
        use crate::ui::controls::{Variant, action, provide_root_owner};

        const WAIT: Duration = Duration::from_secs(30);

        /// How far the gated steps may go: 1 lets the download end, 2 the install.
        static ALLOWED: AtomicU8 = AtomicU8::new(0);

        fn wait_for_step(step: u8) {
            for _ in 0..6000 {
                if ALLOWED.load(Ordering::SeqCst) >= step {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn terminal() -> Install {
            Install::at(PathBuf::from(r"C:\Program Files\MetaTrader 5\terminal64.exe"))
        }

        /// The connection's state in words, and the button.
        fn shown(mt5: Mt5) -> impl IntoElement {
            mt5.state.update(|state| {
                state.setup = Setup {
                    checked: true,
                    python: Some(Python {
                        program: "python".into(),
                        args: Vec::new(),
                        version: "3.14".into(),
                        has_package: true,
                    }),
                    ..Setup::default()
                };
            });
            view()
                .gap_2()
                .child(text(move || {
                    mt5.state.with(|state| {
                        let installs: Vec<&str> = state.setup.installs.iter().map(|i| i.name.as_str()).collect();
                        format!(
                            "busy: {} | error: {} | installs: {}",
                            state.busy.as_ref().map_or_else(|| "-".to_owned(), Busy::text),
                            state.error.as_ref().map_or_else(|| "-".to_owned(), Notice::text),
                            installs.join(",")
                        )
                    })
                }))
                .child(action("Cài MT5", Variant::Primary, move || mt5.install_terminal()))
        }

        #[component]
        fn Installs() -> impl IntoElement {
            crate::ui::theme::install();
            crate::i18n::install();
            store::provide();
            provide_root_owner();
            provide_with(TerminalSetup {
                download: Arc::new(|folder| {
                    wait_for_step(1);
                    Ok(folder.join("mt5setup.exe"))
                }),
                run: Arc::new(|installer, files| {
                    assert!(installer.ends_with("mt5\\installer\\mt5setup.exe"), "{}", installer.display());
                    assert!(files.ends_with("mt5"), "{}", files.display());
                    wait_for_step(2);
                    Ok(installer::Installed { install: terminal(), left_behind: None })
                }),
            });
            let mt5 = mt5();
            crate::i18n::translated(move || shown(mt5))
        }

        #[component]
        fn Refused() -> impl IntoElement {
            crate::ui::theme::install();
            crate::i18n::install();
            store::provide();
            provide_root_owner();
            provide_with(TerminalSetup {
                download: Arc::new(|folder| Ok(folder.join("mt5setup.exe"))),
                run: Arc::new(|_, _| {
                    Err(Mt5Error::Setup("Trình cài MetaTrader 5 đã dừng mà chưa cài xong".to_owned()))
                }),
            });
            let mt5 = mt5();
            crate::i18n::translated(move || shown(mt5))
        }

        fn start(root: Root) -> (tempfile::TempDir, Headless) {
            let dir = tempfile::tempdir().expect("a temp dir");
            let config = EngineConfig {
                viewport: Size::new(px(900.0), px(400.0)),
                data_dir: Some(dir.path().to_path_buf()),
                ..EngineConfig::new(root)
            };
            (dir, Headless::start(config).expect("the engine starts"))
        }

        #[test]
        fn the_card_says_each_step_then_takes_the_terminal_installed() {
            let (_dir, mut app) = start(Root::of::<Installs>());
            app.wait_for_within("text:/installs: $/", WAIT).expect("no terminal at first");
            app.press("role:button[Cài MT5]").expect("the install button");
            app.wait_for_within("text:/busy: Đang tải trình cài MetaTrader 5/", WAIT).expect("the download is said");
            app.press("role:button[Cài MT5]").expect("the button is pressed again");
            app.wait_for_within("text:/error: TradeLens đang cài đặt/", WAIT).expect("a second press is refused");
            ALLOWED.store(1, Ordering::SeqCst);
            app.wait_for_within(
                "text:/busy: Đang cài MetaTrader 5 rồi chép vào thư mục của TradeLens: Windows sẽ hỏi hai lần/",
                WAIT,
            )
            .expect("the install is said, with what Windows will ask");
            ALLOWED.store(2, Ordering::SeqCst);
            app.wait_for_within("text:busy: - | error: - | installs: MetaTrader 5", WAIT)
                .expect("the terminal installed is taken, nothing is busy and the refusal is gone");
            app.press("role:button[Cài MT5]").expect("the button once installed");
            app.wait_for_within("text:/installs: MetaTrader 5$/", WAIT).expect("nothing more is done");
            assert!(!app.screen().shows("busy: Đang"), "a terminal found is not installed again");
        }

        #[test]
        fn an_install_that_failed_says_why_and_leaves_the_button() {
            let (_dir, mut app) = start(Root::of::<Refused>());
            app.wait_for_within("text:/installs: $/", WAIT).expect("no terminal at first");
            app.press("role:button[Cài MT5]").expect("the install button");
            app.wait_for_within("text:/busy: - \\| error: Trình cài MetaTrader 5 đã dừng/", WAIT)
                .expect("the failure is said once nothing is busy");
            assert!(!app.screen().shows("installs: MetaTrader"), "nothing was taken");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_copy_held_for_a_moment_is_removed_once_it_is_let_go() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = tempfile::tempdir().expect("a temp dir");
        let account = AccountRef::new("52012345", "Demo");
        let copy = install::copy_folder(dir.path(), &account);
        // A file of the copy that is no program: a `terminal64.exe` written by a test is what an
        // antivirus scans and holds for longer than any test waits (lesson 5.1).
        let file = copy.join("config").join("servers.dat");
        std::fs::create_dir_all(copy.join("config")).expect("the copy's folders are made");
        std::fs::write(&file, b"servers").expect("the copy's file is written");
        // Opened without sharing, as an antivirus scanning it or a terminal still exiting holds it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).expect("the file is held");
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(1));
            drop(held);
        });
        remove_copy_retrying(dir.path(), &account).expect("the copy is removed once it is let go");
        release.join().expect("the holder ends");
        assert!(!copy.exists(), "the copy is gone");
    }

    /// `forget` on the real engine, in the demo, pressed while the account's terminal is still
    /// being made ready.
    mod forgetting_while_starting {
        use nsh_core::Size;
        use nsh_engine::{EngineConfig, Root};
        use nsh_testing::Headless;

        use super::*;
        use crate::ui::controls::{Variant, action, provide_root_owner};

        const WAIT: Duration = Duration::from_secs(30);

        fn account() -> AccountRef {
            AccountRef::new("52012345", "Thử-Quên-Khi-Đang-Chuẩn-Bị")
        }

        /// The connection's state in words, and a button that signs in then forgets at once, while
        /// the terminal is being made ready.
        #[component]
        fn ForgetWhileStarting() -> impl IntoElement {
            crate::ui::theme::install();
            crate::i18n::install();
            store::provide();
            provide_root_owner();
            provide();
            let mt5 = mt5();
            // Whether the account was still being made ready when it was forgotten (a panic in the
            // press would be swallowed by the engine: the test reads this instead).
            let starting = signal(None::<bool>);
            crate::i18n::translated(move || {
                view()
                    .gap_2()
                    .child(text(move || {
                        mt5.state.with(|state| {
                            format!(
                                "loaded: {} | demo: {} | accounts: {} | starting when forgotten: {:?}",
                                state.loaded,
                                state.setup.demo,
                                state.accounts.len(),
                                starting.get()
                            )
                        })
                    }))
                    .child(action("Đăng nhập rồi quên", Variant::Primary, move || {
                        let account = account();
                        let terminal = PathBuf::from("terminal64.exe");
                        mt5.sign_in(account.clone(), terminal, "mật-khẩu", PasswordChoice::ThisRunOnly);
                        starting.set(Some(
                            mt5.state.with_untracked(|state| state.live(&account).is_some_and(|live| live.starting)),
                        ));
                        mt5.forget(&account);
                    }))
            })
        }

        #[test]
        fn a_terminal_forgotten_while_it_was_made_ready_is_removed_once_ready() {
            let dir = tempfile::tempdir().expect("a temp dir");
            let mut db = Db::open(dir.path().join(store::DB_FILE)).expect("the database opens");
            db.set_setting(MODE_SETTING, "memory").expect("the demo is chosen");
            drop(db);
            // What `prepare` copies outside the demo, made by hand: the demo makes no copy.
            let copy = install::copy_folder(&dir.path().join("mt5").join(COPIES_DIR), &account());
            // No `terminal64.exe` in it: a program a test writes is what an antivirus scans and holds,
            // longer than the removal tries, when the machine is busy (lesson 5.1).
            std::fs::create_dir_all(copy.join("config")).expect("the copy's folders are made");
            std::fs::write(copy.join("config").join("servers.dat"), b"servers").expect("the copy's file is written");
            let config = EngineConfig {
                viewport: Size::new(px(900.0), px(400.0)),
                data_dir: Some(dir.path().to_path_buf()),
                ..EngineConfig::new(Root::of::<ForgetWhileStarting>())
            };
            let mut app = Headless::start(config).expect("the engine starts");
            app.wait_for_within("text:/loaded: true \\| demo: true/", WAIT).expect("the settings are read");
            app.press("role:button[Đăng nhập rồi quên]").expect("the button");
            app.wait_for_within("text:/accounts: 0 \\| starting when forgotten: Some\\(true\\)$/", WAIT)
                .expect("the account is forgotten while its terminal is being made ready");
            // A folder going is no change on screen, and `wait_until` looks again only when the
            // screen changes: it looked once, before the removal, and waited out its time. The engine
            // runs a moment at a time and the folder is looked at after each.
            let started = std::time::Instant::now();
            while copy.exists() {
                assert!(started.elapsed() < WAIT, "the copy made while forgetting is removed once ready");
                app.wait(Duration::from_millis(100)).expect("the engine runs");
            }
        }
    }

    #[test]
    fn a_saved_account_reads_back_and_its_secret_is_named_after_it() {
        let saved = Saved {
            login: "123".into(),
            server: "Demo".into(),
            terminal: "C:/MT5/terminal64.exe".into(),
            signed_out: false,
        };
        let json = serde_json::to_string(&vec![saved.clone()]).expect("the list is written");
        let back: Vec<Saved> = serde_json::from_str(&json).expect("the list reads back");
        assert_eq!(back, vec![saved.clone()]);
        assert_eq!(secret_name(&saved.account()), "mt5:123@Demo");
    }
}
