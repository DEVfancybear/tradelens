//! The tools that change the journal, and taking their changes back.

use std::path::Path;

use chrono::NaiveDateTime;
use serde_json::{Value, json};

use super::{
    Before, Change, Context, Deletion, Done, Effect, Field, MissedLine, Refusal, Reply, Stored, Subject, TradeLine,
    args::{self, Clear, DayNoteArgs, DeleteArgs, Moment, Status, TradeArgs, midnight},
    book::Book,
    levels, missed,
};
use crate::{
    attachments::{self, Attachment},
    catalog::CatalogKind,
    db::{Db, DbError},
    legacy::ATTACHMENTS_DIR,
    missed::MissedTrade,
    model::{AccountInfo, JournalEntry, MANUAL_LOGIN, MANUAL_NAME, ManualTrade, TradeKey},
    symbol,
    time::{Clock, stored_now},
};

/// The most stars an execution is rated with.
const MOST_STARS: u8 = 5;

pub(super) fn add_trade(db: &mut Db, ctx: &Context, args: &TradeArgs) -> Done<Reply> {
    if args.id.is_some() || !args.clears().is_empty() {
        return Err(Refusal::new("`id` and `clear` are for update_trade: add_trade makes a new trade"));
    }
    let source = args.from_missed.as_deref().map(|id| missed::named(db, id)).transpose()?;
    let args = &match &source {
        Some(source) => laid_under(args, source),
        None => args.clone(),
    };
    let book = Book::read(db, ctx)?;
    let of_source = source.as_ref().and_then(|source| source.account_id);
    let account = match args.account_id.or(of_source).or(ctx.account) {
        Some(id) => Some(book.account(id)?),
        None => book.accounts.first(),
    };
    let offset = account.and_then(|a| a.server_offset_min);
    let account_id = account.map(|a| a.id);
    let zone = Zone::of(ctx, offset);
    let reasons = ExitKeys::of(&book, args);
    let trade = blank(args)?;
    let (trade, mut notes) = laid_over(&trade, None, args, zone, &reasons)?;
    notes.extend(levels::check(&trade)?);
    if args.allow_duplicate != Some(true)
        && let Some(existing) = levels::duplicate(&book.rows, &trade)
    {
        let refusal = Refusal::new(
            "this trade is already in the journal (the same instrument, side and prices). What the trader has told \
             or sent now goes on that one: call update_trade with its id for the lot, the result, the note, the \
             images. Only if the trader says it is another trade, call add_trade again with allow_duplicate true",
        );
        return Err(refusal.with("existing", book.brief(existing, ctx)));
    }
    if trade.close_time.is_some() && trade.profit.is_none() && trade.result_r.is_none() {
        notes.push("the result is not known: ask the trader for it, in R or in money");
    }
    if source.as_ref().is_some_and(|source| source.reason.is_some() || !source.custom.is_empty()) {
        notes.push(
            "a trade has no reason for being missed, nor the trader's own fields of a missed trade: what it had of \
             those was not copied, and goes when the missed trade is deleted. Tell the trader",
        );
    }
    let mut journal = source.as_ref().map_or_default(|source| JournalEntry {
        playbook_id: source.playbook_id,
        setup_grade: source.setup_grade.clone(),
        notes: source.notes.clone(),
        screenshots: source.screenshots.clone(),
        ..JournalEntry::default()
    });
    write_journal(db, &book, &mut journal, args, ctx)?;
    if journal.exit_reason.is_none() {
        journal.exit_reason = reason_told_by(&trade);
    }
    attachments::append(&mut journal.screenshots, pictures(db, ctx, args.images.as_deref())?);

    let account_id = match account_id {
        Some(id) => id,
        // As the form does: the first trade of an empty journal makes the account of typed trades.
        None => db.upsert_account(&AccountInfo {
            login: MANUAL_LOGIN.to_owned(),
            server: MANUAL_NAME.to_owned(),
            name: MANUAL_NAME.to_owned(),
            ..AccountInfo::default()
        })?,
    };
    let key = db.add_manual_trade(account_id, &trade)?;
    if !journal.is_empty() {
        db.save_journal(&key, &journal)?;
    }
    let after = stored(db, &key)?;
    let book = Book::read(db, ctx)?;
    let row = book.row(&key).ok_or_else(|| Refusal::new("the trade was stored but cannot be read back"))?;
    let change = Change {
        subject: Subject::Added(book.line(row)),
        fields: Vec::new(),
        before: Before::NoTrade { after: Box::new(after), from: source.map(|source| source.id) },
    };
    Ok(changed(json!({ "stored": book.full(row, ctx) }), &notes, change))
}

