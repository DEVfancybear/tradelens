//! The tools as a language model is told of them: a name, what it does, and a JSON schema of its
//! arguments. An argument not in `required` may be left out or null; each client writes the schema
//! the way its service wants it.

use serde_json::{Map, Value, json};

pub(super) const FIND_TRADES: &str = "find_trades";
pub(super) const GET_TRADE: &str = "get_trade";
pub(super) const STATISTICS: &str = "statistics";
pub(super) const LIST_OPTIONS: &str = "list_options";
pub(super) const READ_DAY_NOTE: &str = "read_day_note";
pub(super) const ADD_TRADE: &str = "add_trade";
pub(super) const UPDATE_TRADE: &str = "update_trade";
pub(super) const DELETE_TRADES: &str = "delete_trades";
pub(super) const FIND_MISSED_TRADES: &str = "find_missed_trades";
pub(super) const ADD_MISSED_TRADE: &str = "add_missed_trade";
pub(super) const UPDATE_MISSED_TRADE: &str = "update_missed_trade";
pub(super) const WRITE_DAY_NOTE: &str = "write_day_note";

/// A tool a model may call.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// The JSON schema of its arguments: an object, with the ones it cannot do without in `required`.
    pub parameters: Value,
}

/// Every tool, those that read first.
pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: FIND_TRADES,
            description: "Finds trades of the journal, newest first, by any of the filters. A trade counts on the \
                          day it closed, or opened while it is still open. Gives each trade's id for the other tools.",
            parameters: object(find_fields(), &[]),
        },
        Tool {
            name: GET_TRADE,
            description: "Everything the journal has on one trade: its figures, setup, tags, mistakes, emotions, \
                          grades and notes.",
            parameters: object(vec![("id", text("The trade's id, from find_trades"))], &["id"]),
        },
        Tool {
            name: STATISTICS,
            description: "The figures of the closed trades between two days: count, win rate, R, streaks, drawdown. \
                          With group_by, also one line per group. Always use it for totals and comparisons instead \
                          of adding up trades yourself.",
            parameters: object(statistics_fields(), &[]),
        },
        Tool {
            name: LIST_OPTIONS,
            description: "The accounts, setups, tags, mistakes, emotions, exit reasons, grades, market states \
                          and reasons for missing a trade the trader has, by name. Call it before writing a tag, \
                          mistake, emotion, setup or reason.",
            parameters: object(Vec::new(), &[]),
        },
        Tool {
            name: READ_DAY_NOTE,
            description: "The trader's note of one day: plan, review and mood.",
            parameters: object(vec![("day", text("YYYY-MM-DD"))], &["day"]),
        },
        Tool {
            name: FIND_MISSED_TRADES,
            description: "Finds missed trades: setups the trader saw and did not take, kept on a page of their own, \
                          apart from the trades. Newest first, by any of the filters, with their count, the R they \
                          would have made and the reasons for all that match. Gives each one's id for the other \
                          tools.",
            parameters: object(find_missed_fields(), &[]),
        },
        Tool {
            name: ADD_TRADE,
            description: "Adds one trade the trader took to the journal, open or closed; one they did not take is \
                          for add_missed_trade. It is a line in a journal: no order is sent to a broker. Several \
                          images of the same trade are one call with all of them.",
            parameters: object(trade_fields(Writing::New), &["symbol", "side", "status", "opened"]),
        },
        Tool {
            name: UPDATE_TRADE,
            description: "Changes a trade of the journal: only what is given changes. To close an open trade, give \
                          status closed and closed, with exit or the result when the trader knows them: neither is \
                          required, the trade then counts as one that made nothing until they are given. Facts of \
                          trades from MT5 cannot change; what the trader writes about them can.",
            parameters: object(trade_fields(Writing::Edit), &["id"]),
        },
        Tool {
            name: ADD_MISSED_TRADE,
            description: "Writes down a missed trade: a setup the trader saw and did not take. With from_trade it \
                          moves one that was stored among the trades: its prices, setup, note and images come along; \
                          then ask to delete that trade with delete_trades.",
            parameters: object(missed_fields(Writing::New), &[]),
        },
        Tool {
            name: UPDATE_MISSED_TRADE,
            description: "Changes a missed trade: only what is given changes.",
            parameters: object(missed_fields(Writing::Edit), &["id"]),
        },
        Tool {
            name: DELETE_TRADES,
            description: "Asks to delete trades with their journals and images, and missed trades. The app shows the \
                          trader a button to confirm; nothing is deleted before that.",
            parameters: object(
                vec![(
                    "ids",
                    list(&json!({ "type": "string" }), "The ids from find_trades and find_missed_trades, both kinds"),
                )],
                &["ids"],
            ),
        },
        Tool {
            name: WRITE_DAY_NOTE,
            description: "Writes the trader's note of one day. A part left out stays as it is.",
            parameters: object(
                vec![
                    ("day", text("YYYY-MM-DD")),
                    ("plan", text("The plan for the day")),
                    ("review", text("How the day went")),
                    ("mood", text("One of the emotions of list_options")),
                    ("append", flag("true adds after what is written there; otherwise it is replaced")),
                ],
                &["day"],
            ),
        },
    ]
}

