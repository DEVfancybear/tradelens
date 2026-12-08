//! "Plan at entry vs actual": the plan the trader wrote when the position opened set
//! against what the trade did, row by row (entry, stop, target, reward to risk, risk), with
//! the gap and whether the plan was written before the result was known.

use nsh_base::theme;
use nsh_core::prelude::*;
use tradelens_core::{
    Trade,
    journal::{self, EntryPlan},
};

use super::{
    chips::{Tone, chip, figure_text},
    controls::{Variant, action, link},
    parts::empty_state,
};
use crate::format::{self, Sign};

/// The plan of a trade with the trade it is measured against.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlanView {
    pub(crate) plan: EntryPlan,
    pub(crate) trade: Trade,
    /// The account's currency (`USD`), for the risk row.
    pub(crate) currency: String,
    /// The decimals the symbol's prices are shown with.
    pub(crate) digits: usize,
}

/// One line of the comparison, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlanRow {
    pub(crate) label: String,
    pub(crate) planned: String,
    pub(crate) actual: String,
    pub(crate) gap: String,
    /// How the gap reads: worse for the trader is a loss tone, better a profit tone.
    pub(crate) tone: Tone,
}

const NONE: &str = "—";

/// A planned price, or a dash when the plan did not say; with at least the decimals the symbol's
/// prices have.
fn planned_price(value: Option<f64>, digits: usize) -> String {
    value.filter(|v| *v > 0.0).map_or_else(|| NONE.to_owned(), |v| format::price_to(v, digits.max(format::decimals(v))))
}

/// The decimals money is shown with.
const MONEY_DIGITS: usize = 2;

/// Whether `gap` reads as nothing at `digits` decimals. An entry averaged over several deals
/// carries rounding noise (`3632.2890000000004`), and its average can be finer than the
/// symbol's prices: neither is a gap the trader can see.
fn negligible(gap: f64, digits: usize) -> bool {
    let digits = i32::try_from(digits).unwrap_or(i32::MAX);
    gap.abs() < 0.5 * 10_f64.powi(-digits)
}

/// A price gap with its sign: `+0.20`, `−0.10`.
fn price_gap(gap: f64, digits: usize) -> String {
    signed(gap, digits, &format::price_to(gap.abs(), digits))
}

/// `gap` as `text` with its sign; `0` when it reads as nothing at `digits` decimals.
fn signed(gap: f64, digits: usize, text: &str) -> String {
    if negligible(gap, digits) {
        "0".to_owned()
    } else if gap > 0.0 {
        format!("+{text}")
    } else {
        format!("\u{2212}{text}")
    }
}

