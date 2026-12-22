//! Layouts that broke in one language only, checked in Vietnamese and in English at the widths of the
//! traders' windows: a text is longer in one of them, and what stands beside it must not give way.
//!
//! The language is the process's, so these checks live in a test binary of their own and take turns.

use std::sync::{Mutex, MutexGuard, PoisonError};

use nsh_core::{ApproxTextEngine, Bounds, Points, TextEngine};
use nsh_testing::{Headless, LayoutNode};
use tradelens_core::{
    Deal, DealBatch, DealEntry, DealKind, Gaps, JournalEntry, TradeKey, model::AccountInfo, time::parse_mt5_time,
};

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
    /// The title of the overview's card with the small month.
    small_month: &'static str,
    /// The line of a day whose only trade won.
    won: &'static str,
    trades: &'static str,
    open_trade: &'static str,
    /// How the hint beside the exit reason starts.
    hint: &'static str,
    /// A page and the titles of the first card of its main column and of its side column.
    overview: Beside,
    sync: Beside,
    analytics: &'static str,
    /// The switch that puts every trade in the analysis, and what the page's title says once they are.
    all_time: &'static str,
    analysed: &'static str,
    /// The card of the latest trades on the overview, and the titles of its table.
    recent: &'static str,
    recent_titles: [&'static str; 7],
    /// The titles of the table of the trades page.
    trades_titles: [&'static str; 9],
    /// What the journal column, the last of that table, says of a trade the trader wrote about.
    journaled: &'static str,
    /// The tabs of the analysis that have side cards.
    tabs: [Beside; 5],
}

/// What is pressed (a row of the sidebar, a tab), and two cards that stand beside each other after it.
struct Beside {
    open: &'static str,
    main: &'static str,
    side: &'static str,
}

const fn beside(open: &'static str, main: &'static str, side: &'static str) -> Beside {
    Beside { open, main, side }
}

const LANGUAGES: [Words; 2] = [
    Words {
        code: "vi",
        calendar: "Lịch P/L",
        month: "Tháng 11, 2026",
        small_month: "Tháng 11/2026",
        won: "1/1 thắng",
        trades: "Lệnh",
        open_trade: "Mở nhật ký lệnh EURUSD",
        hint: "Gợi ý từ deal đóng: ",
        overview: beside("Tổng quan", "Balance & drawdown", "Kỷ luật hôm nay"),
        sync: beside("Đăng nhập & sync", "Đồng bộ", "Thiết bị dùng chung dữ liệu"),
        analytics: "Phân tích",
        all_time: "Khoảng thời gian: Tất cả",
        analysed: "Toàn bộ lịch sử · 6 lệnh đã đóng",
        recent: "Lệnh gần đây",
        recent_titles: ["Đóng lúc", "Symbol", "Chiều", "Lot", "Net", "R", "Setup"],
        trades_titles: ["Đóng lúc", "Symbol", "Chiều", "Lot", "Thời gian giữ", "Net", "R", "Setup", "Nhật ký"],
        journaled: "Đã ghi",
        tabs: [
            beside("Tổng hợp", "Giờ vào lệnh × thứ", "Theo phiên"),
            beside("Symbol", "Theo symbol", "Buy so với Sell"),
            beside("Thời gian", "Giờ vào lệnh × thứ", "Theo phiên"),
            beside("Setup & tag", "Theo setup", "Theo tag"),
            beside("Lỗi & cảm xúc", "Chi phí của lỗi", "Theo cảm xúc trước lệnh"),
        ],
    },
    Words {
        code: "en",
        calendar: "P/L calendar",
        month: "November 2026",
        small_month: "November 2026",
        won: "1/1 won",
        trades: "Trades",
        open_trade: "Open the journal of trade EURUSD",
        hint: "Suggested by the closing deal: ",
        overview: beside("Overview", "Balance & drawdown", "Today’s discipline"),
        sync: beside("Sign-in & sync", "Sync", "Devices sharing the data"),
        analytics: "Analytics",
        all_time: "Time range: All",
        analysed: "All history · 6 trades closed",
        recent: "Recent trades",
        recent_titles: ["Closed at", "Symbol", "Side", "Lot", "Net", "R", "Setup"],
        trades_titles: ["Closed at", "Symbol", "Side", "Lot", "Hold time", "Net", "R", "Setup", "Journal"],
        journaled: "Done",
        tabs: [
            beside("Summary", "Entry hour × weekday", "By session"),
            beside("Symbol", "By symbol", "Buy vs Sell"),
            beside("Time", "Entry hour × weekday", "By session"),
            beside("Setup & tag", "By setup", "By tag"),
            beside("Mistakes & emotions", "Cost of mistakes", "By emotion before the trade"),
        ],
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

/// The windows the traders have: the default one, two laptops' and a wide one.
const WIDTHS: [f32; 4] = [1280.0, 1366.0, 1440.0, 1536.0];

/// What the analysis has a line for: a trade in each session of the day, journalled with a mistake, a feeling,
/// a tag and a setup. The amounts have five figures and the trades an R, so that the tables have little room to
/// spare. The hours are the server's, which keeps UTC; whatever the zone of the machine, the first and the last
/// are far enough apart for the grid of the hours to show the whole day, or nearly.
fn with_an_analysis(words: &Words) -> Fixture {
    let fixture = Fixture::new();
    let hours = ["00", "05", "08", "13", "17", "22"];
    let deals = (2_i64..)
        .zip(hours)
        .flat_map(|(day, hour)| {
            let at = |minute: &str| format!("2026.11.{day:02} {hour}:{minute}:00");
            let profit = if day % 2 == 0 { 11_350.0 } else { -4_125.0 };
            [
                Deal { risk: Some(5_000.0), ..deal(day * 10, day, &at("00"), DealEntry::In, 0.0) },
                deal(day * 10 + 1, day, &at("45"), DealEntry::Out, profit),
            ]
        })
        .collect();
    let account = AccountInfo {
        login: "52012345".into(),
        server: "Demo".into(),
        currency: "USD".into(),
        balance: Some(10_000.0),
        server_offset_min: Some(0),
        ..AccountInfo::default()
    };
    let mut db = fixture.db();
    db.set_setting("language", words.code).expect("the language is chosen");
    db.upsert_batch(&DealBatch { account, deals, positions: Vec::new() }, "test").expect("the batch is stored");
    let account_id = db.accounts().expect("accounts read").first().expect("the account").id;
    for position_id in 2..=7 {
        let entry = JournalEntry {
            setup: "London breakout".into(),
            tags: vec!["trend_h4".into()],
            mistakes: vec!["no_close_confirm".into()],
            emotion_before: "confident".into(),
            ..JournalEntry::default()
        };
        db.save_journal(&TradeKey { account_id, position_id, segment: 0 }, &entry).expect("the journal is stored");
    }
    drop(db);
    fixture
}

/// Whether all of a text is on screen: laid out again in its width without its limit of lines, it is no taller.
fn is_whole(node: &LayoutNode) -> bool {
    let shown = node.text.as_ref().expect("a text view");
    let mut free = (*shown.text).clone();
    free.max_lines = 0;
    let engine = ApproxTextEngine;
    let size = shown.content.size;
    // Half a point for the rounding of the box to the grid.
    let width = Points(size.width.0 + 0.5);
    engine.measure(&engine.prepare(&free), Some(width)).height.0 <= size.height.0 + 0.5
}

/// The card with the title `title`: the box of the title's column.
fn card_of<'a>(nodes: &'a [LayoutNode], title: &str, on: &str) -> &'a LayoutNode {
    let titles: Vec<_> = nodes
        .iter()
        .filter(|n| n.bounds.origin.x.0 > 250.0)
        .filter(|n| n.text.as_ref().is_some_and(|t| t.text.text == title))
        .collect();
    let [found] = titles.as_slice() else { panic!("{on}: one card is called {title:?}: {titles:?}") };
    let mut card = *found;
    // Out of the title and the row it shares with a link, up to the box that has the card's padding around it.
    while card.bounds.origin.x.0 > found.bounds.origin.x.0 - 20.0 {
        card = nodes.iter().find(|n| n.id == card.parent).unwrap_or_else(|| panic!("{on}: {title:?} is in a card"));
    }
    card
}

/// Checks that the side cards of `page` start beside its main ones, inside the page, and gives the boxes of both.
fn assert_beside(nodes: &[LayoutNode], page: &Beside, width: f32, on: &str) -> [Bounds<Points>; 2] {
    let (main, side) = (card_of(nodes, page.main, on).bounds, card_of(nodes, page.side, on).bounds);
    assert!(
        side.origin.x.0 >= main.right().0 + 20.0 && (side.origin.y.0 - main.origin.y.0).abs() < 1.0,
        "{on}: {:?} is at {side:?}, not beside {:?} at {main:?}",
        page.side,
        page.main
    );
    assert!(side.right().0 <= width - 31.5, "{on}: the side cards end inside the page: {side:?}");
    [main, side]
}

/// The room two digits of the size of the hours over the grid need: Inter's take 15.3 points, those of the test's
/// engine 13.2, so a label that is whole here may be cut on the trader's screen.
const TWO_DIGITS: f32 = 16.0;

/// Checks that the hours over the grid of the entry hours have room for their two digits. The grid shows 7 to 23
/// at least, so 14 of them have two.
fn assert_hours_fit(nodes: &[LayoutNode], main: &LayoutNode, on: &str) {
    let of_two_digits = |n: &&LayoutNode| {
        let said = n.text.as_ref().map_or("", |t| t.text.text.as_str());
        said.len() == 2 && said.parse::<u32>().is_ok() && n.bounds.right().0 <= main.bounds.right().0
    };
    let first_row = nodes.iter().filter(of_two_digits).map(|n| n.bounds.origin.y.0).fold(f32::INFINITY, f32::min);
    let hours: Vec<_> =
        nodes.iter().filter(of_two_digits).filter(|n| (n.bounds.origin.y.0 - first_row).abs() < 1.0).collect();
    assert_eq!(
        hours.len(),
        14,
        "{on}: the hours over the grid: {:?}",
        hours.iter().map(|n| n.bounds).collect::<Vec<_>>()
    );
    for hour in hours {
        assert!(hour.bounds.size.width.0 >= TWO_DIGITS, "{on}: no room for two digits in {:?}", hour.bounds);
    }
}

/// Checks that every written text from the cards `main` and `side` down is whole and ends in its card.
fn assert_texts_whole(nodes: &[LayoutNode], [main, side]: [Bounds<Points>; 2], on: &str) {
    let written = |n: &&LayoutNode| n.text.as_ref().is_some_and(|t| !t.text.text.is_empty());
    let texts = nodes.iter().filter(written).filter(|n| n.bounds.origin.y.0 >= main.origin.y.0);
    for node in texts.filter(|n| n.bounds.origin.x.0 >= main.origin.x.0) {
        let said = node.text.as_ref().map(|t| t.text.text.as_str());
        let end = if node.bounds.origin.x.0 < side.origin.x.0 { main.right().0 } else { side.right().0 };
        // The card's padding, less what the box of a chart's last label (not its centred text) takes of it.
        assert!(node.bounds.right().0 <= end - 18.0, "{on}: {said:?} at {:?} runs past its card's {end}", node.bounds);
        assert!(is_whole(node), "{on}: {said:?} is cut in {:?}", node.bounds);
    }
}

#[test]
fn the_side_cards_of_the_analysis_stand_beside_the_main_ones_in_every_tab() {
    let _turn = take_turn();
    for words in &LANGUAGES {
        let fixture = with_an_analysis(words);
        for width in WIDTHS {
            let mut app = fixture.start(width, 1400.0, |_| {});
            open(&mut app, words.analytics);
            app.press(&format!("role:button[{}]", words.all_time)).expect("every trade");
            // The titles of the cards stand there before their figures do.
            app.wait_for_within(words.analysed, WAIT).unwrap_or_else(|e| panic!("{} at {width}: {e}", words.code));
            for tab in &words.tabs {
                let on = format!("{} at {width}, {:?}", words.code, tab.open);
                app.press(&format!("label:{}: {}", words.analytics, tab.open)).unwrap_or_else(|e| panic!("{on}: {e}"));
                app.wait_for_within(tab.side, WAIT).unwrap_or_else(|e| panic!("{on}: {e}"));
                let nodes = app.screen().layout_nodes();
                let cards = assert_beside(&nodes, tab, width, &on);
                assert_texts_whole(&nodes, cards, &on);
                if tab.main == words.tabs[0].main {
                    assert_hours_fit(&nodes, card_of(&nodes, tab.main, &on), &on);
                }
            }
        }
    }
}

#[test]
fn the_side_cards_of_the_overview_and_of_the_sync_stand_beside_the_main_ones() {
    let _turn = take_turn();
    for words in &LANGUAGES {
        let fixture = with_an_analysis(words);
        for width in WIDTHS {
            let mut app = fixture.start(width, 1400.0, |_| {});
            let mut cards_of = |page: &Beside| {
                let on = format!("{} at {width}, {:?}", words.code, page.open);
                open(&mut app, page.open);
                app.wait_for_within(page.side, WAIT).unwrap_or_else(|e| panic!("{on}: {e}"));
                let nodes = app.screen().layout_nodes();
                let cards = assert_beside(&nodes, page, width, &on);
                (nodes, cards, on)
            };
            let (nodes, cards, on) = cards_of(&words.sync);
            assert_texts_whole(&nodes, cards, &on);
            // The names of setups in the overview's recent trades end in an ellipsis: that table has its own check.
            cards_of(&words.overview);
        }
    }
}

/// What a glyph of a figure takes in `JetBrains Mono` at 14 pt, whatever the test's engine makes of it.
const FIGURE_GLYPH: f32 = 8.4;

/// The least of a setup's name the overview's table shows: `London…`, less a glyph for the engine's rounding.
const SETUP_LEAST: f32 = 40.0;

/// The latest trades a trader of large volumes has: a hundred lots in one, a symbol with a broker's suffix,
/// amounts of six figures and a long R, a setup whose name no column of the overview holds whole.
fn with_large_trades(words: &Words) -> Fixture {
    let fixture = Fixture::new();
    let results = [
        (100.0, 399_703.5, 31_976.0),
        (12.5, -118_250.0, 118_250.0),
        (12.5, 412.5, 200.0),
        (12.5, -250_000.0, 20_000.0),
        (12.5, 0.0, 50.0),
    ];
    let deals = (2_i64..)
        .zip(results)
        .flat_map(|(day, (volume, profit, risk))| {
            let at = |time: &str| format!("2026.11.{day:02} {time}");
            let traded = |deal: Deal| Deal { symbol: "XAUUSDm".into(), volume, ..deal };
            [
                traded(Deal { risk: Some(risk), ..deal(day * 10, day, &at("08:00:00"), DealEntry::In, 0.0) }),
                traded(deal(day * 10 + 1, day, &at("09:00:00"), DealEntry::Out, profit)),
            ]
        })
        .collect();
    let account = AccountInfo {
        login: "52012345".into(),
        server: "Demo".into(),
        currency: "USD".into(),
        balance: Some(1_000_000.0),
        server_offset_min: Some(0),
        ..AccountInfo::default()
    };
    let mut db = fixture.db();
    db.set_setting("language", words.code).expect("the language is chosen");
    db.upsert_batch(&DealBatch { account, deals, positions: Vec::new() }, "test").expect("the batch is stored");
    let account_id = db.accounts().expect("accounts read").first().expect("the account").id;
    for position_id in 2..=6 {
        let entry = JournalEntry { setup: "London breakout".into(), ..JournalEntry::default() };
        db.save_journal(&TradeKey { account_id, position_id, segment: 0 }, &entry).expect("the journal is stored");
    }
    drop(db);
    fixture
}

#[test]
fn the_recent_trades_of_the_overview_show_every_column_and_every_figure_whole() {
    let _turn = take_turn();
    for words in &LANGUAGES {
        let fixture = with_large_trades(words);
        for width in WIDTHS {
            let on = format!("{} at {width}", words.code);
            let mut app = fixture.start(width, 1400.0, |_| {});
            open(&mut app, words.all_time);
            app.wait_for_within("text:London breakout", WAIT).unwrap_or_else(|e| panic!("{on}: {e}"));
            let nodes = app.screen().layout_nodes();
            let card = card_of(&nodes, words.recent, &on).bounds;
            let said = |n: &LayoutNode| n.text.as_ref().map_or_default(|t| t.text.text.as_str().to_owned());
            let shown: Vec<_> = nodes
                .iter()
                .filter(|n| !said(n).is_empty())
                .filter(|n| n.bounds.origin.x.0 >= card.origin.x.0 && n.bounds.origin.x.0 < card.right().0)
                .filter(|n| n.bounds.origin.y.0 >= card.origin.y.0 && n.bounds.origin.y.0 < card.bottom().0)
                .collect();
            for node in &shown {
                // The padding of the card and the border of the table.
                let end = card.right().0 - 21.0;
                assert!(node.bounds.right().0 <= end, "{on}: {:?} runs past {end}: {:?}", said(node), node.bounds);
            }
            let all = |text: &str| {
                let found: Vec<_> = shown.iter().filter(|n| said(n) == text).map(|n| n.bounds.size.width.0).collect();
                assert!(!found.is_empty(), "{on}: {text:?} is in the table");
                found
            };
            for title in words.recent_titles {
                let title =
                    shown.iter().find(|n| said(n) == title).unwrap_or_else(|| panic!("{on}: the title {title:?}"));
                assert!(room(title) >= 1.0, "{on}: the title {:?} is cut: {}", said(title), room(title));
            }
            for figure in ["12.50", "+$399,703.50", "\u{2212}$118,250.00", "+12.5R", "\u{2212}12.5R"] {
                let needed = f32::from(u8::try_from(figure.chars().count()).expect("a short figure")) * FIGURE_GLYPH;
                let given = all(figure);
                assert!(given.iter().all(|w| *w >= needed), "{on}: {figure:?} needs {needed} points, has {given:?}");
            }
            for symbol in shown.iter().filter(|n| said(n) == "XAUUSDm") {
                assert!(room(symbol) >= 1.0, "{on}: a symbol is cut: {}", room(symbol));
            }
            let setups = all("London breakout");
            assert!(setups.iter().all(|w| *w >= SETUP_LEAST), "{on}: a setup has {setups:?} points");
        }
    }
}

/// The points `figure` takes in the monospaced font, of which a glyph takes `glyph`.
fn figure_width(figure: &str, glyph: f32) -> f32 {
    f32::from(u8::try_from(figure.chars().count()).expect("a short figure")) * glyph
}

/// The views whose whole text is `text`, right of the sidebar and from `top` down.
fn saying<'a>(nodes: &'a [LayoutNode], text: &str, top: f32) -> Vec<&'a LayoutNode> {
    starting(nodes, text)
        .into_iter()
        .filter(|n| n.bounds.origin.y.0 >= top && n.text.as_ref().is_some_and(|t| t.text.text == text))
        .collect()
}