/// `args` with the prices of the missed trade they leave out; a note is added to the one it has.
fn laid_under(args: &TradeArgs, source: &MissedTrade) -> TradeArgs {
    let mut args = args.clone();
    args.entry = args.entry.or(source.entry);
    args.stop_loss = args.stop_loss.or(source.stop_loss);
    args.take_profit = args.take_profit.or(source.take_profit);
    if args.append_notes.is_none() {
        args.append_notes = args.notes.take();
    }
    args
}

pub(super) fn update_trade(db: &mut Db, ctx: &Context, args: &TradeArgs) -> Done<Reply> {
    let Some(id) = &args.id else { return Err(Refusal::new("`id` says which trade to change: find_trades gives it")) };
    if args.account_id.is_some() || args.from_missed.is_some() {
        return Err(Refusal::new("a trade stays in its account: `account_id` and `from_missed` are for add_trade"));
    }
    let book = Book::read(db, ctx)?;
    let row = book.find(id)?;
    let key = row.trade.key.clone();
    let before = stored(db, &key)?;
    let mut notes = Vec::new();
    let mut journal = before.journal.clone();
    let reasons = ExitKeys::of(&book, args);
    let facts = if args.touches_facts() {
        let Some(base) = &before.facts else {
            return Err(Refusal::new(
                "the prices, times and results of this trade come from the MT5 terminal and cannot be edited; its \
                 setup, tags, mistakes, emotions, notes and images can",
            ));
        };
        let offset = book.account(key.account_id)?.server_offset_min;
        let (next, odd) = laid_over(base, Some(base), args, Zone::of(ctx, offset), &reasons)?;
        notes.extend(odd);
        if base.close_time.is_some() && next.close_time.is_none() {
            // It has not ended after all: the reason it was given for ending is not one.
            journal.exit_reason = None;
        }
        let prices = |t: &ManualTrade| (t.side, t.open_price, t.sl, t.tp);
        if prices(&next) != prices(base) {
            notes.extend(levels::check(&next)?);
        }
        Some(next)
    } else {
        None
    };
    write_journal(db, &book, &mut journal, args, ctx)?;
    if journal.exit_reason.is_none()
        && before.facts.as_ref().is_some_and(|facts| facts.close_time.is_none())
        && let Some(closed) = &facts
    {
        journal.exit_reason = reason_told_by(closed);
    }
    attachments::append(&mut journal.screenshots, pictures(db, ctx, args.images.as_deref())?);

    if let Some(facts) = facts {
        db.update_manual_trade(&key, &facts)?;
    }
    if journal != before.journal {
        db.save_journal(&key, &journal)?;
    }
    let after = stored(db, &key)?;
    let fields = differences(&before, &after);
    let book = Book::read(db, ctx)?;
    let row = book.row(&key).ok_or_else(|| Refusal::new("the trade was stored but cannot be read back"))?;
    let full = book.full(row, ctx);
    if fields.is_empty() {
        return Ok(Reply::read(json!({ "unchanged": "the trade already said that", "trade": full })));
    }
    let change = Change {
        subject: Subject::Edited(book.line(row)),
        fields,
        before: Before::Trade { before: Box::new(before), after: Box::new(after) },
    };
    Ok(changed(json!({ "stored": full }), &notes, change))
}

