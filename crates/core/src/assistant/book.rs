//! The journal as the assistant reads it: every trade with its journal, and the names of what the
//! journal refers to by key.

use std::collections::BTreeMap;

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{Map, Value, json};

use super::{Context, Done, Refusal, TradeLine};
use crate::{
    catalog::{CatalogItem, CatalogKind},
    db::Db,
    metrics::Sample,
    model::{Account, Deal, JournalEntry, Origin, Side, Trade, TradeKey},
    playbook::Playbook,
    time::{Clock, to_ms},
    trades::build_trades,
};

/// How many of the last digits of a login tell two accounts of one server apart.
const LOGIN_END: usize = 3;

/// One trade with what the trader wrote about it.
#[derive(Debug, Clone)]
pub(super) struct Row {
    pub(super) trade: Trade,
    pub(super) journal: JournalEntry,
    pub(super) origin: Origin,
    /// The result in R, as the app shows it.
    pub(super) r: Option<f64>,
    /// The clock its times are read on.
    pub(super) clock: Clock,
    /// Minutes the server of its account is ahead of UTC, when known.
    pub(super) server_offset_min: Option<i32>,
}

impl Row {
    pub(super) fn opened(&self) -> NaiveDateTime {
        self.clock.local(self.trade.open_time)
    }

    pub(super) fn closed(&self) -> Option<NaiveDateTime> {
        self.trade.close_time.map(|at| self.clock.local(at))
    }

    /// The day the trade counts on: the one it closed on, or opened on while still open.
    pub(super) fn day(&self) -> NaiveDate {
        self.closed().unwrap_or_else(|| self.opened()).date()
    }

    /// A time of the trade as the tools take it: with its time of day only when that is known.
    fn written(&self, at: NaiveDateTime) -> String {
        let format = if self.trade.time_known() { "%Y-%m-%d %H:%M" } else { "%Y-%m-%d" };
        at.format(format).to_string()
    }

    pub(super) fn sample(&self) -> Sample<'_> {
        Sample { trade: &self.trade, r: self.r }
    }
}

/// A price or a level; one that was not given is stored as 0.
fn level(value: f64) -> Option<f64> {
    (value > 0.0).then_some(value)
}

/// Every trade of the journal, newest first, and the names its entries use.
#[derive(Debug)]
pub(super) struct Book {
    pub(super) accounts: Vec<Account>,
    pub(super) rows: Vec<Row>,
    pub(super) playbooks: Vec<Playbook>,
    catalogs: Vec<CatalogItem>,
}

impl Book {
    /// The trade in one line, for the trader.
    pub(super) fn line(&self, row: &Row) -> TradeLine {
        let trade = &row.trade;
        let account = self.accounts.iter().find(|account| account.id == trade.key.account_id);
        TradeLine {
            key: trade.key.clone(),
            account: account.filter(|_| self.accounts.len() > 1).map(Account::title),
            symbol: trade.symbol.clone(),
            side: trade.side,
            opened: row.opened(),
            time_known: trade.time_known(),
            open: !trade.is_closed(),
            entry: level(trade.open_price),
            stop_loss: level(trade.sl),
            take_profit: level(trade.tp),
            exit: trade.close_price.and_then(level),
            result_r: row.r,
            images: row.journal.screenshots.len(),
        }
    }