/// The rows of the comparison of `plan` with `trade`.
pub(crate) fn plan_rows(plan: &EntryPlan, trade: &Trade, currency: &str, digits: usize) -> Vec<PlanRow> {
    let review = journal::review(plan, trade);
    let row = |label: String, planned: String, actual: String, gap: String, tone| PlanRow {
        label,
        planned,
        actual,
        gap,
        tone,
    };
    // A trade whose source gave no prices has nothing to set the plan against.
    let known = |shown: String| if trade.prices_known() { shown } else { NONE.to_owned() };

    let (entry_gap, entry_tone) = match review.entry_slippage {
        Some(slip) if !negligible(slip, digits) => {
            (t!("ui.plan.slippage", gap = price_gap(slip, digits)), if slip > 0.0 { Tone::Loss } else { Tone::Profit })
        }
        Some(_) => (t!("ui.plan.on_price"), Tone::Neutral),
        None => (NONE.to_owned(), Tone::Neutral),
    };
    let (stop_gap, stop_tone) = match (plan.stop_loss.filter(|v| *v > 0.0), review.stop_moved, review.stop_widened) {
        (Some(_), true, true) => (t!("ui.plan.stop_widened"), Tone::Loss),
        (Some(_), true, false) => (t!("ui.plan.stop_tightened"), Tone::Neutral),
        (Some(_), false, _) if trade.sl > 0.0 => (t!("ui.plan.on_plan"), Tone::Profit),
        _ => (NONE.to_owned(), Tone::Neutral),
    };
    let target_gap = match (plan.take_profit.filter(|v| *v > 0.0), trade.tp > 0.0) {
        (Some(planned), true) if !negligible(trade.tp - planned, digits) => price_gap(trade.tp - planned, digits),
        (Some(_), true) => t!("ui.plan.on_plan"),
        _ => NONE.to_owned(),
    };
    let planned_rr = review.planned_reward_risk.map_or_else(|| NONE.to_owned(), |rr| format!("1 : {rr:.1}"));
    let risk_gap = match (plan.risk, trade.risk) {
        (Some(planned), Some(actual)) if planned > 0.0 => {
            let over = actual - planned;
            let tone = if over > 0.0 && !negligible(over, MONEY_DIGITS) { Tone::Loss } else { Tone::Neutral };
            (signed(over, MONEY_DIGITS, &format::price(over.abs())), tone)
        }
        _ => (NONE.to_owned(), Tone::Neutral),
    };
    vec![
        row(
            t!("ui.plan.entry"),
            planned_price(plan.entry, digits),
            known(format::price_to(trade.open_price, digits)),
            entry_gap,
            entry_tone,
        ),
        row(
            "Stop loss".to_owned(),
            planned_price(plan.stop_loss, digits),
            known(format::level_to(trade.sl, digits)),
            stop_gap,
            stop_tone,
        ),
        row(
            "Take profit".to_owned(),
            planned_price(plan.take_profit, digits),
            known(format::level_to(trade.tp, digits)),
            target_gap,
            Tone::Neutral,
        ),
        row("R:R".to_owned(), planned_rr, format::r_text(review.realised_r), NONE.to_owned(), Tone::Neutral),
        row(
            "Risk".to_owned(),
            plan.risk.map_or_else(|| NONE.to_owned(), |r| format::money(r, Sign::OnlyNegative, currency)),
            trade.risk.map_or_else(|| NONE.to_owned(), |r| format::money(r, Sign::OnlyNegative, currency)),
            risk_gap.0,
            risk_gap.1,
        ),
    ]
}

/// Whether the plan was written before the trade closed, as the chip says it.
pub(crate) fn written_before_close(plan: &EntryPlan, trade: &Trade) -> bool {
    journal::review(plan, trade).written_before_close
}

/// Column widths of the table, in points.
const LABEL_WIDTH: f32 = 96.0;
const CELL_WIDTH: f32 = 120.0;

/// The comparison card. `plan` is read where it is bound: `None` shows the empty state with
/// the "write the plan" action, which calls `on_write`.
pub(crate) fn plan_vs_actual(
    plan: impl Fn() -> Option<PlanView> + 'static,
    on_write: impl Fn() + Clone + 'static,
) -> impl IntoElement {
    view()
        .p_5()
        .gap_3()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(dynamic(move || {
            let shown = plan();
            let on_write = on_write.clone();
            untracked(|| match shown {
                Some(shown) => filled(&shown, on_write).into_element(),
                None => blank(on_write).into_element(),
            })
        }))
}

fn title() -> impl IntoElement {
    text(t!("ui.plan.title")).text_sm().font_weight(FontWeight::SEMIBOLD).text_color(move || theme().card_foreground)
}

fn blank(on_write: impl Fn() + 'static) -> impl IntoElement {
    view()
        .gap_2()
        .child(title())
        .child(empty_state(t!("ui.plan.none"), t!("ui.plan.none_hint")))
        .child(view().flex_row().justify_center().child(action(t!("ui.plan.write"), Variant::Secondary, on_write)))
}