/// Prepares a deletion: the trader says yes to it in the app.
pub(super) fn ask_to_delete(db: &Db, ctx: &Context, args: &DeleteArgs) -> Done<Reply> {
    let book = Book::read(db, ctx)?;
    let mut trades: Vec<TradeLine> = Vec::new();
    let mut missed_facts: Vec<MissedTrade> = Vec::new();
    for id in &args.ids {
        if missed::is_id(id) {
            let named = missed::named(db, id)?;
            if missed_facts.iter().all(|other| other.id != named.id) {
                missed_facts.push(named);
            }
            continue;
        }
        let named = &book.find(id)?.trade.key;
        // A netting position turned around is several trades of one position, and goes as a whole.
        let goes = |key: &TradeKey| (key.account_id, key.position_id) == (named.account_id, named.position_id);
        for row in book.rows.iter().filter(|row| goes(&row.trade.key)) {
            if trades.iter().all(|other| other.key != row.trade.key) {
                trades.push(book.line(row));
            }
        }
    }
    if trades.is_empty() && missed_facts.is_empty() {
        return Err(Refusal::new("`ids` is empty: find_trades and find_missed_trades give the ids"));
    }
    let missed: Vec<MissedLine> = missed_facts.iter().map(|missed| missed::line(&book, missed)).collect();
    let facts = trades.iter().map(|line| db.manual_trade(&line.key)).collect::<crate::db::Result<Vec<_>>>()?;
    let content = json!({
        "waiting": "nothing is deleted yet: the app is now asking the trader to confirm with a button",
        "trades": trades.len(),
        "missed_trades": missed.len(),
    });
    Ok(Reply { content, effect: Effect::Confirm(Deletion { trades, missed, facts, missed_facts }) })
}

/// Deletes the trades and missed trades the trader said yes to, with their journals and images; returns
/// how many were there. It cannot be undone.
///
/// # Errors
///
/// [`DbError::Invalid`] when a trade is no longer the one the trader was asked about: its facts were edited
/// since, or another journal was put in place; [`DbError::Sqlite`] when the write fails. Nothing is deleted
/// then.
pub fn delete(db: &mut Db, deletion: &Deletion) -> crate::db::Result<usize> {
    let mut keys = Vec::with_capacity(deletion.trades.len());
    for (line, asked) in deletion.trades.iter().zip(&deletion.facts) {
        match (db.manual_trade(&line.key)?, asked) {
            (now, asked) if now == *asked => keys.push(line.key.clone()),
            // Gone already: there is nothing left to delete of it.
            (None, Some(_)) => {}
            _ => return Err(DbError::Invalid(crate::tr!("core.assistant.not_the_same"))),
        }
    }
    let mut missed = Vec::with_capacity(deletion.missed_facts.len());
    for asked in &deletion.missed_facts {
        match db.missed_trade(asked.id)? {
            Some(now) if now == *asked => missed.push(asked.id),
            None => {}
            Some(_) => return Err(DbError::Invalid(crate::tr!("core.assistant.not_the_same"))),
        }
    }
    db.delete_entries(&keys, &missed).map(|deleted| deleted.trades + deleted.missed)
}

pub(super) fn write_day_note(db: &mut Db, ctx: &Context, args: &DayNoteArgs) -> Done<Reply> {
    let day = args::day(&args.day)?;
    let account_id = ctx.account.unwrap_or(0);
    let before = db.day_note(account_id, day)?;
    let append = args.append == Some(true);
    let mut after = before.clone();
    for (slot, given) in [(&mut after.plan, &args.plan), (&mut after.review, &args.review)] {
        let Some(given) = given else { continue };
        if append {
            append_line(slot, given);
        } else if !slot.trim().is_empty() && !ctx.share.notes {
            return Err(overwriting_unseen());
        } else {
            given.trim().clone_into(slot);
        }
    }
    if let Some(mood) = &args.mood {
        let book = Book::read(db, ctx)?;
        after.mood = option_key(db, &book, CatalogKind::Emotion, mood, Unknown::Refuse)?;
    }
    if after == before {
        return Ok(Reply::read(json!({ "unchanged": "the note already said that" })));
    }
    db.save_day_note(account_id, day, &after)?;
    let change = Change {
        subject: Subject::DayNote { account_id, day },
        fields: Vec::new(),
        before: Before::DayNote { before, after },
    };
    Ok(changed(json!({ "stored": { "day": day.to_string() } }), &[], change))
}