    pub(super) fn read(db: &Db, ctx: &Context) -> Done<Self> {
        let accounts = db.accounts()?;
        let mut journals: BTreeMap<TradeKey, JournalEntry> = db.journals(None)?.into_iter().collect();
        let origins = db.trade_origins(None)?;
        let mut deals: BTreeMap<i64, Vec<Deal>> = BTreeMap::new();
        for (account_id, deal) in db.deals(None)? {
            deals.entry(account_id).or_default().push(deal);
        }
        let mut rows = Vec::new();
        for (account_id, deals) in &deals {
            let offset = accounts.iter().find(|a| a.id == *account_id).and_then(|a| a.server_offset_min);
            for trade in build_trades(*account_id, deals) {
                let journal = journals.remove(&trade.key).unwrap_or_default();
                let origin = origins.get(&(*account_id, trade.key.position_id)).copied().unwrap_or(Origin::Mt5);
                let r = trade.is_closed().then(|| trade.r_multiple(journal.planned_risk)).flatten();
                rows.push(Row { r, origin, journal, clock: ctx.clock(offset), server_offset_min: offset, trade });
            }
        }
        rows.sort_by_key(|row| std::cmp::Reverse(to_ms(row.closed().unwrap_or_else(|| row.opened()))));
        let mut catalogs = Vec::new();
        for kind in CatalogKind::ALL {
            catalogs.extend(db.catalog(kind)?);
        }
        Ok(Self { accounts, rows, playbooks: db.playbooks()?, catalogs })
    }

    pub(super) fn row(&self, key: &TradeKey) -> Option<&Row> {
        self.rows.iter().find(|row| row.trade.key == *key)
    }

    /// The trade a model names by its id.
    pub(super) fn find(&self, id: &str) -> Done<&Row> {
        TradeKey::parse(id.trim())
            .and_then(|key| self.row(&key))
            .ok_or_else(|| Refusal::new(format!("there is no trade with id {id:?}: find_trades gives the ids")))
    }

    pub(super) fn account(&self, id: i64) -> Done<&Account> {
        self.accounts.iter().find(|a| a.id == id).ok_or_else(|| {
            let known: Vec<Value> =
                self.accounts.iter().map(|a| json!({ "id": a.id, "name": account_name(a) })).collect();
            Refusal::new(format!("there is no account with id {id}")).with("accounts", Value::Array(known))
        })
    }

    /// The options of a kind the trader still uses.
    pub(super) fn options(&self, kind: CatalogKind) -> impl Iterator<Item = &CatalogItem> {
        self.catalogs.iter().filter(move |item| item.kind == kind && !item.archived)
    }

    /// The name of an option by its key; a key without one (removed on another device) is shown as it is.
    pub(super) fn label(&self, kind: CatalogKind, key: &str) -> String {
        let named = self.catalogs.iter().find(|item| item.kind == kind && item.key == key);
        named.map_or_else(|| key.to_owned(), |item| item.label.clone())
    }

    pub(super) fn labels(&self, kind: CatalogKind, keys: &[String]) -> Vec<String> {
        keys.iter().map(|key| self.label(kind, key)).collect()
    }

    /// The name of the setup a trade is filed under; empty when it has none.
    pub(super) fn setup(&self, journal: &JournalEntry) -> String {
        journal
            .playbook_id
            .and_then(|id| self.playbooks.iter().find(|p| p.id == id))
            .map_or_else(|| journal.setup.trim().to_owned(), |p| p.name.clone())
    }

    /// A trade as the lists give it to the model.
    pub(super) fn brief(&self, row: &Row, ctx: &Context) -> Value {
        let line = self.line(row);
        let mut fields = Map::new();
        put(&mut fields, "id", Some(line.key.id()));
        put(&mut fields, "symbol", Some(line.symbol));
        put(&mut fields, "side", Some(side_word(line.side)));
        put(&mut fields, "status", Some(if line.open { "open" } else { "closed" }));
        put(&mut fields, "opened", Some(row.written(line.opened)));
        put(&mut fields, "closed", row.closed().map(|at| row.written(at)));
        put(&mut fields, "entry", line.entry);
        put(&mut fields, "exit", line.exit);
        put(&mut fields, "stop_loss", line.stop_loss);
        put(&mut fields, "take_profit", line.take_profit);
        put(&mut fields, "result_r", line.result_r.map(|r| round(r, 2)));
        put(&mut fields, "setup", Some(self.setup(&row.journal)).filter(|name| !name.is_empty()));
        put(&mut fields, "images", (line.images > 0).then_some(line.images));
        put(&mut fields, "account_id", Some(line.key.account_id));
        if row.origin == Origin::Mt5 {
            // Its facts are the terminal's: only the journal around them can be edited.
            put(&mut fields, "from_mt5", Some(true));
        }
        if ctx.share.money && !line.open && row.trade.money_known() {
            put(&mut fields, "net", Some(round(row.trade.net(), 2)));
        }
        Value::Object(fields)
    }

