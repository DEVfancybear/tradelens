//! The tools that only read.

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate, Timelike};
use serde_json::{Map, Value, json};

use super::{
    Context, Done, Refusal,
    args::{self, DayArgs, FindArgs, GroupBy, IdArgs, Outcome, StatsArgs, Status},
    book::{Book, Row, account_name, put, round, side_word},
};
use crate::{
    catalog::CatalogKind,
    db::Db,
    metrics::{self, Basis, Group, Sample, Stats},
    model::{Side, Trade, TradeKey},
    playbook, symbol,
};

/// How many trades a search gives when the model does not say.
pub(super) const FOUND: usize = 20;
/// The most a search gives: more would fill the conversation, and statistics answer better.
pub(super) const FOUND_MOST: usize = 50;
/// A result smaller than this, in money or in R, is no result.
const FLAT: f64 = 1e-6;

/// The days a call asks for, both included.
#[derive(Debug, Clone, Copy)]
pub(super) struct Days {
    pub(super) from: Option<NaiveDate>,
    pub(super) to: Option<NaiveDate>,
}

impl Days {
    pub(super) fn parse(from: Option<&str>, to: Option<&str>) -> Done<Self> {
        let days = Self { from: from.map(args::day).transpose()?, to: to.map(args::day).transpose()? };
        match (days.from, days.to) {
            (Some(from), Some(to)) if to < from => Err(Refusal::new("`to` is before `from`")),
            _ => Ok(days),
        }
    }

    pub(super) fn holds(self, day: NaiveDate) -> bool {
        self.from.is_none_or(|from| day >= from) && self.to.is_none_or(|to| day <= to)
    }
}