/// Takes `change` back: an added trade (or missed trade) is deleted with its journal and images, an
/// edited one is as it was, a day's note too.
///
/// # Errors
///
/// [`DbError::Invalid`] when what was changed has been changed again since, or is gone, and when it was
/// copied from a trade deleted since: taking it back would lose the only copy left;
/// [`DbError::Sqlite`] when the write fails.
pub fn undo(db: &mut Db, change: &Change) -> crate::db::Result<()> {
    let changed_since = || DbError::Invalid(crate::tr!("core.assistant.changed_since"));
    match (&change.subject, &change.before) {
        (Subject::Added(line), Before::NoTrade { after, from }) => {
            if stored(db, &line.key)? != **after {
                return Err(changed_since());
            }
            if let Some(source) = from
                && db.missed_trade(*source)?.is_none()
            {
                return Err(only_copy());
            }
            db.delete_trade(&line.key)?;
        }
        (Subject::Edited(line), Before::Trade { before, after }) => {
            if stored(db, &line.key)? != **after {
                return Err(changed_since());
            }
            if let Some(facts) = before.facts.as_ref().filter(|facts| after.facts.as_ref() != Some(facts)) {
                db.update_manual_trade(&line.key, facts)?;
            }
            if before.journal != after.journal {
                db.save_journal(&line.key, &before.journal)?;
            }
        }
        (Subject::MissedAdded(line), Before::NoMissed { after, from }) => {
            if db.missed_trade(line.id)?.as_ref() != Some(&**after) {
                return Err(changed_since());
            }
            if let Some(source) = from
                && !has_trade(db, source)?
            {
                return Err(only_copy());
            }
            db.delete_missed_trade(line.id)?;
        }
        (Subject::MissedEdited(line), Before::Missed { before, after }) => {
            if db.missed_trade(line.id)?.as_ref() != Some(&**after) {
                return Err(changed_since());
            }
            db.save_missed_trade(before)?;
        }
        (Subject::DayNote { account_id, day }, Before::DayNote { before, after }) => {
            if db.day_note(*account_id, *day)? != *after {
                return Err(changed_since());
            }
            db.save_day_note(*account_id, *day, before)?;
        }
        // A subject is always made with its own kind of `Before`.
        _ => return Err(changed_since()),
    }
    Ok(())
}

fn only_copy() -> DbError {
    DbError::Invalid(crate::tr!("core.assistant.only_copy"))
}

/// Whether the position of `key` still has deals.
fn has_trade(db: &Db, key: &TradeKey) -> crate::db::Result<bool> {
    let deals = db.deals(Some(key.account_id))?;
    Ok(deals.iter().any(|(_, deal)| deal.position_id == key.position_id))
}

pub(super) fn changed(mut content: Value, notes: &[&str], change: Change) -> Reply {
    if !notes.is_empty()
        && let Some(fields) = content.as_object_mut()
    {
        fields.insert("check".to_owned(), json!(notes));
    }
    Reply { content, effect: Effect::Changed(Box::new(change)) }
}

/// The trade as it is stored now; nothing of it when it is gone.
fn stored(db: &Db, key: &TradeKey) -> crate::db::Result<Stored> {
    Ok(Stored { facts: db.manual_trade(key)?, journal: db.journal(key)?.unwrap_or_default() })
}

/// The clock the times of an account are given on, and now on its stored scale.
#[derive(Debug, Clone, Copy)]
struct Zone {
    clock: Clock,
    now: i64,
}

impl Zone {
    fn of(ctx: &Context, server_offset_min: Option<i32>) -> Self {
        Self {
            clock: ctx.clock(server_offset_min),
            now: stored_now(server_offset_min, ctx.local_offset_min, ctx.now_utc_ms),
        }
    }
}

/// The trade `add_trade` starts from: what it cannot do without.
fn blank(args: &TradeArgs) -> Done<ManualTrade> {
    let symbol = args.symbol.as_deref().map(str::trim).filter(|symbol| !symbol.is_empty());
    let Some(symbol) = symbol else { return Err(Refusal::new("`symbol` is missing")) };
    let Some(side) = args.side else { return Err(Refusal::new("`side` is missing: buy or sell")) };
    if args.status.is_none() {
        return Err(Refusal::new("`status` is missing: open while the trade is still running, closed once it ended"));
    }
    if args.opened.is_none() {
        return Err(Refusal::new("`opened` is missing: when the trade was entered, at least its day"));
    }
    Ok(ManualTrade {
        symbol: symbol::normalise(symbol),
        side: side.into(),
        volume: None,
        open_time: 0,
        open_price: None,
        close_time: None,
        close_price: None,
        date_only: false,
        sl: 0.0,
        tp: 0.0,
        profit: None,
        commission: 0.0,
        swap: 0.0,
        result_r: None,
    })
}

