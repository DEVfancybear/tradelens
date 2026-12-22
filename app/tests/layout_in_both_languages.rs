//! Layouts that broke in one language only, checked in Vietnamese and in English at the widths of the
//! traders' windows: a text is longer in one of them, and what stands beside it must not give way.
//!
//! The language is the process's, so these checks live in a test binary of their own and take turns.

use std::sync::{Mutex, MutexGuard, PoisonError};

use nsh_core::{ApproxTextEngine, TextEngine};
use nsh_testing::{Headless, LayoutNode};
use tradelens_core::{Deal, DealBatch, DealEntry, DealKind, Gaps, model::AccountInfo, time::parse_mt5_time};

#[expect(dead_code, reason = "this file waits on the screen only, never on a background write")]
mod support;
use support::{Fixture, WAIT};

/// Held by the check whose language the process speaks.
static LANGUAGE: Mutex<()> = Mutex::new(());

/// Waits for the language to be free. A check that failed leaves nothing behind that the next one reads.
fn take_turn() -> MutexGuard<'static, ()> {
    LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the checks press and look for, in one language.
struct Words {
    code: &'static str,
    calendar: &'static str,
    /// The title of the calendar's month and of the card of its totals.
    month: &'static str,
    /// The line of a day whose only trade won.
    won: &'static str,
    trades: &'static str,
    open_trade: &'static str,
    /// How the hint beside the exit reason starts.
    hint: &'static str,
}

const LANGUAGES: [Words; 2] = [
    Words {
        code: "vi",
        calendar: "Lịch P/L",
        month: "Tháng 11, 2026",
        won: "1/1 thắng",
        trades: "Lệnh",
        open_trade: "Mở nhật ký lệnh EURUSD",
        hint: "Gợi ý từ deal đóng: ",
    },
    Words {
        code: "en",
        calendar: "P/L calendar",
        month: "November 2026",
        won: "1/1 won",
        trades: "Trades",
        open_trade: "Open the journal of trade EURUSD",
        hint: "Suggested by the closing deal: ",
    },
];

fn deal(ticket: i64, position: i64, at: &str, entry: DealEntry, profit: f64) -> Deal {
    Deal {
        ticket,
        order: ticket,
        position_id: position,
        time_msc: parse_mt5_time(at).expect("fixture times parse"),
        symbol: "EURUSD".into(),
        kind: if entry == DealEntry::In { DealKind::Buy } else { DealKind::Sell },
        entry,
        volume: 0.5,
        price: 1.1,
        commission: 0.0,
        swap: 0.0,
        fee: 0.0,
        profit,
        magic: 0,
        comment: String::new(),
        sl: 0.0,
        tp: 0.0,
        risk: None,
        result_r: None,
        gaps: Gaps::NONE,
        // Closed by hand, as the terminal says it: the longest reason the hint can name.
        reason: (entry == DealEntry::Out).then(|| "client".to_owned()),
    }
}

/// A database in the language of `words` with a trade won on each day from Monday 2 to Friday 6 November.
fn seeded(words: &Words) -> Fixture {
    let fixture = Fixture::new();
    let deals = (2..=6)
        .flat_map(|day| {
            let at = |time: &str| format!("2026.11.{day:02} {time}");
            [
                deal(day * 10, day, &at("08:00:00"), DealEntry::In, 0.0),
                deal(day * 10 + 1, day, &at("09:00:00"), DealEntry::Out, 1_135.0),
            ]
        })
        .collect();
    let account = AccountInfo {
        login: "52012345".into(),
        server: "Demo".into(),
        currency: "USD".into(),
        balance: Some(10_000.0),
        ..AccountInfo::default()
    };
    let mut db = fixture.db();
    db.set_setting("language", words.code).expect("the language is chosen");
    db.upsert_batch(&DealBatch { account, deals, positions: Vec::new() }, "test").expect("the batch is stored");
    drop(db);
    fixture
}

/// Opens the page of the sidebar's row `name`, once the app has turned to the language chosen.
fn open(app: &mut Headless, name: &str) {
    let row = format!("role:button[{name}]");
    app.wait_for_within(&row, WAIT).unwrap_or_else(|e| panic!("the row {name:?}: {e}"));
    app.press(&row).unwrap_or_else(|e| panic!("the row {name:?}: {e}"));
}

