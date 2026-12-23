//! The arguments of the tools, as a model sends them.

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use super::{Done, Refusal};
use crate::model::Side;

/// Reads the arguments of a tool; what is wrong with them is said so that the model can call again.
pub(super) fn parse<T: DeserializeOwned>(args: Value) -> Done<T> {
    serde_json::from_value(args).map_err(|error| Refusal::new(format!("the arguments are not valid: {error}")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum SideArg {
    Buy,
    Sell,
}

impl From<SideArg> for Side {
    fn from(side: SideArg) -> Self {
        match side {
            SideArg::Buy => Self::Long,
            SideArg::Sell => Self::Short,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Status {
    Open,
    Closed,
}

/// What `update_trade` can empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Clear {
    Lot,
    Entry,
    Exit,
    StopLoss,
    TakeProfit,
    Profit,
    ResultR,
    Setup,
    SetupGrade,
    ExitReason,
    Market,
    Tags,
    Mistakes,
    EmotionBefore,
    EmotionAfter,
    Rating,
    FollowedPlan,
    Notes,
    Images,
}

/// The arguments of `add_trade` and `update_trade`: every one may be left out; the tool says which
/// it cannot do without.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct TradeArgs {
    pub(super) id: Option<String>,
    pub(super) account_id: Option<i64>,
    pub(super) from_missed: Option<String>,
    pub(super) symbol: Option<String>,
    pub(super) side: Option<SideArg>,
    pub(super) status: Option<Status>,
    pub(super) opened: Option<String>,
    pub(super) closed: Option<String>,
    pub(super) entry: Option<f64>,
    pub(super) exit: Option<f64>,
    pub(super) stop_loss: Option<f64>,
    pub(super) take_profit: Option<f64>,
    pub(super) lot: Option<f64>,
    pub(super) profit: Option<f64>,
    pub(super) commission: Option<f64>,
    pub(super) swap: Option<f64>,
    pub(super) result_r: Option<f64>,
    pub(super) setup: Option<String>,
    pub(super) setup_grade: Option<String>,
    pub(super) exit_reason: Option<String>,
    pub(super) market: Option<String>,
    pub(super) tags: Option<Vec<String>>,
    pub(super) mistakes: Option<Vec<String>>,
    pub(super) emotion_before: Option<String>,
    pub(super) emotion_after: Option<String>,
    pub(super) rating: Option<u8>,
    pub(super) followed_plan: Option<bool>,
    pub(super) review_later: Option<bool>,
    pub(super) notes: Option<String>,
    pub(super) append_notes: Option<String>,
    pub(super) images: Option<Vec<usize>>,
    pub(super) clear: Option<Vec<Clear>>,
    pub(super) allow_duplicate: Option<bool>,
    pub(super) create_options: Option<bool>,
}

impl TradeArgs {
    /// Whether a fact of the trade is given (the terminal's own trades have theirs from the broker).
    pub(super) fn touches_facts(&self) -> bool {
        let given = self.symbol.is_some()
            || self.side.is_some()
            || self.status.is_some()
            || self.opened.is_some()
            || self.closed.is_some()
            || [
                self.entry,
                self.exit,
                self.stop_loss,
                self.take_profit,
                self.lot,
                self.profit,
                self.commission,
                self.swap,
                self.result_r,
            ]
            .iter()
            .any(Option::is_some);
        given || self.clears().iter().any(|field| field.is_fact())
    }

    pub(super) fn clears(&self) -> &[Clear] {
        self.clear.as_deref().unwrap_or_default()
    }
}

impl Clear {
    fn is_fact(self) -> bool {
        matches!(
            self,
            Self::Lot | Self::Entry | Self::Exit | Self::StopLoss | Self::TakeProfit | Self::Profit | Self::ResultR
        )
    }
}

/// What `update_missed_trade` can empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ClearMissed {
    Entry,
    StopLoss,
    TakeProfit,
    OutcomePrice,
    Setup,
    Reason,
    Notes,
    Images,
}

/// The arguments of `add_missed_trade` and `update_missed_trade`: every one may be left out; the tool
/// says which it cannot do without.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct MissedArgs {
    pub(super) id: Option<String>,
    pub(super) account_id: Option<i64>,
    pub(super) from_trade: Option<String>,
    pub(super) symbol: Option<String>,
    pub(super) side: Option<SideArg>,
    pub(super) seen: Option<String>,
    pub(super) entry: Option<f64>,
    pub(super) stop_loss: Option<f64>,
    pub(super) take_profit: Option<f64>,
    pub(super) outcome_price: Option<f64>,
    pub(super) setup: Option<String>,
    pub(super) reason: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) append_notes: Option<String>,
    pub(super) images: Option<Vec<usize>>,
    pub(super) clear: Option<Vec<ClearMissed>>,
    pub(super) allow_duplicate: Option<bool>,
    pub(super) create_options: Option<bool>,
}

impl MissedArgs {
    pub(super) fn clears(&self) -> &[ClearMissed] {
        self.clear.as_deref().unwrap_or_default()
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct FindMissedArgs {
    pub(super) account_id: Option<i64>,
    pub(super) symbol: Option<String>,
    pub(super) side: Option<SideArg>,
    pub(super) from: Option<String>,
    pub(super) to: Option<String>,
    pub(super) setup: Option<String>,
    pub(super) reason: Option<String>,
    pub(super) limit: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Outcome {
    Win,
    Loss,
    Breakeven,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct FindArgs {
    pub(super) account_id: Option<i64>,
    pub(super) symbol: Option<String>,
    pub(super) side: Option<SideArg>,
    pub(super) status: Option<Status>,
    pub(super) outcome: Option<Outcome>,
    pub(super) from: Option<String>,
    pub(super) to: Option<String>,
    pub(super) setup: Option<String>,
    pub(super) tag: Option<String>,
    pub(super) mistake: Option<String>,
    pub(super) limit: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IdArgs {
    pub(super) id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DeleteArgs {
    pub(super) ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum GroupBy {
    Symbol,
    Setup,
    Side,
    Tag,
    Mistake,
    Account,
    Weekday,
    Hour,
    Day,
    Month,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct StatsArgs {
    pub(super) account_id: Option<i64>,
    pub(super) symbol: Option<String>,
    pub(super) from: Option<String>,
    pub(super) to: Option<String>,
    pub(super) group_by: Option<GroupBy>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DayArgs {
    pub(super) day: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DayNoteArgs {
    pub(super) day: String,
    #[serde(default)]
    pub(super) plan: Option<String>,
    #[serde(default)]
    pub(super) review: Option<String>,
    #[serde(default)]
    pub(super) mood: Option<String>,
    /// Put after what is written there, instead of in its place.
    #[serde(default)]
    pub(super) append: Option<bool>,
}

/// A time as the model writes it: to the minute, or only a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Moment {
    At(NaiveDateTime),
    Day(NaiveDate),
}

impl Moment {
    pub(super) fn parse(text: &str) -> Done<Self> {
        let text = text.trim().replace('T', " ");
        for format in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
            if let Ok(at) = NaiveDateTime::parse_from_str(&text, format) {
                return Ok(Self::At(at));
            }
        }
        day(&text).map(Self::Day).map_err(|_| {
            Refusal::new(format!(
                "{text:?} is not a time: write YYYY-MM-DD HH:MM, or YYYY-MM-DD when only the day is known"
            ))
        })
    }
}

/// A day written `YYYY-MM-DD`.
pub(super) fn day(text: &str) -> Done<NaiveDate> {
    text.trim().parse().map_err(|_| Refusal::new(format!("{text:?} is not a day: write YYYY-MM-DD")))
}

/// The start of a day, for a trade whose time of day is not known.
pub(super) fn midnight(day: NaiveDate) -> NaiveDateTime {
    day.and_time(NaiveTime::MIN)
}
