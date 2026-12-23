//! Whether the prices of a trade can be one trade: what catches a misread chart before it is stored.

use super::{Done, Refusal, book::Row};
use crate::{
    missed::MissedTrade,
    model::{ManualTrade, Side, Trade},
};

/// Prices this close, as a share of the price, are the same price read twice (0.04 on gold at 3 660,
/// a sixth of a pip on USDJPY).
const SAME_PRICE: f64 = 1e-5;
/// A level further from the entry than this share of it is worth a second look: a digit misread.
const FAR: f64 = 0.2;
const FAR_AWAY: &str = "a price is more than 20% away from the entry: check that no digit was misread";
/// Two readings of one trade agree on when it opened to within this, whatever the chart's timeframe.
const SAME_OPENING_MS: i64 = 36 * 3_600_000;

/// Refuses levels on the wrong side of the entry, and returns what is odd but possible.
pub(super) fn check(trade: &ManualTrade) -> Done<Vec<&'static str>> {
    let Some(entry) = trade.open_price else { return Ok(Vec::new()) };
    let beyond = |level: f64| match trade.side {
        Side::Long => level - entry,
        Side::Short => entry - level,
    };
    let (has_stop, has_target) = (trade.sl > 0.0, trade.tp > 0.0);
    let stop_wins = has_stop && beyond(trade.sl) > 0.0;
    let target_loses = has_target && beyond(trade.tp) <= 0.0;
    if stop_wins && target_loses {
        return Err(Refusal::new(
            "the stop loss and the take profit are both on the wrong side of the entry for this side: \
             the trade is most likely the other side. Look at the chart again",
        ));
    }
    if target_loses {
        return Err(Refusal::new(
            "the take profit is on the losing side of the entry: above it for a sell, or below it for a buy. \
             Look at the prices and the side again",
        ));
    }
    let mut odd = Vec::new();
    if stop_wins {
        odd.push("the stop loss is on the winning side of the entry, so no R can be measured from it");
    }
    let far = |level: f64| level > 0.0 && (level / entry - 1.0).abs() > FAR;
    if far(trade.sl) || far(trade.tp) || trade.close_price.is_some_and(far) {
        odd.push(FAR_AWAY);
    }
    Ok(odd)
}

/// As [`check`], for a trade that was not taken: its stop was only planned, so it cannot have been moved
/// to the winning side either.
pub(super) fn check_missed(missed: &MissedTrade) -> Done<Vec<&'static str>> {
    let Some(entry) = missed.entry else { return Ok(Vec::new()) };
    let beyond = |level: f64| match missed.side {
        Side::Long => level - entry,
        Side::Short => entry - level,
    };
    let stop_wins = missed.stop_loss.is_some_and(|stop| beyond(stop) >= 0.0);
    let target_loses = missed.take_profit.is_some_and(|target| beyond(target) <= 0.0);
    if stop_wins || target_loses {
        return Err(Refusal::new(
            "a buy has stop loss < entry < take profit, a sell has take profit < entry < stop loss, and these \
             prices do not: look at the side and the prices again",
        ));
    }
    let far = |level: f64| (level / entry - 1.0).abs() > FAR;
    let is_odd = [missed.stop_loss, missed.take_profit, missed.outcome_price].into_iter().flatten().any(far);
    Ok(if is_odd { vec![FAR_AWAY] } else { Vec::new() })
}

/// The trade of the journal that `trade` seems to be again: the same instrument and side, the same
/// entry (and stop, when both have one), opened around the same time.
pub(super) fn duplicate<'a>(rows: &'a [Row], trade: &ManualTrade) -> Option<&'a Row> {
    let entry = trade.open_price?;
    let near = |a: f64, b: f64| (a - b).abs() <= entry.abs() * SAME_PRICE;
    let same = |other: &Trade| {
        other.side == trade.side
            && other.prices_known()
            && same_symbol(&other.symbol, &trade.symbol)
            && near(other.open_price, entry)
            && (other.sl <= 0.0 || trade.sl <= 0.0 || near(other.sl, trade.sl))
            && (other.open_time - trade.open_time).abs() <= SAME_OPENING_MS
    };
    rows.iter().find(|row| same(&row.trade))
}

/// The missed trade of `known` that `missed` seems to be again, told as [`duplicate`] tells it.
pub(super) fn missed_duplicate<'a>(known: &'a [MissedTrade], missed: &MissedTrade) -> Option<&'a MissedTrade> {
    let entry = missed.entry?;
    let near = |a: f64, b: f64| (a - b).abs() <= entry.abs() * SAME_PRICE;
    known.iter().find(|other| {
        other.side == missed.side
            && same_symbol(&other.symbol, &missed.symbol)
            && other.entry.is_some_and(|own| near(own, entry))
            && other.stop_loss.zip(missed.stop_loss).is_none_or(|(a, b)| near(a, b))
            && (other.seen_at - missed.seen_at).abs() <= SAME_OPENING_MS
    })
}

/// The same instrument, a broker's suffix aside (`XAUUSD` and `XAUUSD.M`).
fn same_symbol(a: &str, b: &str) -> bool {
    let base = |symbol: &str| symbol.split('.').next().unwrap_or_default().to_uppercase();
    !a.is_empty() && base(a) == base(b)
}
