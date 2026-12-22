//! What the one-off texts are written from: a week or a month, and one trade.

use std::collections::BTreeSet;

use chrono::{Duration, NaiveDate};
use serde_json::{Map, Value, json};

use super::{
    Context,
    args::GroupBy,
    book::{Book, Row, put, round},
    read::{self, Days},
};
use crate::{
    db::{Db, DbError, Result},
    model::TradeKey,
    review::Period,
    time::to_ms,
};

/// How many notes of a period are given, and how much of each.
const NOTES: usize = 20;
const NOTE_CHARS: usize = 400;

/// The figures of the period holding `day`, for a summary of it; `None` when no trade closed in it.
/// Notes are in it only when the trader shares them, money too.
///
/// # Errors
///
/// [`DbError`] when a read fails.
pub fn period_facts(db: &Db, ctx: &Context, period: Period, day: NaiveDate) -> Result<Option<Value>> {
    let book = read_book(db, ctx)?;
    let (first, last) = period.bounds(day);
    let rows: Vec<&Row> = read::closed_in(&book, ctx.account, days(first, last)).collect();
    if rows.is_empty() {
        return Ok(None);
    }
    let (before_first, before_last) = period.bounds(first - Duration::days(1));
    let before: Vec<&Row> = read::closed_in(&book, ctx.account, days(before_first, before_last)).collect();
    let mut facts = Map::new();
    put(&mut facts, "period", Some(period.name()));
    put(&mut facts, "from", Some(first.to_string()));
    put(&mut facts, "to", Some(last.to_string()));
    put(&mut facts, "figures", Some(read::overall(&book, &rows, ctx)));
    put(&mut facts, "period_before", Some(read::overall(&book, &before, ctx)));
    for (name, by) in [
        ("by_setup", GroupBy::Setup),
        ("by_symbol", GroupBy::Symbol),
        ("by_mistake", GroupBy::Mistake),
        ("by_weekday", GroupBy::Weekday),
    ] {
        put(&mut facts, name, Some(read::groups(&book, &rows, by, ctx)).filter(|groups| !groups.is_empty()));
    }
    let start = to_ms(super::args::midnight(first));
    let end = to_ms(super::args::midnight(last + Duration::days(1))) - 1;
    let missed: Vec<_> = db
        .missed_trades(start, end)?
        .into_iter()
        .filter(|m| ctx.account.is_none_or(|id| m.account_id.is_none_or(|own| own == id)))
        .collect();
    if !missed.is_empty() {
        let would_be: f64 = missed.iter().filter_map(crate::missed::MissedTrade::would_be_r).sum();
        put(&mut facts, "missed_setups", Some(json!({ "count": missed.len(), "would_be_r": round(would_be, 2) })));
    }
    if ctx.share.notes {
        let notes: Vec<Value> = rows
            .iter()
            .filter(|row| !row.journal.notes.trim().is_empty())
            .take(NOTES)
            .map(|row| {
                json!({
                    "trade": format!("{} {}", row.trade.symbol, row.day()),
                    "result_r": row.r.map(|r| round(r, 2)),
                    "note": shortened(&row.journal.notes),
                })
            })
            .collect();
        put(&mut facts, "notes", Some(notes).filter(|notes| !notes.is_empty()));
    }
    Ok(Some(Value::Object(facts)))
}

/// One trade with what the trader wrote about it, the rules of its setup, and how trades like it have
/// gone, for a comment on it.
///
/// # Errors
///
/// [`DbError::Invalid`] when the trade is gone; [`DbError`] when a read fails.
pub fn trade_facts(db: &Db, ctx: &Context, key: &TradeKey) -> Result<Value> {
    let book = read_book(db, ctx)?;
    let row = book.row(key).ok_or_else(|| DbError::Invalid(crate::tr!("core.manual.not_found")))?;
    let mut facts = Map::new();
    put(&mut facts, "trade", Some(book.full(row, ctx)));
    if ctx.share.notes
        && let Some(setup) = row.journal.playbook_id.and_then(|id| book.playbooks.iter().find(|p| p.id == id))
    {
        let rules = json!({
            "description": shortened(&setup.description),
            "entry_rules": setup.entry_rules,
            "exit_rules": setup.exit_rules,
            "invalid_when": shortened(&setup.invalidation),
        });
        put(&mut facts, "setup_rules", Some(rules));
    }
    // The trades to compare with: closed, of the same account, this one aside.
    let account = Some(key.account_id);
    let all = Days { from: None, to: None };
    let others: Vec<&Row> = read::closed_in(&book, account, all).filter(|other| other.trade.key != *key).collect();
    let alike = |test: &dyn Fn(&Row) -> bool| -> Option<Value> {
        let like: Vec<&Row> = others.iter().copied().filter(|other| test(other)).collect();
        (!like.is_empty()).then(|| read::overall(&book, &like, ctx))
    };
    put(&mut facts, "other_trades_of_symbol", alike(&|other| other.trade.symbol == row.trade.symbol));
    let setup = book.setup(&row.journal);
    if !setup.is_empty() {
        put(&mut facts, "other_trades_of_setup", alike(&|other| book.setup(&other.journal) == setup));
    }
    let mistakes: BTreeSet<&String> = row.journal.mistakes.iter().collect();
    if !mistakes.is_empty() {
        let shares = |other: &Row| other.journal.mistakes.iter().any(|key| mistakes.contains(key));
        put(&mut facts, "other_trades_with_same_mistakes", alike(&shares));
    }
    Ok(Value::Object(facts))
}

fn read_book(db: &Db, ctx: &Context) -> Result<Book> {
    Book::read(db, ctx).map_err(|refusal| DbError::Invalid(refusal.message))
}

fn days(from: NaiveDate, to: NaiveDate) -> Days {
    Days { from: Some(from), to: Some(to) }
}

fn shortened(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= NOTE_CHARS {
        return text.to_owned();
    }
    text.chars().take(NOTE_CHARS).chain(['…']).collect()
}