fn filled(shown: &PlanView, on_write: impl Fn() + 'static) -> impl IntoElement {
    let before = written_before_close(&shown.plan, &shown.trade);
    let rows = plan_rows(&shown.plan, &shown.trade, &shown.currency, shown.digits);
    let thesis = shown.plan.thesis.trim().to_owned();
    let timeframe = shown.plan.timeframe.trim().to_owned();
    view()
        .gap_3()
        .child(
            view().flex_row().flex_wrap().items_center().justify_between().gap_2().child(title()).child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(chip(
                        if before { t!("ui.plan.before_close") } else { t!("ui.plan.after_close") },
                        if before { Tone::Primary } else { Tone::Neutral },
                    ))
                    .child(link(t!("ui.plan.edit"), on_write)),
            ),
        )
        .when(!thesis.is_empty(), |v| {
            v.child(
                view()
                    .p_3()
                    .gap_1()
                    .rounded(move || theme().radius)
                    .border_1()
                    .border_color(move || theme().border)
                    .bg(move || theme().background)
                    .child(
                        text(if timeframe.is_empty() {
                            t!("ui.plan.reason")
                        } else {
                            t!("ui.plan.reason_in", timeframe = timeframe.to_uppercase())
                        })
                        .text_xs()
                        .text_color(move || theme().muted_foreground),
                    )
                    .child(text(thesis).text_sm()),
            )
        })
        .child(header_row())
        .children(rows.into_iter().map(table_row))
}

fn header_row() -> impl IntoElement {
    let head = |label: String| {
        text(label).w(px(CELL_WIDTH)).text_xs().text_color(move || theme().muted_foreground).text_right()
    };
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .child(view().w(px(LABEL_WIDTH)))
        .child(head(t!("ui.plan.planned")))
        .child(head(t!("ui.plan.actual")))
        .child(text(t!("ui.plan.gap")).flex_1().min_w(px(0.0)).text_xs().text_color(move || theme().muted_foreground))
}