/// A time and whether its time of day is known.
type Known = (NaiveDateTime, bool);

/// `trade` with what `args` gives laid over it, and what is worth saying about it. `base` is the
/// trade as stored when it is edited.
fn laid_over(
    trade: &ManualTrade,
    base: Option<&ManualTrade>,
    args: &TradeArgs,
    zone: Zone,
    reasons: &ExitKeys,
) -> Done<(ManualTrade, Vec<&'static str>)> {
    let mut next = trade.clone();
    let mut notes = Vec::new();
    if let Some(symbol) = &args.symbol {
        next.symbol = symbol::normalise(symbol);
    }
    if let Some(side) = args.side {
        next.side = side.into();
    }
    for field in args.clears() {
        match field {
            Clear::Lot => next.volume = None,
            Clear::Entry => next.open_price = None,
            Clear::Exit => next.close_price = None,
            Clear::StopLoss => next.sl = 0.0,
            Clear::TakeProfit => next.tp = 0.0,
            Clear::Profit => next.profit = None,
            Clear::ResultR => next.result_r = None,
            _ => {}
        }
    }
    next.volume = args.lot.or(next.volume);
    next.open_price = args.entry.or(next.open_price);
    next.sl = args.stop_loss.unwrap_or(next.sl);
    next.tp = args.take_profit.unwrap_or(next.tp);
    if next.sl < 0.0 || next.tp < 0.0 {
        return Err(Refusal::new("a stop loss or a take profit is a price: it cannot be negative"));
    }

    let ends = args.closed.is_some() || args.exit.is_some() || args.profit.is_some() || args.result_r.is_some();
    let was_closed = base.is_some_and(|base| base.close_time.is_some());
    let status = match args.status {
        Some(Status::Open) if ends => {
            return Err(Refusal::new("an open trade has no exit, no closing time and no result: is it closed?"));
        }
        Some(status) => status,
        None if ends || was_closed => Status::Closed,
        None => Status::Open,
    };
    if lay_times(&mut next, base, args, zone, status)? == Times::OneOfTwo {
        notes.push("the trade is kept by its days: a time of day needs both `opened` and `closed` to have one");
    }
    if status == Status::Open {
        next.close_price = None;
        next.profit = None;
        (next.commission, next.swap) = (0.0, 0.0);
        next.result_r = None;
        return Ok((next, notes));
    }
    next.close_price = args.exit.or(next.close_price).or_else(|| reasons.level(&next));
    next.profit = args.profit.or(next.profit);
    next.commission = args.commission.unwrap_or(next.commission);
    next.swap = args.swap.unwrap_or(next.swap);
    // The R the prices say follows the prices; one the trader gave stays until they give another.
    let measured = base.is_none_or(|base| base.result_r.is_none() || base.result_r == base.computed_r());
    next.result_r = args.result_r.or_else(|| {
        let without_money = next.profit.is_none();
        if measured && without_money { next.computed_r().or(next.result_r) } else { next.result_r }
    });
    Ok((next, notes))
}

/// How well the times given are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Times {
    /// All of them to the minute, or none.
    Even,
    /// One to the minute and the other only by its day: both are kept by their day.
    OneOfTwo,
}

