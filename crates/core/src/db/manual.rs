//! Trades the trader owns: typed in, imported from their own journal, edited afterwards, and
//! deleted. A trade of the terminal can be deleted too, but its facts are the terminal's and
//! stay as reported.

use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

use rusqlite::{Connection, TransactionBehavior};

use super::{
    DEAL_COLUMNS, Db, DbError, MANUAL_SOURCE, Result, deal_from_row_at, enum_name, journal_document, journal_on,
    save_journal_on, sync, views, write_deal, write_index,
};
use crate::legacy::ATTACHMENTS_DIR;
use crate::missed::MissedTrade;
use crate::model::{Deal, DealEntry, DealKind, JOURNAL_TICKET_BASE, JournalEntry, ManualTrade, Origin, Side, TradeKey};
use crate::search::DocKind;
use crate::symbol;
use crate::sync::entity;

/// The lot a trade that has none is stored with: a placeholder, marked by [`crate::Gaps::VOLUME`].
const PLACEHOLDER_VOLUME: f64 = 1.0;

/// When the tickets of hand-entered trades start to count: 2025-01-01, in Unix seconds.
const TICKETS_FROM_SECS: i64 = 1_735_689_600;
/// How many trades one second has tickets for: what tells apart two devices that add a trade in the same
/// second.
const TRADES_PER_SECOND: i64 = 512;
/// The last second with tickets of its own (2042), half of the range up to [`JOURNAL_TICKET_BASE`]: with a
/// clock past it, trades are numbered on from the last one.
const LAST_TICKET_SECOND: i64 = JOURNAL_TICKET_BASE / (4 * TRADES_PER_SECOND);

/// What deleting trades removed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Deleted {
    /// How many of the trades asked for were there.
    pub trades: usize,
    /// How many of the missed trades asked for were there.
    pub missed: usize,
    /// Images of the deleted journals and missed trades that no journal, missed trade or setup uses any more, as paths
    /// relative to the data folder's `attachments/`; their files are removed.
    pub unused_images: Vec<String>,
}

/// The deals of a trade that has exactly one entry and at most one exit, as stored.
struct Parts {
    entry: Deal,
    /// The exit and what wrote it; `None` while the trade is still open.
    exit: Option<(Deal, String)>,
    origin: Origin,
    entry_source: String,
}

impl Parts {
    /// The trade as the form for it shows it.
    fn to_manual(&self) -> ManualTrade {
        let entry = &self.entry;
        // A price that was not given is stored as 0, each at its own end: a trade closed without its exit
        // price keeps the price it was entered at.
        let price = |value: f64| (value > 0.0).then_some(value);
        let volume = (!entry.gaps.has(crate::Gaps::VOLUME) && entry.volume > 0.0).then_some(entry.volume);
        let side = if entry.kind == DealKind::Buy { Side::Long } else { Side::Short };
        let Some((exit, _)) = &self.exit else {
            return ManualTrade {
                symbol: entry.symbol.clone(),
                side,
                volume,
                open_time: entry.time_msc,
                open_price: price(entry.price),
                close_time: None,
                close_price: None,
                date_only: entry.gaps.has(crate::Gaps::TIME),
                sl: entry.sl,
                tp: entry.tp,
                profit: None,
                commission: 0.0,
                swap: 0.0,
                result_r: None,
            };
        };
        let money = exit.result_r.is_none() || exit.profit + entry.profit != 0.0;
        ManualTrade {
            symbol: entry.symbol.clone(),
            side,
            volume,
            open_time: entry.time_msc,
            open_price: price(entry.price),
            close_time: Some(exit.time_msc),
            close_price: price(exit.price),
            date_only: entry.gaps.closed_by(entry.price, exit).has(crate::Gaps::TIME),
            // The entry's, as the trade shows them (`trades::build_trades`).
            sl: entry.sl,
            tp: entry.tp,
            profit: money.then_some(exit.profit + entry.profit),
            commission: if money { entry.commission + exit.commission + entry.fee + exit.fee } else { 0.0 },
            swap: if money { entry.swap + exit.swap } else { 0.0 },
            result_r: exit.result_r,
        }
    }
}

