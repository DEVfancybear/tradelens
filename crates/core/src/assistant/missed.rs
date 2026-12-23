//! The tools on missed trades: setups the trader saw and did not take.
//!
//! A missed trade is named `missed:<row id>`, so that its id is never taken for a trade's. Its time is on
//! the trader's own clock, as on its page, whichever clock trades are read on.

use chrono::{NaiveDateTime, NaiveTime};
use serde_json::{Map, Value, json};

use super::{
    Before, Change, Context, Done, Field, MissedLine, Refusal, Reply, Subject,
    args::{ClearMissed, FindMissedArgs, MissedArgs, Moment},
    book::{Book, Row, put, round, side_word},
    levels,
    read::{Days, FOUND, FOUND_MOST, same_text},
    write::{Unknown, append_line, changed, option_key, overwriting_unseen, pictures},
};
use crate::{
    attachments,
    catalog::{CatalogKind, CustomValues},
    db::Db,
    missed::{self, MissedTrade},
    model::{Account, JournalEntry, Side},
    symbol,
    time::{TimeDisplay, naive, to_ms},
};

/// What the ids of missed trades start with.
const PREFIX: &str = "missed:";
const MINUTE_MS: i64 = 60_000;

/// Whether `id` names a missed trade rather than a trade.
pub(super) fn is_id(id: &str) -> bool {
    id.trim().starts_with(PREFIX)
}

/// The missed trade a model names by its id.
pub(super) fn named(db: &Db, id: &str) -> Done<MissedTrade> {
    let row = id.trim().strip_prefix(PREFIX).and_then(|row| row.parse().ok());
    let found = row.map(|row| db.missed_trade(row)).transpose()?.flatten();
    found.ok_or_else(|| {
        Refusal::new(format!("there is no missed trade with id {id:?}: find_missed_trades gives the ids"))
    })
}

/// The missed trade in one line, for the trader.
pub(super) fn line(book: &Book, missed: &MissedTrade) -> MissedLine {
    let account = book.accounts.iter().find(|account| Some(account.id) == missed.account_id);
    MissedLine {
        id: missed.id,
        account: account.filter(|_| book.accounts.len() > 1).map(Account::title),
        symbol: missed.symbol.clone(),
        side: missed.side,
        seen: naive(missed.seen_at),
        entry: missed.entry,
        stop_loss: missed.stop_loss,
        take_profit: missed.take_profit,
        outcome: missed.outcome_price,
        would_be_r: missed.would_be_r(),
        reason: missed.reason.as_deref().map(|key| book.label(CatalogKind::MissedReason, key)),
        images: missed.screenshots.len(),
    }
}

/// A missed trade as the model is given it.
fn full(book: &Book, missed: &MissedTrade, ctx: &Context) -> Value {
    let line = line(book, missed);
    let mut fields = Map::new();
    put(&mut fields, "id", Some(format!("{PREFIX}{}", line.id)));
    put(&mut fields, "symbol", Some(line.symbol));
    put(&mut fields, "side", Some(side_word(line.side)));
    put(&mut fields, "seen", Some(line.seen.format("%Y-%m-%d %H:%M").to_string()));
    put(&mut fields, "entry", line.entry);
    put(&mut fields, "stop_loss", line.stop_loss);
    put(&mut fields, "take_profit", line.take_profit);
    put(&mut fields, "outcome_price", line.outcome);
    put(&mut fields, "would_be_r", line.would_be_r.map(|r| round(r, 2)));
    put(&mut fields, "setup", setup_name(book, missed));
    put(&mut fields, "reason", line.reason);
    put(&mut fields, "images", (line.images > 0).then_some(line.images));
    put(&mut fields, "account_id", missed.account_id);
    let notes = missed.notes.trim();
    if ctx.share.notes {
        put(&mut fields, "notes", (!notes.is_empty()).then_some(notes));
    } else if !notes.is_empty() {
        put(&mut fields, "notes_hidden", Some(true));
    }
    Value::Object(fields)
}

fn setup_name(book: &Book, missed: &MissedTrade) -> Option<String> {
    let id = missed.playbook_id?;
    book.playbooks.iter().find(|setup| setup.id == id).map(|setup| setup.name.clone())
}