    /// A trade with everything written about it.
    pub(super) fn full(&self, row: &Row, ctx: &Context) -> Value {
        use CatalogKind::{Emotion, ExitReason, MarketCondition, Mistake, SetupGrade, Tag};
        let mut value = self.brief(row, ctx);
        let Some(fields) = value.as_object_mut() else { return value };
        let entry = &row.journal;
        let trade = &row.trade;
        // How large a trade is says how much money is behind it.
        put(fields, "lot", (ctx.share.money && trade.volume_known()).then(|| round(trade.volume, 4)));
        if ctx.share.money && trade.is_closed() && trade.money_known() {
            put(fields, "profit", Some(round(trade.profit, 2)));
            put(fields, "commission", Some(round(trade.commission + trade.fee, 2)));
            put(fields, "swap", Some(round(trade.swap, 2)));
        }
        put(fields, "tags", some_list(self.labels(Tag, &entry.tags)));
        put(fields, "mistakes", some_list(self.labels(Mistake, &entry.mistakes)));
        put(fields, "emotion_before", self.known(Emotion, Some(&entry.emotion_before)));
        put(fields, "emotion_after", self.known(Emotion, Some(&entry.emotion_after)));
        put(fields, "exit_reason", self.known(ExitReason, entry.exit_reason.as_ref()));
        put(fields, "setup_grade", self.known(SetupGrade, entry.setup_grade.as_ref()));
        put(fields, "market", self.known(MarketCondition, entry.market.as_ref()));
        put(fields, "rating", (entry.rating > 0).then_some(entry.rating));
        put(fields, "followed_plan", entry.followed_plan);
        put(fields, "review_later", entry.review_later.then_some(true));
        if ctx.share.notes {
            put(fields, "notes", Some(entry.notes.trim()).filter(|text| !text.is_empty()));
            put(fields, "thesis", entry.plan.as_ref().map(|p| p.thesis.trim()).filter(|text| !text.is_empty()));
        } else if !entry.notes.trim().is_empty() {
            put(fields, "notes_hidden", Some(true));
        }
        value
    }

    fn known(&self, kind: CatalogKind, key: Option<&String>) -> Option<String> {
        key.filter(|key| !key.is_empty()).map(|key| self.label(kind, key))
    }
}

/// What the model is told an account is called: its server and the end of its login. The name MT5 has
/// for an account is its owner's, and the whole login is theirs too: neither is sent.
pub(super) fn account_name(account: &Account) -> String {
    let digits: Vec<char> = account.login.chars().collect();
    if digits.is_empty() || !digits.iter().all(char::is_ascii_digit) {
        // An account the app made for typed or imported trades.
        return account.shown_name();
    }
    let end: String = digits.iter().skip(digits.len().saturating_sub(LOGIN_END)).collect();
    format!("{} …{end}", account.server)
}

/// `buy` or `sell`, as the arguments of the tools say it.
pub(super) fn side_word(side: Side) -> &'static str {
    match side {
        Side::Long => "buy",
        Side::Short => "sell",
    }
}

/// `value` to `digits` decimals: a model reads short numbers better, and pays for every digit.
pub(super) fn round(value: f64, digits: i32) -> f64 {
    let scale = 10_f64.powi(digits);
    (value * scale).round() / scale
}

/// Sets `name` when there is something to say: what a trade does not have is left out.
pub(super) fn put(fields: &mut Map<String, Value>, name: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        fields.insert(name.to_owned(), value.into());
    }
}

fn some_list(list: Vec<String>) -> Option<Vec<String>> {
    (!list.is_empty()).then_some(list)
}