type Fields = Vec<(&'static str, Value)>;

fn find_fields() -> Fields {
    vec![
        ("account_id", whole("Only this account; otherwise the accounts in view")),
        ("symbol", text("The instrument, or how its name starts")),
        ("side", choice(&["buy", "sell"], "")),
        ("status", choice(&["open", "closed"], "")),
        ("outcome", choice(&["win", "loss", "breakeven"], "")),
        ("from", text("First day, YYYY-MM-DD")),
        ("to", text("Last day, YYYY-MM-DD, included")),
        ("setup", text("The name of a setup")),
        ("tag", text("The name of a tag")),
        ("mistake", text("The name of a mistake")),
        ("limit", whole("How many to give at most: 20 unless said, 50 at the most")),
    ]
}

fn find_missed_fields() -> Fields {
    vec![
        ("account_id", whole("Only this account; otherwise the accounts in view")),
        ("symbol", text("The instrument, or how its name starts")),
        ("side", choice(&["buy", "sell"], "")),
        ("from", text("First day it was seen, YYYY-MM-DD")),
        ("to", text("Last day it was seen, YYYY-MM-DD, included")),
        ("setup", text("The name of a setup")),
        ("reason", text("A reason of list_options, under missed_reasons")),
        ("limit", whole("How many to give at most: 20 unless said, 50 at the most")),
    ]
}

fn statistics_fields() -> Fields {
    let groups = ["symbol", "setup", "side", "tag", "mistake", "account", "weekday", "hour", "day", "month"];
    vec![
        ("account_id", whole("Only this account; otherwise the accounts in view")),
        ("symbol", text("The instrument, or how its name starts")),
        ("from", text("First day, YYYY-MM-DD; left out: from the first trade")),
        ("to", text("Last day, YYYY-MM-DD, included; left out: until today")),
        ("group_by", choice(&groups, "weekday and hour are those of the entry, day and month those of the close")),
    ]
}

/// Which tool the arguments of a trade or a missed trade are for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Writing {
    New,
    Edit,
}

fn trade_fields(writing: Writing) -> Fields {
    let mut fields: Fields = Vec::new();
    match writing {
        Writing::New => fields.extend([
            ("account_id", whole("Left out: the account in view")),
            (
                "from_missed",
                text(
                    "The id of a missed trade that was taken after all: its prices, setup, note and images come \
                     along. Then ask to delete it with delete_trades",
                ),
            ),
        ]),
        Writing::Edit => fields.push(("id", text("The trade's id, from find_trades"))),
    }
    fields.extend([
        ("symbol", text("The instrument as MetaTrader writes it: XAUUSD, EURUSD, US30")),
        ("side", choice(&["buy", "sell"], "")),
        ("status", choice(&["open", "closed"], "open while the trade is still running")),
        (
            "opened",
            text(
                "When it was entered, on the trader's clock: YYYY-MM-DD HH:MM, or YYYY-MM-DD when the time of day \
                 is not known",
            ),
        ),
        ("closed", text("When it ended, written the same way; only for a closed trade")),
        ("entry", number("The entry price")),
        (
            "exit",
            number(
                "The price it closed at; only for a closed trade, and left out when the trader does not know it. \
                 Left out with exit_reason TP or SL, it is the take profit or the stop loss",
            ),
        ),
        ("stop_loss", number("The stop loss price, never a distance")),
        ("take_profit", number("The take profit price, never a distance")),
        ("lot", number("The size in lots, only when the trader or their terminal says it")),
        ("profit", number("The result in money before costs, negative for a loss; only when really known")),
        ("commission", number("In money, negative for a cost; only with profit")),
        ("swap", number("In money, negative for a cost; only with profit")),
        ("result_r", number("The result in R when the trader gives it; otherwise it is worked out from the prices")),
        ("setup", text("A setup of list_options, or a new name")),
        ("setup_grade", text("A grade of list_options")),
        ("exit_reason", text("An exit reason of list_options, for instance the one for the take profit")),
        ("market", text("A market state of list_options")),
        ("tags", list(&json!({ "type": "string" }), "All the tags of the trade: they replace the ones it has")),
        ("mistakes", list(&json!({ "type": "string" }), "All the mistakes of the trade: they replace the ones it has")),
        ("emotion_before", text("An emotion of list_options")),
        ("emotion_after", text("An emotion of list_options")),
        ("rating", whole("How well it was executed, 1 to 5 stars")),
        ("followed_plan", flag("Whether the trader kept to the plan")),
        ("review_later", flag("Whether the trader wants to look at it again")),
        ("notes", text("The note of the trade; it replaces what is written there")),
        (
            "images",
            list(&json!({ "type": "integer" }), "The numbers of the images of this conversation to keep with it"),
        ),
        ("create_options", flag("true makes the tags, mistakes and other options that do not exist yet, once list_options has none that means the same")),
    ]);
    match writing {
        Writing::New => fields.push((
            "allow_duplicate",
            flag("true stores a trade like one already there, once the trader said it is another trade"),
        )),
        Writing::Edit => {
            let clears = [
                "lot",
                "entry",
                "exit",
                "stop_loss",
                "take_profit",
                "profit",
                "result_r",
                "setup",
                "setup_grade",
                "exit_reason",
                "market",
                "tags",
                "mistakes",
                "emotion_before",
                "emotion_after",
                "rating",
                "followed_plan",
                "notes",
                "images",
            ];
            fields.push(("append_notes", text("Text to add after the note already there")));
            fields.push(("clear", list(&json!({ "type": "string", "enum": clears }), "What to empty")));
        }
    }
    fields
}