/// The deals of the position, ordered as the trade is built; `None` when there are none.
fn position_deals(conn: &Connection, key: &TradeKey) -> Result<Vec<(Deal, String)>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {DEAL_COLUMNS}, source FROM deals
         WHERE account_id = ?1 AND (position_id = ?2 OR (position_id = 0 AND ticket = ?2))
         ORDER BY time_msc, ticket"
    ))?;
    let rows = stmt.query_map(rusqlite::params![key.account_id, key.position_id], |r| {
        Ok((deal_from_row_at(r, 0)?, r.get::<_, String>(21)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The deals of the trade, `Ok(None)` when it has none, and an error in the trader's language when it
/// is not made of one entry and at most one exit.
fn load_parts(conn: &Connection, key: &TradeKey) -> Result<Option<Parts>> {
    let deals: Vec<(Deal, String)> =
        position_deals(conn, key)?.into_iter().filter(|(deal, _)| deal.kind.is_trade()).collect();
    if deals.is_empty() {
        return Ok(None);
    }
    let many = || DbError::Invalid(crate::tr!("core.manual.many_deals"));
    let enters = |deal: &Deal| matches!(deal.entry, DealEntry::In | DealEntry::None);
    let exits = |deal: &Deal| matches!(deal.entry, DealEntry::Out | DealEntry::OutBy);
    let (entry, exit) = match deals.as_slice() {
        [only] if enters(&only.0) => (only, None),
        [first, second] if enters(&first.0) && exits(&second.0) => (first, Some(second)),
        [first, second] if exits(&first.0) && enters(&second.0) => (second, Some(first)),
        _ => return Err(many()),
    };
    // One source decides: a trade is never half the trader's and half the terminal's.
    let owned = |source: &str| Origin::of_source(source).is_editable();
    let origin = if owned(&entry.1) && exit.is_none_or(|exit| owned(&exit.1)) {
        Origin::of_source(&entry.1)
    } else {
        Origin::Mt5
    };
    Ok(Some(Parts { entry: entry.0.clone(), exit: exit.cloned(), origin, entry_source: entry.1.clone() }))
}

/// `trade` as it will be stored, or what is wrong with it.
fn checked(trade: &ManualTrade) -> Result<ManualTrade> {
    // No field is required; what is given must still make sense.
    let symbol = symbol::normalise(&trade.symbol);
    for (label, value) in [
        ("core.manual.volume", trade.volume),
        ("core.manual.open_price", trade.open_price),
        ("core.manual.close_price", trade.close_price),
    ] {
        if value.is_some_and(|v| !(v.is_finite() && v > 0.0)) {
            return Err(DbError::Invalid(crate::tr!("core.manual.must_be_positive", label = crate::tr!(label))));
        }
    }
    for (label, value) in [
        ("core.manual.stop_loss", Some(trade.sl)),
        ("core.manual.take_profit", Some(trade.tp)),
        ("core.manual.result_r", trade.result_r),
    ] {
        if value.is_some_and(|v| !v.is_finite()) {
            return Err(DbError::Invalid(crate::tr!("core.manual.must_be_number", label = crate::tr!(label))));
        }
    }
    if [trade.profit, Some(trade.commission), Some(trade.swap)].iter().flatten().any(|v| !v.is_finite()) {
        return Err(DbError::Invalid(crate::tr!("core.manual.money_must_be_numbers")));
    }
    let result_given = trade.close_price.is_some() || trade.profit.is_some() || trade.result_r.is_some();
    if trade.close_time.is_none() && result_given {
        return Err(DbError::Invalid(crate::tr!("core.manual.open_has_no_result")));
    }
    if trade.close_time.is_some_and(|closed| closed < trade.open_time) {
        return Err(DbError::Invalid(crate::tr!("core.manual.close_before_open")));
    }
    // A result in R next to a profit of exactly 0 is a trade kept in R: it has no money to count.
    let profit = trade.profit.filter(|profit| *profit != 0.0 || trade.result_r.is_none());
    let (commission, swap) = if profit.is_some() { (trade.commission, trade.swap) } else { (0.0, 0.0) };
    Ok(ManualTrade { symbol, profit, commission, swap, ..trade.clone() })
}

/// The entry and exit deals of `trade`, with the given tickets; the entry's ticket is the position.
/// A trade still open has no exit.
fn deals_of(trade: &ManualTrade, entry_ticket: i64, exit_ticket: i64) -> (Deal, Option<Deal>) {
    let (entry_kind, exit_kind) = match trade.side {
        Side::Long => (DealKind::Buy, DealKind::Sell),
        Side::Short => (DealKind::Sell, DealKind::Buy),
    };
    let gaps = trade.gaps();
    let deal = |ticket: i64, kind: DealKind, entry: DealEntry, time_msc: i64, price: Option<f64>| Deal {
        ticket,
        order: ticket,
        position_id: entry_ticket,
        time_msc,
        symbol: trade.symbol.clone(),
        kind,
        entry,
        volume: trade.volume.unwrap_or(PLACEHOLDER_VOLUME),
        price: price.unwrap_or(0.0),
        commission: 0.0,
        swap: 0.0,
        fee: 0.0,
        profit: 0.0,
        magic: 0,
        comment: String::new(),
        sl: trade.sl,
        tp: trade.tp,
        risk: None,
        result_r: None,
        gaps,
        reason: None,
    };
    let entry = deal(entry_ticket, entry_kind, DealEntry::In, trade.open_time, trade.open_price);
    let exit = trade.close_time.map(|closed| Deal {
        commission: trade.commission,
        swap: trade.swap,
        profit: trade.profit.unwrap_or(0.0),
        result_r: trade.result_r,
        ..deal(exit_ticket, exit_kind, DealEntry::Out, closed, trade.close_price)
    });
    (entry, exit)
}

/// The tickets of a new hand-entered trade, its entry's and its exit's: below every hand-entered one of the
/// account, so that later trades sort later, and never those of a trade that was deleted, whose journal,
/// cards and texts would be taken for the new one's. They are counted from the clock with a random part,
/// so that two devices that add a trade while apart do not give it the same ones.
fn new_tickets(conn: &Connection, account_id: i64) -> Result<(i64, i64)> {
    let lowest: i64 = conn.query_row(
        "SELECT COALESCE(MIN(ticket), 0) FROM deals WHERE account_id = ?1 AND ticket <= 0 AND ticket > ?2",
        rusqlite::params![account_id, -JOURNAL_TICKET_BASE],
        |r| r.get(0),
    )?;
    let part: i64 = conn.query_row("SELECT abs(random() % ?1)", [TRADES_PER_SECOND], |r| r.get(0))?;
    let second = (super::now_ms() / 1000 - TICKETS_FROM_SECS).clamp(0, LAST_TICKET_SECOND);
    let mut exit = lowest.min(-2 * (second * TRADES_PER_SECOND + part)) - 1;
    while sync::was_deleted(conn, entity::DEAL, &views::deal_key(conn, account_id, exit)?)?
        || sync::was_deleted(conn, entity::DEAL, &views::deal_key(conn, account_id, exit - 1)?)?
    {
        exit -= 2;
    }
    Ok((exit - 1, exit))
}

/// Deletes one deal, logged for sync so the other devices delete it too.
fn remove_deal(conn: &Connection, account_id: i64, ticket: i64) -> Result<()> {
    let portable = views::deal_key(conn, account_id, ticket)?;
    sync::logged_delete(conn, entity::DEAL, &portable, || {
        conn.execute("DELETE FROM deals WHERE account_id = ?1 AND ticket = ?2", rusqlite::params![account_id, ticket])?;
        Ok(())
    })
}

impl Db {
    /// Stores a trade the trader typed as an entry and an exit deal with negative tickets, in the
    /// range of hand-entered tickets (above an imported journal's, whatever the account holds).
    ///
    /// The entry deal gets the lower ticket of the two, so that the two sort entry first
    /// even when they share a timestamp. The deals' position id is the entry's ticket;
    /// commission, swap and profit go on the exit. A trade still open is stored as its entry alone;
    /// the ticket above it stays free for the exit ([`Db::update_manual_trade`]). The symbol is stored normalised
    /// ([`symbol::normalise`]).
    ///
    /// # Errors
    ///
    /// [`DbError::Invalid`] when a lot or a price given is not a positive number, a level, an amount
    /// or the result in R given is not a number, the trade closes before it opens, or a trade still
    /// open comes with an exit price or a result. No field is
    /// required: the symbol may be empty, and the money and the R may both be missing;
    /// [`DbError::Sqlite`] when the account does not exist or the write fails.
    pub fn add_manual_trade(&mut self, account_id: i64, trade: &ManualTrade) -> Result<TradeKey> {
        let trade = checked(trade)?;
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (entry_ticket, exit_ticket) = new_tickets(&tx, account_id)?;
        let (entry, exit) = deals_of(&trade, entry_ticket, exit_ticket);
        write_deal(&tx, account_id, &entry, MANUAL_SOURCE)?;
        if let Some(exit) = &exit {
            write_deal(&tx, account_id, exit, MANUAL_SOURCE)?;
        }
        tx.commit()?;
        Ok(TradeKey { account_id, position_id: entry_ticket, segment: 0 })
    }

    /// The facts of a trade the trader owns, to fill the form that edits them; `None` for a trade
    /// of the terminal, one made of more than an entry and an exit, or one that is not there.
    ///
    /// # Errors
    ///
    /// [`DbError::Sqlite`] when the query fails.
    pub fn manual_trade(&self, key: &TradeKey) -> Result<Option<ManualTrade>> {
        let parts = match load_parts(&self.conn, key) {
            Ok(parts) => parts,
            Err(DbError::Invalid(_)) => None,
            Err(other) => return Err(other),
        };
        Ok(parts.filter(|p| p.origin.is_editable()).map(|p| p.to_manual()))
    }

    /// Rewrites the facts of a trade the trader owns, keeping its two deals' tickets and position,
    /// so that its journal, images and links stay on it. A trade that was open and now has a closing
    /// time gets its exit deal; one that is open again loses it, and with it the reason its journal gave for
    /// the exit. One transaction; every changed deal is logged for sync, and what is now given is no longer a
    /// gap (a lot, prices, a time of day).
    ///
    /// # Errors
    ///
    /// [`DbError::Invalid`] when the trade is not there, comes from the terminal (its facts are the
    /// terminal's), is made of more than an entry and an exit, or `trade` is not valid (see
    /// [`Db::add_manual_trade`]); [`DbError::Sqlite`] when the write fails.
    pub fn update_manual_trade(&mut self, key: &TradeKey, trade: &ManualTrade) -> Result<()> {
        let trade = checked(trade)?;
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let parts = load_parts(&tx, key)?.ok_or_else(|| DbError::Invalid(crate::tr!("core.manual.not_found")))?;
        if !parts.origin.is_editable() {
            return Err(DbError::Invalid(crate::tr!("core.manual.from_mt5")));
        }
        // An open trade's exit takes the ticket kept free for it, right above the entry's.
        let exit_ticket = parts.exit.as_ref().map_or(parts.entry.ticket + 1, |(exit, _)| exit.ticket);
        let (entry, exit) = deals_of(&trade, parts.entry.ticket, exit_ticket);
        let reopened = exit.is_none() && parts.exit.is_some();
        // What the trader never typed (the title a journal import gave, the magic number) stays.
        let keep = |new: Deal, old: &Deal| Deal {
            order: old.order,
            magic: old.magic,
            comment: old.comment.clone(),
            risk: old.risk,
            reason: old.reason.clone(),
            ..new
        };
        write_deal(&tx, key.account_id, &keep(entry, &parts.entry), &parts.entry_source)?;
        match (exit, &parts.exit) {
            (Some(exit), Some((old, source))) => write_deal(&tx, key.account_id, &keep(exit, old), source)?,
            (Some(exit), None) => write_deal(&tx, key.account_id, &exit, &parts.entry_source)?,
            (None, Some((old, _))) => remove_deal(&tx, key.account_id, old.ticket)?,
            (None, None) => {}
        }
        // The journal's search entry is titled by the symbol, side and day of its trade.
        for (journal_key, entry) in journals_of_position(&tx, key)? {
            write_index(&tx, &journal_document(&tx, &journal_key, &entry)?)?;
            if reopened && entry.exit_reason.is_some() {
                save_journal_on(&tx, &journal_key, &JournalEntry { exit_reason: None, ..entry })?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Where each trade came from, by (account id, position id), told by how its deals were
    /// written (their `source`), not by their tickets or the account they are filed under.
    ///
    /// # Errors
    ///
    /// [`DbError::Sqlite`] when the query fails.
    pub fn trade_origins(&self, account_id: Option<i64>) -> Result<HashMap<(i64, i64), Origin>> {
        let mut stmt = self.conn.prepare(
            "SELECT account_id, CASE WHEN position_id = 0 THEN ticket ELSE position_id END, source FROM deals
             WHERE kind IN ('buy', 'sell') AND (?1 IS NULL OR account_id = ?1)",
        )?;
        let rows =
            stmt.query_map([account_id], |r| Ok(((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?), r.get::<_, String>(2)?)))?;
        let mut origins: HashMap<(i64, i64), Origin> = HashMap::new();
        for row in rows {
            let (position, source) = row?;
            let origin = Origin::of_source(&source);
            // A position the trader's own deals are part of is theirs; a mixed one cannot be edited.
            let slot = origins.entry(position).or_insert(origin);
            if *slot != origin {
                *slot = Origin::Mt5;
            }
        }
        Ok(origins)
    }

    /// Deletes one trade: see [`Db::delete_trades`].
    ///
    /// # Errors
    ///
    /// As [`Db::delete_trades`].
    pub fn delete_trade(&mut self, key: &TradeKey) -> Result<Deleted> {
        self.delete_trades(std::slice::from_ref(key))
    }

    /// Deletes trades: their deals, their journals and the search entries of the journals, in one
    /// transaction. Each deletion is logged for sync as a deletion of the deal or journal (it
    /// leaves a tombstone), so the other devices delete the trade too when they sync; a newer
    /// edit made elsewhere brings back what it edited (`docs/cloud-sync.md`).
    ///
    /// A position's deals belong to all its segments (a netting position reversed is two trades),
    /// so deleting one deletes the position. Importing the same report again brings a deleted MT5
    /// trade back.
    ///
    /// The image files of the deleted journals that no other journal, missed trade or setup uses are
    /// removed from the data folder's `attachments/` (a database in memory has none) and listed in
    /// [`Deleted::unused_images`].
    ///
    /// # Errors
    ///
    /// [`DbError::Sqlite`] when the write fails, in which case nothing is deleted.
    pub fn delete_trades(&mut self, keys: &[TradeKey]) -> Result<Deleted> {
        self.delete_entries(keys, &[])
    }

    /// Deletes trades as [`Db::delete_trades`] does, and the missed trades `missed` (row ids) with their
    /// search entries, all in one transaction. The images only they used go too.
    ///
    /// # Errors
    ///
    /// [`DbError::Sqlite`] when the write fails, in which case nothing is deleted.
    pub fn delete_entries(&mut self, keys: &[TradeKey], missed: &[i64]) -> Result<Deleted> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let positions: BTreeSet<(i64, i64)> = keys.iter().map(|k| (k.account_id, k.position_id)).collect();
        let mut deleted = Deleted::default();
        let mut shots: BTreeSet<String> = BTreeSet::new();
        for (account_id, position_id) in positions {
            let key = TradeKey { account_id, position_id, segment: 0 };
            let mut found = false;
            for (deal, _) in position_deals(&tx, &key)?.into_iter().filter(|(deal, _)| deal.kind.is_trade()) {
                found = true;
                remove_deal(&tx, account_id, deal.ticket)?;
            }
            for (journal_key, entry) in journals_of_position(&tx, &key)? {
                found = true;
                shots.extend(entry.screenshots.iter().map(|shot| shot.path.clone()));
                let portable = views::journal_key(&tx, &journal_key)?;
                sync::logged_delete(&tx, entity::JOURNAL, &portable, || {
                    views::remove(&tx, entity::JOURNAL, &portable)
                })?;
            }
            deleted.trades += usize::from(found);
        }
        for &id in missed {
            let Some(uid) = views::uid_of(&tx, "missed_trades", id)? else { continue };
            let json: String = tx.query_row("SELECT json FROM missed_trades WHERE id = ?1", [id], |r| r.get(0))?;
            let gone: MissedTrade = serde_json::from_str(&json)?;
            shots.extend(gone.screenshots.into_iter().map(|shot| shot.path));
            sync::logged_delete(&tx, entity::MISSED, &uid, || views::remove(&tx, entity::MISSED, &uid))?;
            deleted.missed += 1;
        }
        let still_used: BTreeSet<String> = views::attachment_paths(&tx)?.into_iter().collect();
        deleted.unused_images = shots.difference(&still_used).cloned().collect();
        tx.commit()?;
        if let Some(folder) = self.path.as_deref().and_then(Path::parent) {
            crate::attachments::remove_unused(&folder.join(ATTACHMENTS_DIR), &deleted.unused_images);
        }
        Ok(deleted)
    }
}

/// The journal entries of every segment of the position `key` names.
pub(super) fn journals_of_position(conn: &Connection, key: &TradeKey) -> Result<Vec<(TradeKey, JournalEntry)>> {
    let mut stmt =
        conn.prepare("SELECT segment FROM journal WHERE account_id = ?1 AND position_id = ?2 ORDER BY segment")?;
    let segments: Vec<u32> = stmt
        .query_map(rusqlite::params![key.account_id, key.position_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut found = Vec::with_capacity(segments.len());
    for segment in segments {
        let segment_key = TradeKey { segment, ..key.clone() };
        if let Some(entry) = journal_on(conn, &segment_key)? {
            found.push((segment_key, entry));
        }
    }
    Ok(found)
}

/// Removes the search entry of the journal of `key` (the trade is gone).
pub(super) fn unindex_journal(conn: &Connection, key: &TradeKey) -> Result<()> {
    let kind = enum_name(&DocKind::Trade)?;
    conn.execute("DELETE FROM search_index WHERE kind = ?1 AND reference = ?2", [kind, key.id()])?;
    Ok(())
}