/// Sets when `next` opened and closed, from what `args` gives and what `base` had.
fn lay_times(
    next: &mut ManualTrade,
    base: Option<&ManualTrade>,
    args: &TradeArgs,
    zone: Zone,
    status: Status,
) -> Done<Times> {
    let had = |time: Option<i64>| -> Option<Known> {
        Some((zone.clock.local(time?), !base.is_some_and(|base| base.date_only)))
    };
    let given = |text: &Option<String>, had: Option<Known>| -> Done<Option<Known>> {
        let Some(text) = text else { return Ok(had) };
        Ok(Some(match (Moment::parse(text)?, had) {
            (Moment::At(at), _) => (at, true),
            // Another day for a trade whose time of day is known keeps that time.
            (Moment::Day(day), Some((was, true))) => (day.and_time(was.time()), true),
            (Moment::Day(day), _) => (midnight(day), false),
        }))
    };
    let missing = || Refusal::new("`opened` is missing: when the trade was entered, at least its day");
    let opened = given(&args.opened, had(base.map(|base| base.open_time)))?.ok_or_else(missing)?;
    let ended = if status == Status::Closed {
        let ended = given(&args.closed, had(base.and_then(|base| base.close_time)))?;
        // A trade told by its day ("thua 1R hôm qua") closed on that day unless told otherwise.
        let same_day = (!opened.1).then_some(opened);
        Some(ended.or(same_day).ok_or_else(|| {
            Refusal::new(match base {
                Some(_) => "`closed` is missing: when the trade ended. Read it from the chart, or ask the trader",
                None => {
                    "`closed` is missing: when the trade ended. Read it from the chart. When no chart shows it and the \
                     trader has not said it, do not ask: give `opened` by its day alone, which stores the trade by \
                     its day, and put the time it was entered at in the note. Say so to the trader"
                }
            })
        })?)
    } else {
        None
    };
    // A trade has a time of day at both ends or at neither: closing one by its day alone would lose the time
    // it was entered at.
    if opened.1 && args.opened.is_none() && ended.is_some_and(|(_, known)| !known) {
        let at = opened.0.format("%H:%M");
        return Err(Refusal::new(format!(
            "`closed` needs a time of day too, because this trade is known to have been entered at {at}: ask the \
             trader when it ended. If they do not know, give `opened` as well, by its day: the trade is then kept \
             by its days, without {at}"
        )));
    }
    let all_known = opened.1 && ended.is_none_or(|(_, known)| known);
    let any_known = opened.1 || ended.is_some_and(|(_, known)| known);
    let stored = |(at, _): Known| zone.clock.server_ms(if all_known { at } else { midnight(at.date()) });
    next.date_only = !all_known;
    next.open_time = stored(opened);
    next.close_time = ended.map(stored);
    for (name, time) in [("opened", Some(next.open_time)), ("closed", next.close_time)] {
        if time.is_some_and(|time| time > zone.now) {
            let now = zone.clock.local(zone.now).format("%Y-%m-%d %H:%M");
            return Err(Refusal::new(format!(
                "`{name}` is later than now ({now}): a chart without a date is from the last day that time had come"
            )));
        }
    }
    if next.close_time.is_some_and(|ended| ended < next.open_time) {
        return Err(Refusal::new("`closed` is before `opened`"));
    }
    Ok(if any_known && !all_known { Times::OneOfTwo } else { Times::Even })
}

/// The exit reasons that say where a trade ended: at its target or at its stop.
#[derive(Debug, Default)]
struct ExitKeys {
    given: Option<String>,
}

impl ExitKeys {
    const TARGET: &'static str = "tp";
    const STOP: &'static str = "sl";

    fn of(book: &Book, args: &TradeArgs) -> Self {
        let given = args.exit_reason.as_deref().and_then(|name| find_option(book, CatalogKind::ExitReason, name));
        Self { given }
    }

    /// The exit price the reason given says: the target's, or the stop's.
    fn level(&self, trade: &ManualTrade) -> Option<f64> {
        let level = match self.given.as_deref()? {
            Self::TARGET => trade.tp,
            Self::STOP => trade.sl,
            _ => return None,
        };
        (level > 0.0).then_some(level)
    }
}

/// The reason the exit price says, when it is exactly the target or the stop.
fn reason_told_by(trade: &ManualTrade) -> Option<String> {
    let exit = trade.close_price?;
    let at = |level: f64| level > 0.0 && (level - exit).abs() < f64::EPSILON * exit.abs();
    let key = if at(trade.tp) {
        ExitKeys::TARGET
    } else if at(trade.sl) {
        ExitKeys::STOP
    } else {
        return None;
    };
    Some(key.to_owned())
}