pub(super) fn find_missed_trades(db: &Db, ctx: &Context, args: &FindMissedArgs) -> Done<Value> {
    let book = Book::read(db, ctx)?;
    let days = Days::parse(args.from.as_deref(), args.to.as_deref())?;
    if let Some(id) = args.account_id {
        book.account(id)?;
    }
    let account = args.account_id.or(ctx.account);
    let wanted = args.symbol.as_deref().map(symbol::normalise);
    let named = |name: Option<String>, wanted: &Option<String>| {
        wanted.as_ref().is_none_or(|wanted| name.is_some_and(|name| same_text(&name, wanted)))
    };
    let reason = |missed: &MissedTrade| missed.reason.as_deref().map(|key| book.label(CatalogKind::MissedReason, key));
    let found: Vec<MissedTrade> = db
        .missed_trades(i64::MIN, i64::MAX)?
        .into_iter()
        .filter(|missed| {
            // One without an account belongs to every view, as on its page.
            account.is_none_or(|id| missed.account_id.is_none_or(|own| own == id))
                && wanted.as_ref().is_none_or(|symbol| missed.symbol.starts_with(symbol.as_str()))
                && args.side.is_none_or(|side| missed.side == Side::from(side))
                && days.holds(naive(missed.seen_at).date())
                && named(setup_name(&book, missed), &args.setup)
                && named(reason(missed), &args.reason)
        })
        .collect();
    let summary = missed::summarise(&found);
    let by_reason: Vec<Value> = summary
        .by_reason
        .iter()
        .map(|(key, count, r)| {
            let name = (!key.is_empty()).then(|| book.label(CatalogKind::MissedReason, key));
            json!({ "reason": name, "count": count, "would_be_r": round(*r, 2) })
        })
        .collect();
    let limit = args.limit.unwrap_or(FOUND).clamp(1, FOUND_MOST);
    let shown: Vec<Value> = found.iter().take(limit).map(|missed| full(&book, missed, ctx)).collect();
    Ok(json!({
        "found": found.len(),
        "shown": shown.len(),
        "order": "newest first",
        "r_of_the_ones_that_would_have_won": round(summary.r_missed, 2),
        "r_of_the_ones_that_would_have_lost": round(-summary.r_avoided, 2),
        "by_reason": by_reason,
        "missed_trades": shown,
    }))
}

pub(super) fn add_missed_trade(db: &mut Db, ctx: &Context, args: &MissedArgs) -> Done<Reply> {
    if args.id.is_some() || !args.clears().is_empty() {
        return Err(Refusal::new(
            "`id` and `clear` are for update_missed_trade: add_missed_trade makes a new missed trade",
        ));
    }
    let book = Book::read(db, ctx)?;
    let source = args.from_trade.as_deref().map(|id| book.find(id)).transpose()?;
    let mut args = args.clone();
    let mut notes = Vec::new();
    let (mut missed, had) = match source {
        Some(row) => {
            if args.append_notes.is_none() {
                // Beside the note that comes along, not in its place.
                args.append_notes = args.notes.take();
            }
            if leaves_something(&row.journal) {
                notes.push(
                    "a missed trade has no tags, mistakes, emotions, exit reason, rating, plan, checklist or setup \
                     outside the list: what the trade has of those was not copied, and goes when the trade is \
                     deleted. Tell the trader",
                );
            }
            copied(row, ctx)
        }
        None => blank(&args, ctx)?,
    };
    missed.account_id = args.account_id.or(missed.account_id).or(ctx.account);
    if let Some(id) = missed.account_id {
        book.account(id)?;
    }
    if source.is_none() {
        match args.seen.as_deref().map(Moment::parse).transpose()? {
            None => notes.push("`seen` was not given, so it is stored as seen now"),
            Some(Moment::Day(_)) => notes.push("no time of day was given, so it is stored at 00:00"),
            Some(Moment::At(_)) => {}
        }
    }
    lay_over(db, &book, &mut missed, had, &args, ctx)?;
    notes.extend(levels::check_missed(&missed)?);
    if args.allow_duplicate != Some(true) {
        let known = db.missed_trades(i64::MIN, i64::MAX)?;
        if let Some(existing) = levels::missed_duplicate(&known, &missed) {
            let refusal = Refusal::new(
                "this one is already among the missed trades (the same instrument, side and prices). What the trader \
                 has told or sent now goes on that one: call update_missed_trade with its id for the reason, the \
                 note, the images. Only if the trader says it is another one, call add_missed_trade again with \
                 allow_duplicate true",
            );
            return Err(refusal.with("existing", full(&book, existing, ctx)));
        }
    }
    attachments::append(&mut missed.screenshots, pictures(db, ctx, args.images.as_deref())?);
    let from = source.map(|row| row.trade.key.clone());
    let after = stored(db, &missed)?;
    let book = Book::read(db, ctx)?;
    let change = Change {
        subject: Subject::MissedAdded(line(&book, &after)),
        fields: Vec::new(),
        before: Before::NoMissed { after: Box::new(after.clone()), from },
    };
    Ok(changed(json!({ "stored": full(&book, &after, ctx) }), &notes, change))
}