/// The width the text of `node` was laid out in, less the padding that puts a figure under its title.
fn given(node: &LayoutNode) -> f32 {
    node.text.as_ref().expect("a text view").content.size.width.0
}

#[test]
fn the_trades_page_shows_every_column_and_every_large_figure_whole() {
    let _turn = take_turn();
    for words in &LANGUAGES {
        let fixture = with_large_trades(words);
        for width in WIDTHS {
            let on = format!("{} at {width}", words.code);
            let mut app = fixture.start(width, 1000.0, |_| {});
            open(&mut app, words.trades);
            app.wait_for_within("text:London breakout", WAIT).unwrap_or_else(|e| panic!("{on}: {e}"));
            let nodes = app.screen().layout_nodes();
            // From the titles of the table down: the filters over it have some of the same names.
            let hold = starting(&nodes, words.trades_titles[4]);
            let top =
                hold.first().unwrap_or_else(|| panic!("{on}: the title of the hold time")).bounds.origin.y.0 - 1.0;
            for title in words.trades_titles {
                let found = saying(&nodes, title, top);
                let shown = found.first().unwrap_or_else(|| panic!("{on}: the title {title:?}"));
                assert!(room(shown) >= 1.0, "{on}: the title {title:?} is cut: {}", room(shown));
            }
            for figure in ["100.00", "12.50", "+$399,703.50", "\u{2212}$118,250.00", "+12.5R", "\u{2212}12.5R"] {
                let (needed, found) = (figure_width(figure, FIGURE_GLYPH), saying(&nodes, figure, top));
                assert!(!found.is_empty(), "{on}: {figure:?} is in the table");
                for node in found {
                    assert!(given(node) >= needed, "{on}: {figure:?} needs {needed} points, has {}", given(node));
                }
            }
            for symbol in saying(&nodes, "XAUUSDm", top) {
                assert!(room(symbol) >= 1.0, "{on}: a symbol is cut: {}", room(symbol));
            }
            // The last column ends inside the page: nothing is left to scroll to.
            let journaled = saying(&nodes, words.journaled, top);
            assert_eq!(journaled.len(), 5, "{on}: each trade says it is journalled");
            for node in journaled {
                let end = width - 32.0 - 8.0;
                assert!(node.bounds.right().0 <= end, "{on}: the journal runs past {end}: {:?}", node.bounds);
            }
        }
    }
}