fn missed_fields(writing: Writing) -> Fields {
    let mut fields: Fields = match writing {
        Writing::New => vec![
            ("from_trade", text("The id of a trade that was not taken after all; what is given here goes over it")),
            ("account_id", whole("Left out: the account in view")),
        ],
        Writing::Edit => vec![("id", text("Its id, from find_missed_trades"))],
    };
    fields.extend([
        ("symbol", text("The instrument as MetaTrader writes it. Needed without from_trade")),
        ("side", choice(&["buy", "sell"], "Needed without from_trade")),
        (
            "seen",
            text(
                "When the setup was there, on the trader's own clock: YYYY-MM-DD HH:MM, or YYYY-MM-DD when the time \
                 of day is not known. Left out: now",
            ),
        ),
        ("entry", number("The price it would have been entered at")),
        ("stop_loss", number("The stop loss price it would have had")),
        ("take_profit", number("The take profit price it would have had")),
        (
            "outcome_price",
            number(
                "Where the price went afterwards, which says what the trade would have made: the take profit or the \
                 stop loss, whichever was reached first, or another price the trader gives. Left out when not known",
            ),
        ),
        ("setup", text("A setup of list_options")),
        (
            "reason",
            text(
                "Why it was not taken: the one of the missed_reasons of list_options that means what the trader said, \
                 even in other words. A new name only when none does",
            ),
        ),
        ("notes", text("Its note; it replaces what is written there")),
        (
            "images",
            list(&json!({ "type": "integer" }), "The numbers of the images of this conversation to keep with it"),
        ),
        ("create_options", flag("true makes the reason, once list_options has none that means the same")),
    ]);
    match writing {
        Writing::New => fields.push((
            "allow_duplicate",
            flag("true stores one like another already there, once the trader said it is another one"),
        )),
        Writing::Edit => {
            let clears = ["entry", "stop_loss", "take_profit", "outcome_price", "setup", "reason", "notes", "images"];
            fields.push(("append_notes", text("Text to add after the note already there")));
            fields.push(("clear", list(&json!({ "type": "string", "enum": clears }), "What to empty")));
        }
    }
    fields
}

fn object(fields: Fields, required: &[&str]) -> Value {
    let properties: Map<String, Value> = fields.into_iter().map(|(name, schema)| (name.to_owned(), schema)).collect();
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

fn described(mut schema: Value, description: &str) -> Value {
    if !description.is_empty()
        && let Some(fields) = schema.as_object_mut()
    {
        fields.insert("description".to_owned(), description.into());
    }
    schema
}

fn text(description: &str) -> Value {
    described(json!({ "type": "string" }), description)
}

fn number(description: &str) -> Value {
    described(json!({ "type": "number" }), description)
}

fn whole(description: &str) -> Value {
    described(json!({ "type": "integer" }), description)
}

fn flag(description: &str) -> Value {
    described(json!({ "type": "boolean" }), description)
}

fn choice(options: &[&str], description: &str) -> Value {
    described(json!({ "type": "string", "enum": options }), description)
}

fn list(items: &Value, description: &str) -> Value {
    described(json!({ "type": "array", "items": items }), description)
}