pub(super) fn update_missed_trade(db: &mut Db, ctx: &Context, args: &MissedArgs) -> Done<Reply> {
    let Some(id) = &args.id else {
        return Err(Refusal::new("`id` says which missed trade to change: find_missed_trades gives it"));
    };
    if args.account_id.is_some() || args.from_trade.is_some() {
        return Err(Refusal::new("`account_id` and `from_trade` are for add_missed_trade"));
    }
    let before = named(db, id)?;
    // Asked before anything is emptied: emptying the note and writing another is writing over it.
    if args.notes.is_some() && !before.notes.trim().is_empty() && !ctx.share.notes {
        return Err(overwriting_unseen());
    }
    let book = Book::read(db, ctx)?;
    let mut next = before.clone();
    for field in args.clears() {
        clear_field(&mut next, *field);
    }
    let had = naive(before.seen_at).time();
    lay_over(db, &book, &mut next, had, args, ctx)?;
    let prices = |m: &MissedTrade| (m.side, m.entry, m.stop_loss, m.take_profit, m.outcome_price);
    let notes = if prices(&next) == prices(&before) { Vec::new() } else { levels::check_missed(&next)? };
    attachments::append(&mut next.screenshots, pictures(db, ctx, args.images.as_deref())?);
    let fields = differences(&before, &next);
    if fields.is_empty() {
        let same = full(&book, &before, ctx);
        return Ok(Reply::read(json!({ "unchanged": "the missed trade already said that", "missed_trade": same })));
    }
    let after = stored(db, &next)?;
    let book = Book::read(db, ctx)?;
    let content = json!({ "stored": full(&book, &after, ctx) });
    let change = Change {
        subject: Subject::MissedEdited(line(&book, &after)),
        fields,
        before: Before::Missed { before: Box::new(before), after: Box::new(after) },
    };
    Ok(changed(content, &notes, change))
}

/// Stores `missed` and reads it back.
fn stored(db: &mut Db, missed: &MissedTrade) -> Done<MissedTrade> {
    let id = db.save_missed_trade(missed)?;
    db.missed_trade(id)?.ok_or_else(|| Refusal::new("the missed trade was stored but cannot be read back"))
}

/// A missed trade and the time of day it keeps when only another day is given.
type Timed = (MissedTrade, NaiveTime);

/// The missed trade `add_missed_trade` starts from: what it cannot do without, seen now.
fn blank(args: &MissedArgs, ctx: &Context) -> Done<Timed> {
    let symbol = args.symbol.as_deref().map(str::trim).filter(|symbol| !symbol.is_empty());
    let Some(symbol) = symbol else { return Err(Refusal::new("`symbol` is missing")) };
    let Some(side) = args.side else { return Err(Refusal::new("`side` is missing: buy or sell")) };
    let now = to_ms(ctx.now());
    let missed = MissedTrade {
        id: 0,
        account_id: None,
        symbol: symbol.to_owned(),
        side: side.into(),
        seen_at: now - now.rem_euclid(MINUTE_MS),
        playbook_id: None,
        setup_grade: None,
        reason: None,
        entry: None,
        stop_loss: None,
        take_profit: None,
        outcome_price: None,
        notes: String::new(),
        screenshots: Vec::new(),
        custom: CustomValues::new(),
    };
    Ok((missed, NaiveTime::MIN))
}

/// The missed trade that the trade of `row` was, with its note and images.
fn copied(row: &Row, ctx: &Context) -> Timed {
    let (trade, journal) = (&row.trade, &row.journal);
    let level = |value: f64| (value > 0.0).then_some(value);
    let seen = TimeDisplay::Local.clock(row.server_offset_min, ctx.local_offset_min).local(trade.open_time);
    let missed = MissedTrade {
        id: 0,
        account_id: Some(trade.key.account_id),
        symbol: trade.symbol.clone(),
        side: trade.side,
        seen_at: to_ms(seen),
        playbook_id: journal.playbook_id,
        setup_grade: journal.setup_grade.clone(),
        reason: None,
        entry: level(trade.open_price),
        stop_loss: level(trade.sl),
        take_profit: level(trade.tp),
        outcome_price: trade.close_price.and_then(level),
        notes: journal.notes.clone(),
        screenshots: journal.screenshots.clone(),
        custom: CustomValues::new(),
    };
    (missed, seen.time())
}