/// The views right of the sidebar whose text starts with `start`.
fn starting<'a>(nodes: &'a [LayoutNode], start: &str) -> Vec<&'a LayoutNode> {
    nodes
        .iter()
        .filter(|n| n.bounds.origin.x.0 > 250.0)
        .filter(|n| n.text.as_ref().is_some_and(|t| t.text.text.starts_with(start)))
        .collect()
}

/// The part of the width its text needs that the box of `node` has: 1 or more when the text is whole.
fn room(node: &LayoutNode) -> f32 {
    let shown = node.text.as_ref().expect("a text view");
    let engine = ApproxTextEngine;
    (shown.content.size.width.0 + 0.5) / engine.measure(&engine.prepare(&shown.text), None).width.0
}

/// The room a symbol with a broker's suffix (`XAUUSDm`) takes in the app's font, in points. The harness's
/// text engine counts capitals narrower than they are drawn.
const LONG_SYMBOL: f32 = 76.0;

#[test]
fn the_calendar_keeps_its_side_cards_beside_it_and_the_texts_of_a_day_whole() {
    let _turn = take_turn();
    for words in &LANGUAGES {
        let fixture = seeded(words);
        // In the default window the calendar has the page's width to itself; from a small laptop's on,
        // the cards of the day and of the month stand beside it, as in the design.
        for (width, beside, least) in
            [(1280.0_f32, false, 1.0_f32), (1366.0, true, 0.8), (1440.0, true, 1.0), (1536.0, true, 1.0)]
        {
            let on = format!("{} at {width}", words.code);
            let mut app = fixture.start(width, 1000.0, |_| {});
            open(&mut app, words.calendar);
            app.wait_for_within(words.won, WAIT).unwrap_or_else(|e| panic!("{on}: {e}"));
            let nodes = app.screen().layout_nodes();
            let titles = starting(&nodes, words.month);
            let [calendar, totals] = titles.as_slice() else { panic!("{on}: both cards name the month: {titles:?}") };
            assert_eq!(
                totals.bounds.origin.x.0 > calendar.bounds.right().0 + 400.0,
                beside,
                "{on}: the totals of the month are at {:?}, the calendar's title at {:?}",
                totals.bounds,
                calendar.bounds
            );
            assert!(totals.bounds.right().0 <= width - 32.0, "{on}: inside the page: {:?}", totals.bounds);
            let days = starting(&nodes, words.won);
            assert_eq!(days.len(), 5, "{on}: a line in each day traded");
            for day in days {
                assert!(room(day) >= least, "{on}: {:?} is cut: {} of its width", words.won, room(day));
            }
            let symbol = starting(&nodes, "EURUSD").first().copied().expect("the trade of the day picked");
            let given = symbol.bounds.size.width.0;
            assert!(given >= LONG_SYMBOL, "{on}: the symbol of a trade has {given} points");
        }
    }
}

#[test]
fn the_exit_a_deal_suggests_stays_in_the_card_of_the_journal() {
    let _turn = take_turn();
    for words in &LANGUAGES {
        let fixture = seeded(words);
        for width in [1280.0_f32, 1440.0, 1536.0] {
            let on = format!("{} at {width}", words.code);
            let mut app = fixture.start(width, 1000.0, |_| {});
            open(&mut app, words.trades);
            let trade = format!("role:button[{}]", words.open_trade);
            app.wait_for_within(&trade, WAIT).unwrap_or_else(|e| panic!("{on}: {e}"));
            app.press(&format!("{trade} >> nth=0")).expect("the trade opens");
            let hint = format!("text:/^{}/", words.hint);
            app.wait_for_within(&hint, WAIT).unwrap_or_else(|e| panic!("{on}: {e}"));
            let nodes = app.screen().layout_nodes();
            let hint = starting(&nodes, words.hint).first().copied().expect("the hint");
            let row = nodes.iter().find(|n| n.id == hint.parent).expect("the row of the exit reason");
            assert!(
                hint.bounds.right().0 <= row.bounds.right().0 + 0.5,
                "{on}: the hint ends at {}, its row at {}",
                hint.bounds.right().0,
                row.bounds.right().0
            );
        }
    }
}