/// Lays what `args` says of the journal over `journal`.
fn write_journal(db: &mut Db, book: &Book, journal: &mut JournalEntry, args: &TradeArgs, ctx: &Context) -> Done<()> {
    // Asked before anything is emptied: emptying the note and writing another is writing over it.
    if args.notes.is_some() && !journal.notes.trim().is_empty() && !ctx.share.notes {
        return Err(overwriting_unseen());
    }
    for field in args.clears() {
        clear_field(journal, *field);
    }
    if let Some(name) = args.setup.as_deref().map(str::trim) {
        let setup = book.playbooks.iter().find(|setup| setup.name.trim().to_lowercase() == name.to_lowercase());
        journal.playbook_id = setup.map(|setup| setup.id);
        journal.setup = if setup.is_some() { String::new() } else { name.to_owned() };
    }
    let unknown = Unknown::of(args.create_options);
    let mut key = |kind: CatalogKind, name: &str| option_key(db, book, kind, name, unknown);
    if let Some(name) = &args.setup_grade {
        journal.setup_grade = Some(key(CatalogKind::SetupGrade, name)?);
    }
    if let Some(name) = &args.exit_reason {
        journal.exit_reason = Some(key(CatalogKind::ExitReason, name)?);
    }
    if let Some(name) = &args.market {
        journal.market = Some(key(CatalogKind::MarketCondition, name)?);
    }
    if let Some(name) = &args.emotion_before {
        journal.emotion_before = key(CatalogKind::Emotion, name)?;
    }
    if let Some(name) = &args.emotion_after {
        journal.emotion_after = key(CatalogKind::Emotion, name)?;
    }
    for (kind, names, slot) in [
        (CatalogKind::Tag, &args.tags, &mut journal.tags),
        (CatalogKind::Mistake, &args.mistakes, &mut journal.mistakes),
    ] {
        let Some(names) = names else { continue };
        let mut keys: Vec<String> = Vec::with_capacity(names.len());
        for name in names {
            let found = key(kind, name)?;
            if !keys.contains(&found) {
                keys.push(found);
            }
        }
        *slot = keys;
    }
    if let Some(stars) = args.rating {
        if !(1..=MOST_STARS).contains(&stars) {
            return Err(Refusal::new("`rating` is 1 to 5 stars"));
        }
        journal.rating = stars;
    }
    journal.followed_plan = args.followed_plan.or(journal.followed_plan);
    journal.review_later = args.review_later.unwrap_or(journal.review_later);
    if let Some(notes) = &args.notes {
        notes.trim().clone_into(&mut journal.notes);
    }
    if let Some(more) = &args.append_notes {
        append_line(&mut journal.notes, more);
    }
    Ok(())
}

pub(super) fn overwriting_unseen() -> Refusal {
    Refusal::new(
        "there is already a note here that the trader has not allowed to be sent, and writing over it would lose it: \
         append instead",
    )
}

pub(super) fn append_line(text: &mut String, more: &str) {
    let more = more.trim();
    if more.is_empty() {
        return;
    }
    if !text.trim().is_empty() {
        text.truncate(text.trim_end().len());
        text.push('\n');
    }
    text.push_str(more);
}

fn clear_field(journal: &mut JournalEntry, field: Clear) {
    match field {
        Clear::Setup => (journal.playbook_id, journal.setup) = (None, String::new()),
        Clear::SetupGrade => journal.setup_grade = None,
        Clear::ExitReason => journal.exit_reason = None,
        Clear::Market => journal.market = None,
        Clear::Tags => journal.tags.clear(),
        Clear::Mistakes => journal.mistakes.clear(),
        Clear::EmotionBefore => journal.emotion_before.clear(),
        Clear::EmotionAfter => journal.emotion_after.clear(),
        Clear::Rating => journal.rating = 0,
        Clear::FollowedPlan => journal.followed_plan = None,
        Clear::Notes => journal.notes.clear(),
        Clear::Images => journal.screenshots.clear(),
        // Facts of the trade, laid by `laid_over`.
        Clear::Lot
        | Clear::Entry
        | Clear::Exit
        | Clear::StopLoss
        | Clear::TakeProfit
        | Clear::Profit
        | Clear::ResultR => {}
    }
}

/// The key of the option of `kind` a model names by its label (or its key).
fn find_option(book: &Book, kind: CatalogKind, name: &str) -> Option<String> {
    let wanted = name.trim().to_lowercase();
    let named = |item: &&crate::catalog::CatalogItem| item.label.trim().to_lowercase() == wanted || item.key == wanted;
    book.options(kind).find(named).map(|item| item.key.clone())
}

/// What a name the trader has no option of comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unknown {
    /// The model is told which names there are.
    Refuse,
    /// It becomes an option of the trader's.
    Create,
}