fn table_row(row: PlanRow) -> impl IntoElement {
    let PlanRow { label, planned, actual, gap, tone } = row;
    let ink = move || match tone {
        Tone::Profit => super::theme::profit(),
        Tone::Loss => super::theme::loss(),
        Tone::Neutral | Tone::Primary => theme().muted_foreground,
    };
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .py_1()
        .border_t_1()
        .border_color(move || theme().border)
        .child(text(label).w(px(LABEL_WIDTH)).text_sm().text_color(move || theme().muted_foreground))
        .child(figure_text(move || planned.clone()).w(px(CELL_WIDTH)).text_sm().text_right())
        .child(figure_text(move || actual.clone()).w(px(CELL_WIDTH)).text_sm().text_right())
        .child(text(gap).flex_1().min_w(px(0.0)).text_sm().text_color(ink))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradelens_core::{Side, TradeKey};

    fn trade(side: Side, open: f64, sl: f64, tp: f64) -> Trade {
        Trade {
            key: TradeKey { account_id: 1, position_id: 1, segment: 0 },
            symbol: "XAUUSD".into(),
            side,
            open_time: 1_000,
            close_time: Some(5_000),
            volume: 0.5,
            open_price: open,
            close_price: Some(2656.2),
            sl,
            tp,
            commission: 0.0,
            swap: 0.0,
            fee: 0.0,
            profit: 0.0,
            risk: Some(195.0),
            result_r: None,
            gaps: tradelens_core::Gaps::NONE,
            magic: 0,
            comment: String::new(),
            manual: false,
        }
    }

    fn plan() -> EntryPlan {
        EntryPlan {
            entry: Some(2648.0),
            stop_loss: Some(2644.0),
            take_profit: Some(2660.0),
            risk: Some(150.0),
            written_at: 900,
            ..EntryPlan::default()
        }
    }

    fn by_label<'a>(rows: &'a [PlanRow], label: &str) -> &'a PlanRow {
        rows.iter().find(|r| r.label == label).expect("the row exists")
    }

    #[test]
    fn slippage_and_a_widened_stop_read_as_worse_for_the_trader() {
        crate::i18n::with_text(crate::i18n::Lang::Vi, || {
            let rows = plan_rows(&plan(), &trade(Side::Long, 2648.2, 2640.0, 2660.0), "USD", 2);
            let entry = by_label(&rows, "Giá vào");
            assert_eq!((entry.planned.as_str(), entry.actual.as_str()), ("2648.00", "2648.20"));
            assert_eq!(entry.gap, "+0.20 (trượt giá)");
            assert_eq!(entry.tone, Tone::Loss);
            let stop = by_label(&rows, "Stop loss");
            assert_eq!(stop.gap, "dời xa, tăng rủi ro");
            assert_eq!(stop.tone, Tone::Loss);
            assert_eq!(by_label(&rows, "Take profit").gap, "đúng kế hoạch");
            assert_eq!(by_label(&rows, "R:R").planned, "1 : 3.0");
            let risk = by_label(&rows, "Risk");
            assert_eq!((risk.planned.as_str(), risk.actual.as_str()), ("$150.00", "$195.00"));
            assert_eq!(risk.tone, Tone::Loss, "more risk than planned");
        });
    }

    #[test]
    fn a_better_fill_and_the_planned_stop_read_as_good() {
        crate::i18n::with_text(crate::i18n::Lang::Vi, || {
            let rows = plan_rows(&plan(), &trade(Side::Long, 2647.9, 2644.0, 2660.0), "USD", 2);
            assert_eq!(by_label(&rows, "Giá vào").tone, Tone::Profit);
            assert_eq!(by_label(&rows, "Giá vào").gap, "\u{2212}0.10 (trượt giá)");
            assert_eq!(by_label(&rows, "Stop loss").gap, "đúng kế hoạch");
        });
    }

    #[test]
    fn an_averaged_entry_that_shows_as_the_planned_price_is_no_slippage() {
        crate::i18n::with_text(crate::i18n::Lang::Vi, || {
            let planned = EntryPlan { entry: Some(3632.289), ..plan() };
            // Rounding noise of an entry averaged over two deals, and an average finer than
            // the symbol's three decimals.
            for open in [3632.289 + 4e-13, 3632.2894] {
                let rows = plan_rows(&planned, &trade(Side::Short, open, 0.0, 0.0), "USD", 3);
                let entry = by_label(&rows, "Giá vào");
                assert_eq!(entry.actual, "3632.289", "open {open}");
                assert_eq!(entry.gap, "đúng giá", "open {open}");
                assert_eq!(entry.tone, Tone::Neutral, "open {open}");
            }
            let rows = plan_rows(&planned, &trade(Side::Short, 3632.288, 0.0, 0.0), "USD", 3);
            assert_eq!(by_label(&rows, "Giá vào").gap, "+0.001 (trượt giá)", "one point is a gap");
        });
    }

    #[test]
    fn what_the_plan_does_not_say_is_a_dash() {
        crate::i18n::with_text(crate::i18n::Lang::Vi, || {
            let rows = plan_rows(&EntryPlan::default(), &trade(Side::Short, 1.2684, 0.0, 0.0), "USD", 2);
            for label in ["Giá vào", "Stop loss", "Take profit", "R:R", "Risk"] {
                assert_eq!(by_label(&rows, label).planned, "—", "{label}");
                assert_eq!(by_label(&rows, label).gap, "—", "{label}");
            }
        });
    }

    #[test]
    fn a_plan_written_after_the_close_says_so() {
        let late = EntryPlan { written_at: 9_000, ..plan() };
        assert!(!written_before_close(&late, &trade(Side::Long, 2648.0, 2644.0, 2660.0)));
        assert!(written_before_close(&plan(), &trade(Side::Long, 2648.0, 2644.0, 2660.0)));
    }
}