pub(super) fn same_text(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

pub(super) fn find_trades(db: &Db, ctx: &Context, args: &FindArgs) -> Done<Value> {
    let book = Book::read(db, ctx)?;
    let days = Days::parse(args.from.as_deref(), args.to.as_deref())?;
    if let Some(id) = args.account_id {
        book.account(id)?;
    }
    let account = args.account_id.or(ctx.account);
    let wanted = args.symbol.as_deref().map(symbol::normalise);
    let has = |kind: CatalogKind, keys: &[String], label: &Option<String>| {
        label.as_ref().is_none_or(|label| book.labels(kind, keys).iter().any(|own| same_text(own, label)))
    };
    let matches = |row: &&Row| {
        let trade = &row.trade;
        account.is_none_or(|id| trade.key.account_id == id)
            && wanted.as_ref().is_none_or(|symbol| trade.symbol.starts_with(symbol.as_str()))
            && args.side.is_none_or(|side| trade.side == Side::from(side))
            && args.status.is_none_or(|status| (status == Status::Open) != trade.is_closed())
            && args.outcome.is_none_or(|outcome| outcome_of(trade) == Some(outcome))
            && days.holds(row.day())
            && args.setup.as_ref().is_none_or(|name| same_text(&book.setup(&row.journal), name))
            && has(CatalogKind::Tag, &row.journal.tags, &args.tag)
            && has(CatalogKind::Mistake, &row.journal.mistakes, &args.mistake)
    };
    let found: Vec<&Row> = book.rows.iter().filter(matches).collect();
    let limit = args.limit.unwrap_or(FOUND).clamp(1, FOUND_MOST);
    let shown: Vec<Value> = found.iter().take(limit).map(|row| book.brief(row, ctx)).collect();
    Ok(json!({ "found": found.len(), "shown": shown.len(), "order": "newest first", "trades": shown }))
}

fn outcome_of(trade: &Trade) -> Option<Outcome> {
    trade.is_closed().then(|| match trade.score() {
        score if score > FLAT => Outcome::Win,
        score if score < -FLAT => Outcome::Loss,
        _ => Outcome::Breakeven,
    })
}

pub(super) fn get_trade(db: &Db, ctx: &Context, args: &IdArgs) -> Done<Value> {
    let book = Book::read(db, ctx)?;
    let row = book.find(&args.id)?;
    Ok(book.full(row, ctx))
}

pub(super) fn statistics(db: &Db, ctx: &Context, args: &StatsArgs) -> Done<Value> {
    let book = Book::read(db, ctx)?;
    let days = Days::parse(args.from.as_deref(), args.to.as_deref())?;
    if let Some(id) = args.account_id {
        book.account(id)?;
    }
    let account = args.account_id.or(ctx.account);
    let wanted = args.symbol.as_deref().map(symbol::normalise);
    let rows: Vec<&Row> = closed_in(&book, account, days)
        .filter(|row| wanted.as_ref().is_none_or(|symbol| row.trade.symbol.starts_with(symbol.as_str())))
        .collect();
    let mut answer = overall(&book, &rows, ctx);
    if let (Some(by), Some(fields)) = (args.group_by, answer.as_object_mut()) {
        put(fields, "groups", Some(groups(&book, &rows, by, ctx)));
    }
    Ok(answer)
}

/// The closed trades of an account (`None`: all) that count on one of `days`.
pub(super) fn closed_in(book: &Book, account: Option<i64>, days: Days) -> impl Iterator<Item = &Row> {
    book.rows.iter().filter(move |row| {
        row.trade.is_closed() && account.is_none_or(|id| row.trade.key.account_id == id) && days.holds(row.day())
    })
}

/// The headline figures of `rows`: in R, and in money when the trader allows it.
pub(super) fn overall(book: &Book, rows: &[&Row], ctx: &Context) -> Value {
    let samples: Vec<Sample<'_>> = rows.iter().map(|row| row.sample()).collect();
    let clock = rows.first().map_or_else(|| ctx.clock(None), |row| row.clock);
    let stats = metrics::stats(&samples, 0.0, &[], clock);
    let mut fields = Map::new();
    put(&mut fields, "closed_trades", Some(stats.trades));
    if stats.trades == 0 {
        return Value::Object(fields);
    }
    put(&mut fields, "wins", Some(stats.wins));
    put(&mut fields, "losses", Some(stats.losses));
    put(&mut fields, "breakeven", Some(stats.breakeven));
    put(&mut fields, "win_rate_pct", Some(round(stats.win_rate * 100.0, 1)));
    r_figures(&mut fields, &stats);
    put(&mut fields, "longest_win_streak", Some(stats.max_win_streak));
    put(&mut fields, "longest_loss_streak", Some(stats.max_loss_streak));
    put(&mut fields, "buys", Some(stats.long_trades));
    put(&mut fields, "sells", Some(stats.short_trades));
    put(&mut fields, "trading_days", Some(stats.trading_days));
    if ctx.share.money {
        put(&mut fields, "money", Some(money_figures(book, rows, &stats, Basis::of(&samples))));
    }
    Value::Object(fields)
}

fn r_figures(fields: &mut Map<String, Value>, stats: &Stats) {
    if stats.r_trades == 0 {
        return;
    }
    put(fields, "total_r", Some(round(stats.total_r, 2)));
    put(fields, "average_r", stats.avg_r.map(|r| round(r, 2)));
    put(fields, "profit_factor_r", stats.profit_factor_r.map(|f| round(f, 2)));
    put(fields, "max_drawdown_r", Some(round(stats.max_drawdown_r, 2)));
    if stats.r_trades < stats.trades {
        put(fields, "trades_without_r", Some(stats.trades - stats.r_trades));
    }
}

fn money_figures(book: &Book, rows: &[&Row], stats: &Stats, basis: Basis) -> Value {
    let mut currencies: Vec<&str> = book
        .accounts
        .iter()
        .filter(|account| rows.iter().any(|row| row.trade.key.account_id == account.id))
        .map(|account| account.currency.as_str())
        .filter(|currency| !currency.is_empty())
        .collect();
    currencies.sort_unstable();
    currencies.dedup();
    json!({
        "net": round(stats.net, 2),
        "gross_profit": round(stats.gross_profit, 2),
        "gross_loss": round(stats.gross_loss, 2),
        "profit_factor": stats.profit_factor.map(|f| round(f, 2)),
        "costs": round(stats.commission + stats.swap, 2),
        "trades_with_money": basis.money_trades,
        "currencies": currencies,
    })
}

/// The figures of `rows`, one line per group: calendar groups in order, the others by how many trades.
pub(super) fn groups(book: &Book, rows: &[&Row], by: GroupBy, ctx: &Context) -> Vec<Value> {
    let samples: Vec<Sample<'_>> = rows.iter().map(|row| row.sample()).collect();
    let by_key: HashMap<&TradeKey, &Row> = rows.iter().map(|row| (&row.trade.key, *row)).collect();
    let mut found = metrics::breakdown(
        &samples,
        |sample| by_key.get(&sample.trade.key).map_or_default(|row| keys_of(book, row, by)),
        |(_, label): &(u32, String)| label.clone(),
    );
    if !matches!(by, GroupBy::Weekday | GroupBy::Hour | GroupBy::Day | GroupBy::Month) {
        found.sort_by_key(|group| std::cmp::Reverse(group.trades));
    }
    found.iter().map(|group| group_line(group, ctx)).collect()
}

/// The groups a trade is part of, each with its place among them.
fn keys_of(book: &Book, row: &Row, by: GroupBy) -> Vec<(u32, String)> {
    let one = |label: String| vec![(0, label)];
    let each = |labels: Vec<String>| labels.into_iter().map(|label| (0, label)).collect();
    match by {
        GroupBy::Symbol => one(row.trade.symbol.clone()),
        GroupBy::Side => one(side_word(row.trade.side).to_owned()),
        GroupBy::Setup => one(match book.setup(&row.journal) {
            name if name.is_empty() => playbook::no_setup_label(),
            name => name,
        }),
        GroupBy::Tag => each(book.labels(CatalogKind::Tag, &row.journal.tags)),
        GroupBy::Mistake => each(book.labels(CatalogKind::Mistake, &row.journal.mistakes)),
        GroupBy::Account => {
            let id = row.trade.key.account_id;
            one(book.accounts.iter().find(|a| a.id == id).map_or_else(|| id.to_string(), account_name))
        }
        GroupBy::Weekday => {
            let opened = row.opened();
            vec![(opened.weekday().num_days_from_monday(), opened.format("%A").to_string())]
        }
        // A trade known by its day alone has no hour to be counted under.
        GroupBy::Hour if !row.trade.time_known() => Vec::new(),
        GroupBy::Hour => {
            let hour = row.opened().hour();
            vec![(hour, format!("{hour:02}:00"))]
        }
        GroupBy::Day => one(row.day().to_string()),
        GroupBy::Month => one(row.day().format("%Y-%m").to_string()),
    }
}

fn group_line(group: &Group, ctx: &Context) -> Value {
    let mut fields = Map::new();
    put(&mut fields, "name", Some(group.label.clone()));
    put(&mut fields, "trades", Some(group.trades));
    put(&mut fields, "win_rate_pct", Some(round(group.win_rate() * 100.0, 1)));
    if group.r_trades > 0 {
        put(&mut fields, "total_r", Some(round(group.total_r, 2)));
        put(&mut fields, "average_r", group.avg_r().map(|r| round(r, 2)));
    }
    if ctx.share.money {
        put(&mut fields, "net", Some(round(group.net, 2)));
    }
    Value::Object(fields)
}

pub(super) fn list_options(db: &Db, ctx: &Context) -> Done<Value> {
    let book = Book::read(db, ctx)?;
    let labels = |kind: CatalogKind| -> Vec<&str> { book.options(kind).map(|item| item.label.as_str()).collect() };
    let accounts: Vec<Value> = book
        .accounts
        .iter()
        .map(|account| {
            json!({
                "id": account.id,
                "name": account_name(account),
                "in_view": ctx.account.is_none_or(|id| id == account.id),
                "trades": book.rows.iter().filter(|row| row.trade.key.account_id == account.id).count(),
            })
        })
        .collect();
    let setups: Vec<Value> = book
        .playbooks
        .iter()
        .filter(|setup| !setup.archived)
        .map(|setup| {
            let mut fields = Map::new();
            put(&mut fields, "name", Some(setup.name.clone()));
            if ctx.share.notes {
                put(&mut fields, "description", Some(setup.description.trim()).filter(|text| !text.is_empty()));
            }
            Value::Object(fields)
        })
        .collect();
    Ok(json!({
        "accounts": accounts,
        "setups": setups,
        "tags": labels(CatalogKind::Tag),
        "mistakes": labels(CatalogKind::Mistake),
        "emotions": labels(CatalogKind::Emotion),
        "exit_reasons": labels(CatalogKind::ExitReason),
        "setup_grades": labels(CatalogKind::SetupGrade),
        "markets": labels(CatalogKind::MarketCondition),
        "missed_reasons": labels(CatalogKind::MissedReason),
    }))
}

pub(super) fn day_note(db: &Db, ctx: &Context, args: &DayArgs) -> Done<Value> {
    if !ctx.share.notes {
        return Err(hidden_notes());
    }
    let day = args::day(&args.day)?;
    let note = db.day_note(ctx.account.unwrap_or(0), day)?;
    let mood = db.catalog(CatalogKind::Emotion)?.into_iter().find(|item| item.key == note.mood);
    let mood = mood.map_or(note.mood, |item| item.label);
    Ok(json!({ "day": day.to_string(), "plan": note.plan, "review": note.review, "mood": mood }))
}

/// Said when the trader has not allowed what they wrote to be sent.
pub(super) fn hidden_notes() -> Refusal {
    Refusal::new(format!(
        "the trader has not allowed notes to be sent to the model: they can turn it on in \"{}\"",
        super::prompt::place_of_shares()
    ))
}