impl Unknown {
    /// What the `create_options` of a call asks for.
    pub(super) fn of(create_options: Option<bool>) -> Self {
        if create_options == Some(true) { Self::Create } else { Self::Refuse }
    }
}

/// The key of the option of `kind` named `name`; `unknown` says what a new name comes to.
pub(super) fn option_key(db: &mut Db, book: &Book, kind: CatalogKind, name: &str, unknown: Unknown) -> Done<String> {
    if let Some(key) = find_option(book, kind, name) {
        return Ok(key);
    }
    if unknown == Unknown::Create {
        return Ok(db.add_catalog_label(kind, name)?);
    }
    let there_are: Vec<&str> = book.options(kind).map(|item| item.label.as_str()).collect();
    Err(Refusal::new(format!(
        "the trader has no option named {name:?} in this list: use one of `options`, or call again with \
         create_options true if the trader asked for a new one"
    ))
    .with("options", json!(there_are)))
}

/// Stores the images a call names by their numbers in the data folder.
pub(super) fn pictures(db: &Db, ctx: &Context, numbers: Option<&[usize]>) -> Done<Vec<Attachment>> {
    let numbers = numbers.unwrap_or_default();
    if numbers.is_empty() {
        return Ok(Vec::new());
    }
    let Some(folder) = db.path().and_then(Path::parent) else {
        return Err(Refusal::new("images cannot be kept: this journal has no folder on disk"));
    };
    let store = folder.join(ATTACHMENTS_DIR);
    let mut kept = Vec::with_capacity(numbers.len());
    for &number in numbers {
        let picture = number.checked_sub(1).and_then(|index| ctx.pictures.get(index)).ok_or_else(|| {
            Refusal::new(format!(
                "there is no image {number}: the trader sent {} in this conversation, counted from 1",
                ctx.pictures.len()
            ))
        })?;
        kept.push(attachments::import_bytes(&picture.name, &picture.bytes, &store, ctx.now_utc_ms)?);
    }
    Ok(kept)
}

/// What differs between two states of a trade, in the order the forms show it.
fn differences(before: &Stored, after: &Stored) -> Vec<Field> {
    let mut fields = Vec::new();
    let mut note = |field: Field, differs: bool| {
        if differs {
            fields.push(field);
        }
    };
    if let (Some(a), Some(b)) = (&before.facts, &after.facts) {
        let ends = a.close_time.is_some() == b.close_time.is_some();
        note(Field::Symbol, a.symbol != b.symbol);
        note(Field::Side, a.side != b.side);
        note(Field::Status, !ends);
        note(Field::Opened, a.open_time != b.open_time || a.date_only != b.date_only);
        note(Field::Closed, ends && a.close_time != b.close_time);
        note(Field::Lot, a.volume != b.volume);
        note(Field::Entry, a.open_price != b.open_price);
        note(Field::Exit, a.close_price != b.close_price);
        note(Field::StopLoss, a.sl.to_bits() != b.sl.to_bits());
        note(Field::TakeProfit, a.tp.to_bits() != b.tp.to_bits());
        // A closed trade whose money is not known is stored with none made, which is no change of it.
        let money = |t: &ManualTrade| (t.profit.unwrap_or(0.0).to_bits(), t.commission.to_bits(), t.swap.to_bits());
        note(Field::Money, money(a) != money(b));
        note(Field::ResultR, a.result_r != b.result_r);
    }
    let (a, b) = (&before.journal, &after.journal);
    note(Field::Setup, (a.playbook_id, &a.setup) != (b.playbook_id, &b.setup));
    note(Field::Tags, a.tags != b.tags);
    note(Field::Mistakes, a.mistakes != b.mistakes);
    note(Field::Emotions, (&a.emotion_before, &a.emotion_after) != (&b.emotion_before, &b.emotion_after));
    note(Field::Grades, (a.rating, &a.setup_grade) != (b.rating, &b.setup_grade));
    note(Field::ExitReason, a.exit_reason != b.exit_reason);
    note(Field::Market, a.market != b.market);
    note(Field::FollowedPlan, a.followed_plan != b.followed_plan);
    note(Field::ReviewLater, a.review_later != b.review_later);
    note(Field::Notes, a.notes != b.notes);
    note(Field::Images, a.screenshots != b.screenshots);
    fields
}
