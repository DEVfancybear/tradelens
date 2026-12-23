//! What the AI assistant can do with the journal: the tools a language model is offered, and
//! running them against the database.
//!
//! The model never touches the database: it names a tool of [`tools`] and its arguments, [`run`]
//! checks them the way the app's own forms are checked and answers with JSON. A write that went
//! through comes with a [`Change`] the app shows and can [`undo`]; a deletion is only prepared, as a
//! [`Deletion`] the trader confirms ([`delete`]). Nothing here reaches a broker: a trade is a line of
//! the journal, never an order.
//!
//! What a model may see is the trader's choice ([`Share`]): money amounts and written notes are left
//! out of every answer, and out of [`period_facts`] and [`trade_facts`], unless they allow it.
//!
//! The text here is read by the model, not by the trader, so it is English and not in `locales/`.

mod args;
mod book;
mod facts;
mod levels;
mod missed;
mod prompt;
mod read;
mod spec;
mod write;

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{Value, json};

use crate::{
    db::Db,
    i18n::Lang,
    missed::MissedTrade,
    model::{DayNote, JournalEntry, ManualTrade, Side, TradeKey},
    time::{Clock, TimeDisplay},
};

pub use facts::{period_facts, trade_facts};
pub use prompt::{chat_instructions, comment_instructions, summary_instructions};
pub use spec::{Tool, tools};
pub use write::{delete, undo};

/// What the trader lets the model see besides trades, R, tags and mistakes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Share {
    /// Money: results, costs, currency.
    pub money: bool,
    /// What the trader wrote: trade notes, day notes, review answers.
    pub notes: bool,
}

/// An image the trader put in the conversation, kept in memory until a trade is given it.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    /// The file's name; its extension says what the bytes are.
    pub name: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({:?}, {} bytes)", self.name, self.bytes.len())
    }
}

/// What a tool needs to know of the moment it runs in.
#[derive(Debug, Clone)]
pub struct Context {
    /// The real time now, milliseconds since 1970 UTC.
    pub now_utc_ms: i64,
    /// Minutes the trader is ahead of UTC.
    pub local_offset_min: i32,
    /// Which clock the trader reads times on; the model reads and writes them on the same one.
    pub display: TimeDisplay,
    /// The account in view, `None` for all of them: where a trade goes when none is named.
    pub account: Option<i64>,
    /// The images of the conversation, oldest first; the model counts them from 1.
    pub pictures: Vec<Picture>,
    pub share: Share,
    /// The language of the app, for what the model writes for the trader.
    pub lang: Lang,
}

impl Context {
    /// The clock times of an account are read and written on.
    fn clock(&self, server_offset_min: Option<i32>) -> Clock {
        self.display.clock(server_offset_min, self.local_offset_min)
    }

    /// Now, on the clock the trader reads times on.
    fn now(&self) -> NaiveDateTime {
        crate::time::naive(self.now_utc_ms + i64::from(self.local_offset_min) * 60_000)
    }
}

/// The answer to one tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// What the model is told; `{"error": …}` when the call could not be done.
    pub content: Value,
    pub effect: Effect,
}

impl Reply {
    fn read(content: Value) -> Self {
        Self { content, effect: Effect::None }
    }

    /// Whether the call was refused or failed.
    pub fn is_error(&self) -> bool {
        self.content.get("error").is_some()
    }
}

/// What a call did, or is about to do, to the journal.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    None,
    /// Something was stored.
    Changed(Box<Change>),
    /// Trades are to be deleted once the trader says yes.
    Confirm(Deletion),
}

/// The part of the journal a change is about.
#[derive(Debug, Clone, PartialEq)]
pub enum Subject {
    Added(TradeLine),
    Edited(TradeLine),
    /// A setup seen and not taken was written down.
    MissedAdded(MissedLine),
    MissedEdited(MissedLine),
    /// The note of a day; `account_id` 0 is the note of all accounts.
    DayNote {
        account_id: i64,
        day: NaiveDate,
    },
}

/// Something the assistant stored, with what is needed to take it back.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub subject: Subject,
    /// What an edit changed, in the order the forms show it; empty for an added trade.
    pub fields: Vec<Field>,
    before: Before,
}

/// What was stored before a change, and right after it: a change is taken back only while nothing
/// else has changed the same thing since.
#[derive(Debug, Clone, PartialEq)]
enum Before {
    /// `from` is the missed trade it was copied from, with its note and images.
    NoTrade {
        after: Box<Stored>,
        from: Option<i64>,
    },
    Trade {
        before: Box<Stored>,
        after: Box<Stored>,
    },
    /// `from` is the trade it was copied from, with its note and images.
    NoMissed {
        after: Box<MissedTrade>,
        from: Option<TradeKey>,
    },
    Missed {
        before: Box<MissedTrade>,
        after: Box<MissedTrade>,
    },
    DayNote {
        before: DayNote,
        after: DayNote,
    },
}

/// A trade as the trader can edit it. `facts` is `None` for a trade of the terminal.
#[derive(Debug, Clone, PartialEq)]
struct Stored {
    facts: Option<ManualTrade>,
    journal: JournalEntry,
}