/// What a glyph of a figure takes in `JetBrains Mono` at 12 pt.
const SMALL_FIGURE_GLYPH: f32 = 7.2;

/// The border of a day of the small month, one side.
const DAY_BORDER: f32 = 1.0;

/// The least part of its size a figure of six digits is drawn at in the small month.
const DAY_SCALE: f32 = 0.85;

#[test]
fn a_day_of_six_figures_stays_in_its_cell_of_the_small_month() {
    let _turn = take_turn();
    for words in &LANGUAGES {
        let fixture = with_large_trades(words);
        for width in WIDTHS {
            let on = format!("{} at {width}", words.code);
            let mut app = fixture.start(width, 1400.0, |_| {});
            app.wait_for_within("text:+399,704", WAIT).unwrap_or_else(|e| panic!("{on}: {e}"));
            let nodes = app.screen().layout_nodes();
            let card = card_of(&nodes, words.small_month, &on).bounds;
            for figure in ["+399,704", "\u{2212}118,250", "+412", "\u{2212}250,000"] {
                let found = saying(&nodes, figure, card.origin.y.0);
                let [day] = found.as_slice() else { panic!("{on}: one day made {figure:?}: {found:?}") };
                let cell = nodes.iter().find(|n| n.id == day.parent).expect("the cell of the day").bounds;
                let (needed, given) = (figure_width(figure, SMALL_FIGURE_GLYPH), given(day));
                let (from, to) = (cell.origin.x.0 + DAY_BORDER, cell.right().0 - DAY_BORDER);
                // The box is the inside of the cell, no more and no less: a box as wide as its text gives a long
                // figure nothing to shrink into, and it runs over the borders.
                assert!(
                    (day.bounds.origin.x.0 - from).abs() <= 0.5 && (day.bounds.right().0 - to).abs() <= 0.5,
                    "{on}: {figure:?} needs {needed} points and stands at {:?}, its cell from {from} to {to}",
                    day.bounds
                );
                assert!(given >= needed * DAY_SCALE, "{on}: {figure:?} is drawn at {} of its size", given / needed);
            }
        }
    }
}