/// Whether the journal of a trade says something [`copied`] has no place for.
fn leaves_something(journal: &JournalEntry) -> bool {
    let rest = JournalEntry {
        playbook_id: None,
        setup_grade: None,
        notes: String::new(),
        screenshots: Vec::new(),
        ..journal.clone()
    };
    !rest.is_empty()
}

/// Lays what `args` gives over `missed`, its images aside; `had` is the time of day another day keeps.
fn lay_over(
    db: &mut Db,
    book: &Book,
    missed: &mut MissedTrade,
    had: NaiveTime,
    args: &MissedArgs,
    ctx: &Context,
) -> Done<()> {
    if let Some(symbol) = args.symbol.as_deref().map(str::trim).filter(|symbol| !symbol.is_empty()) {
        missed.symbol = symbol::normalise(symbol);
    }
    if let Some(side) = args.side {
        missed.side = side.into();
    }
    if let Some(seen) = &args.seen {
        let at: NaiveDateTime = match Moment::parse(seen)? {
            Moment::At(at) => at,
            Moment::Day(day) => day.and_time(had),
        };
        if at > ctx.now() {
            let now = ctx.now().format("%Y-%m-%d %H:%M");
            return Err(Refusal::new(format!(
                "`seen` is later than now ({now}): a chart without a date is from the last day that time had come"
            )));
        }
        missed.seen_at = to_ms(at);
    }
    for (slot, given) in [
        (&mut missed.entry, args.entry),
        (&mut missed.stop_loss, args.stop_loss),
        (&mut missed.take_profit, args.take_profit),
        (&mut missed.outcome_price, args.outcome_price),
    ] {
        if given.is_some_and(|price| price <= 0.0) {
            return Err(Refusal::new("a price is more than 0: leave out the ones that are not known"));
        }
        *slot = given.or(*slot);
    }
    if let Some(name) = &args.setup {
        let setup = book.playbooks.iter().find(|setup| same_text(&setup.name, name)).ok_or_else(|| {
            let there_are: Vec<&str> =
                book.playbooks.iter().filter(|setup| !setup.archived).map(|setup| setup.name.as_str()).collect();
            Refusal::new(format!(
                "the trader has no setup named {name:?}, and a missed trade only takes one of `options`: leave it out, \
                 or put the name in the note"
            ))
            .with("options", json!(there_are))
        })?;
        missed.playbook_id = Some(setup.id);
    }
    if let Some(name) = &args.reason {
        let unknown = Unknown::of(args.create_options);
        missed.reason = Some(option_key(db, book, CatalogKind::MissedReason, name, unknown)?);
    }
    if let Some(notes) = &args.notes {
        notes.trim().clone_into(&mut missed.notes);
    }
    if let Some(more) = &args.append_notes {
        append_line(&mut missed.notes, more);
    }
    Ok(())
}

fn clear_field(missed: &mut MissedTrade, field: ClearMissed) {
    match field {
        ClearMissed::Entry => missed.entry = None,
        ClearMissed::StopLoss => missed.stop_loss = None,
        ClearMissed::TakeProfit => missed.take_profit = None,
        ClearMissed::OutcomePrice => missed.outcome_price = None,
        ClearMissed::Setup => missed.playbook_id = None,
        ClearMissed::Reason => missed.reason = None,
        ClearMissed::Notes => missed.notes.clear(),
        ClearMissed::Images => missed.screenshots.clear(),
    }
}

/// What differs between two states of a missed trade, in the order its form shows it.
fn differences(a: &MissedTrade, b: &MissedTrade) -> Vec<Field> {
    [
        (Field::Symbol, a.symbol != b.symbol),
        (Field::Side, a.side != b.side),
        (Field::Seen, a.seen_at != b.seen_at),
        (Field::Entry, a.entry != b.entry),
        (Field::StopLoss, a.stop_loss != b.stop_loss),
        (Field::TakeProfit, a.take_profit != b.take_profit),
        (Field::Outcome, a.outcome_price != b.outcome_price),
        (Field::Setup, a.playbook_id != b.playbook_id),
        (Field::MissedReason, a.reason != b.reason),
        (Field::Notes, a.notes != b.notes),
        (Field::Images, a.screenshots != b.screenshots),
    ]
    .into_iter()
    .filter_map(|(field, differs)| differs.then_some(field))
    .collect()
}