/// Trades and missed trades the trader is asked about before they are deleted.
#[derive(Debug, Clone, PartialEq)]
pub struct Deletion {
    pub trades: Vec<TradeLine>,
    pub missed: Vec<MissedLine>,
    /// What each of `trades` was when the trader was asked; `None` for a trade of the terminal.
    facts: Vec<Option<ManualTrade>>,
    /// What each of `missed` was when the trader was asked.
    missed_facts: Vec<MissedTrade>,
}

impl Deletion {
    /// How many trades and missed trades it is about.
    pub fn count(&self) -> usize {
        self.trades.len() + self.missed.len()
    }
}

/// A trade in one line, for the cards of the conversation. Times are on the trader's clock.
#[derive(Debug, Clone, PartialEq)]
pub struct TradeLine {
    pub key: TradeKey,
    /// The account it is in, when the trader has more than one.
    pub account: Option<String>,
    pub symbol: String,
    pub side: Side,
    pub opened: NaiveDateTime,
    /// The time of day of `opened` is known.
    pub time_known: bool,
    pub open: bool,
    pub entry: Option<f64>,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    pub exit: Option<f64>,
    pub result_r: Option<f64>,
    /// How many images its journal has.
    pub images: usize,
}

/// A missed trade in one line, for the cards of the conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct MissedLine {
    pub id: i64,
    /// The account it is in, when it has one and the trader has more than one.
    pub account: Option<String>,
    pub symbol: String,
    pub side: Side,
    /// On the trader's own clock, whichever clock trades are shown on.
    pub seen: NaiveDateTime,
    pub entry: Option<f64>,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    /// Where the price went after the setup.
    pub outcome: Option<f64>,
    pub would_be_r: Option<f64>,
    /// Why it was not taken, by the name of the reason.
    pub reason: Option<String>,
    /// How many images it has.
    pub images: usize,
}

/// What of a trade or a missed trade an edit changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Symbol,
    Side,
    Status,
    Opened,
    Closed,
    Lot,
    Entry,
    Exit,
    StopLoss,
    TakeProfit,
    Money,
    ResultR,
    Setup,
    Tags,
    Mistakes,
    Emotions,
    Grades,
    ExitReason,
    Market,
    FollowedPlan,
    ReviewLater,
    /// When a missed trade was seen.
    Seen,
    /// Where the price went after a missed trade.
    Outcome,
    /// Why a missed trade was not taken.
    MissedReason,
    Notes,
    Images,
}

/// Runs the tool `name` with `args`. A call that cannot be done (an unknown tool, wrong arguments, a
/// trade that is not there, a failed write) answers with an error the model can act on.
pub fn run(db: &mut Db, ctx: &Context, name: &str, args: &Value) -> Reply {
    // A model leaves the arguments of a tool without any out, or sends null.
    let args = if args.is_null() { json!({}) } else { args.clone() };
    let done = match name {
        spec::FIND_TRADES => args::parse(args).and_then(|args| read::find_trades(db, ctx, &args)).map(Reply::read),
        spec::GET_TRADE => args::parse(args).and_then(|args| read::get_trade(db, ctx, &args)).map(Reply::read),
        spec::STATISTICS => args::parse(args).and_then(|args| read::statistics(db, ctx, &args)).map(Reply::read),
        spec::LIST_OPTIONS => read::list_options(db, ctx).map(Reply::read),
        spec::READ_DAY_NOTE => args::parse(args).and_then(|args| read::day_note(db, ctx, &args)).map(Reply::read),
        spec::FIND_MISSED_TRADES => {
            args::parse(args).and_then(|args| missed::find_missed_trades(db, ctx, &args)).map(Reply::read)
        }
        spec::ADD_MISSED_TRADE => args::parse(args).and_then(|args| missed::add_missed_trade(db, ctx, &args)),
        spec::UPDATE_MISSED_TRADE => args::parse(args).and_then(|args| missed::update_missed_trade(db, ctx, &args)),
        spec::ADD_TRADE => args::parse(args).and_then(|args| write::add_trade(db, ctx, &args)),
        spec::UPDATE_TRADE => args::parse(args).and_then(|args| write::update_trade(db, ctx, &args)),
        spec::DELETE_TRADES => args::parse(args).and_then(|args| write::ask_to_delete(db, ctx, &args)),
        spec::WRITE_DAY_NOTE => args::parse(args).and_then(|args| write::write_day_note(db, ctx, &args)),
        _ => Err(Refusal::new(format!("there is no tool named {name:?}"))),
    };
    done.unwrap_or_else(|refusal| Reply::read(refusal.content()))
}

/// Why a call was not done, for the model.
#[derive(Debug, Clone, PartialEq)]
struct Refusal {
    message: String,
    /// What helps to call again: the trade already there, the options to choose from.
    detail: Option<(&'static str, Value)>,
}

impl Refusal {
    fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), detail: None }
    }

    fn with(mut self, name: &'static str, value: Value) -> Self {
        self.detail = Some((name, value));
        self
    }

    fn content(self) -> Value {
        let mut content = json!({ "error": self.message });
        if let (Some((name, value)), Some(object)) = (self.detail, content.as_object_mut()) {
            object.insert(name.to_owned(), value);
        }
        content
    }
}

impl From<crate::DbError> for Refusal {
    fn from(error: crate::DbError) -> Self {
        Self::new(error.to_string())
    }
}

impl From<crate::attachments::AttachError> for Refusal {
    fn from(error: crate::attachments::AttachError) -> Self {
        Self::new(error.to_string())
    }
}

type Done<T> = std::result::Result<T, Refusal>;
