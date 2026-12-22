//! Getting around without the sidebar: the shortcuts Settings lists, going back and forward, the menu a right
//! click opens on a trade, and what happens to what was typed on a page that is left.

mod support;

use nsh_core::{MouseButton, platform::Os};
use nsh_testing::{DialogAnswer, Headless};
use support::{Fixture, WAIT, wait_until};
use tradelens_core::{
    AccountInfo, Db, Deal, DealBatch, DealEntry, DealKind, Gaps, ManualTrade, Side, TradeKey, review::Period,
    time::parse_mt5_time,
};

/// What says each page is the one on screen: the line under its title.
const TRADES: &str = "Gom từ các deal theo position; bấm một lệnh để mở nhật ký";
const MISSED: &str = "Setup đúng nhưng không vào — ghi lại để biết do dự tốn bao nhiêu.";
const REVIEW: &str = "Nhìn lại tuần/tháng, trả lời câu hỏi tổng kết và dọn hàng chờ xem lại.";
const PLAYBOOK: &str = "Mỗi setup một bộ quy tắc, checklist và ảnh mẫu, kèm số liệu thật.";
const CLOUD: &str = "Dùng TradeLens trên nhiều máy và không lo mất nhật ký";
const MANUAL: &str = "role:button[Lưu & nhập tiếp]";

fn time(text: &str) -> i64 {
    parse_mt5_time(text).expect("a time")
}

/// Two trades typed by hand (EURUSD, then XAUUSD a day later) and one of the terminal (GBPJPY, the latest).
fn seed(db: &mut Db) {
    let account = db
        .upsert_account(&AccountInfo {
            login: "52012345".into(),
            server: "Demo".into(),
            currency: "USD".into(),
            ..AccountInfo::default()
        })
        .expect("the account is stored");
    for (symbol, day) in [("EURUSD", 17), ("XAUUSD", 18)] {
        db.add_manual_trade(
            account,
            &ManualTrade {
                symbol: symbol.into(),
                side: Side::Long,
                volume: Some(0.5),
                open_time: time(&format!("2026.11.{day} 08:00:00")),
                open_price: Some(1.0850),
                close_time: Some(time(&format!("2026.11.{day} 09:00:00"))),
                close_price: Some(1.0860),
                date_only: false,
                sl: 1.0830,
                tp: 0.0,
                profit: Some(25.0),
                commission: 0.0,
                swap: 0.0,
                result_r: None,
            },
        )
        .expect("the trade is stored");
    }
    let deal = |ticket: i64, at: &str, kind: DealKind, entry: DealEntry, profit: f64| Deal {
        ticket,
        order: ticket,
        position_id: 9_001,
        time_msc: time(at),
        symbol: "GBPJPY".into(),
        kind,
        entry,
        volume: 0.5,
        price: 190.0,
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
        reason: None,
    };
    db.upsert_batch(
        &DealBatch {
            account: AccountInfo {
                login: "52012345".into(),
                server: "Demo".into(),
                currency: "USD".into(),
                balance: Some(10_000.0),
                ..AccountInfo::default()
            },
            deals: vec![
                deal(90_011, "2026.11.19 08:00:00", DealKind::Buy, DealEntry::In, 0.0),
                deal(90_012, "2026.11.19 09:00:00", DealKind::Sell, DealEntry::Out, 40.0),
            ],
            positions: Vec::new(),
        },
        "test",
    )
    .expect("the deals are stored");
}

/// The app over `fixture`, with a keyboard that reaches it.
fn start(fixture: &Fixture) -> Headless {
    fixture.start(1400.0, 1100.0, |config| config.environment.os = Os::Linux)
}

fn shows(app: &mut Headless, text: &str) {
    app.wait_for_within(text, WAIT).unwrap_or_else(|error| panic!("{text:?} should show: {error}"));
}

fn trade_button(symbol: &str) -> String {
    format!("role:button[Mở nhật ký lệnh {symbol}]")
}

/// Opens the trades page with its three trades read.
fn open_trades(app: &mut Headless) {
    app.press_key("ctrl+2").expect("the shortcut of the trades page");
    shows(app, TRADES);
    shows(app, "Hiển thị 3 / 3 lệnh");
}

/// Opens a trade from the list.
fn open_trade(app: &mut Headless, symbol: &str) {
    shows(app, &trade_button(symbol));
    app.press(&trade_button(symbol)).expect("the trade opens");
    on_trade(app, symbol);
}

/// Waits for the page of the trade on `symbol`.
fn on_trade(app: &mut Headless, symbol: &str) {
    shows(app, "Nhật ký lệnh");
    shows(app, &format!("text:/· {symbol}$/"));
}

/// The key of the trade on `symbol`.
fn key_of(db: &Db, symbol: &str) -> TradeKey {
    let deals = db.deals(None).expect("the deals read");
    let deal = deals.iter().find(|deal| deal.1.symbol == symbol).expect("a deal of the symbol");
    TradeKey { account_id: deal.0, position_id: deal.1.position_id, segment: 0 }
}

#[test]
fn the_number_keys_open_the_pages_of_the_trading_group_in_the_sidebars_order() {
    let fixture = Fixture::new();
    let mut app = start(&fixture);
    for (key, page) in [("ctrl+2", TRADES), ("ctrl+7", REVIEW), ("ctrl+8", MISSED), ("ctrl+9", "Trợ lý AI đang tắt")]
    {
        app.press_key(key).expect("a key");
        shows(&mut app, page);
    }
    app.press_key("ctrl+1").expect("a key");
    shows(&mut app, "Net P/L");
}

#[test]
fn ctrl_n_opens_the_entry_of_a_trade_from_any_page() {
    let fixture = Fixture::new();
    let mut app = start(&fixture);
    app.press_key("ctrl+8").expect("a key");
    shows(&mut app, MISSED);
    app.press_key("ctrl+n").expect("a key");
    shows(&mut app, MANUAL);
}

#[test]
fn ctrl_shift_s_opens_the_cloud_page_while_nobody_is_signed_in() {
    let fixture = Fixture::new();
    let mut app = start(&fixture);
    app.press_key("ctrl+shift+s").expect("a key");
    shows(&mut app, CLOUD);
}

#[test]
fn the_shortcuts_of_the_pages_wait_while_the_search_is_open() {
    let fixture = Fixture::new();
    let mut app = start(&fixture);
    app.press_key("ctrl+k").expect("a key");
    shows(&mut app, "label:Tìm trong nhật ký");
    app.press_key("ctrl+2").expect("a key");
    app.press_key("ctrl+k").expect("a key");
    app.wait_for_gone("label:Tìm trong nhật ký", WAIT).expect("the search closes");
    assert!(!app.screen().shows(TRADES), "the page under the search did not change");
}

#[test]
fn going_back_and_forward_walks_the_pages_and_the_trades_opened() {
    let fixture = Fixture::new();
    seed(&mut fixture.db());
    let mut app = start(&fixture);
    open_trades(&mut app);
    open_trade(&mut app, "XAUUSD");
    app.press_key("ctrl+8").expect("a key");
    shows(&mut app, MISSED);

    app.press_key("alt+left").expect("a key");
    on_trade(&mut app, "XAUUSD");
    app.press_key("alt+left").expect("a key");
    shows(&mut app, "Hiển thị 3 / 3 lệnh");
    app.press_key("alt+right").expect("a key");
    on_trade(&mut app, "XAUUSD");

    // The side buttons of a mouse do the same.
    app.press_button("Nhật ký lệnh", None, MouseButton::Forward).expect("the forward button");
    shows(&mut app, MISSED);
    app.press_button(MISSED, None, MouseButton::Back).expect("the back button");
    on_trade(&mut app, "XAUUSD");
}

#[test]
fn going_back_closes_a_form_open_over_the_page_first() {
    let fixture = Fixture::new();
    let mut app = start(&fixture);
    app.press_key("ctrl+8").expect("a key");
    shows(&mut app, MISSED);
    app.press_key("ctrl+n").expect("a key");
    shows(&mut app, MANUAL);
    app.press_key("alt+left").expect("a key");
    shows(&mut app, "Hiển thị 0 / 0 lệnh");
    app.press_key("alt+left").expect("a key");
    shows(&mut app, MISSED);
}

#[test]
fn going_back_passes_over_a_trade_that_was_deleted() {
    let fixture = Fixture::new();
    seed(&mut fixture.db());
    let mut app = start(&fixture);
    app.press_key("ctrl+8").expect("a key");
    shows(&mut app, MISSED);
    open_trades(&mut app);
    open_trade(&mut app, "XAUUSD");
    app.on_dialog(|_| DialogAnswer::Press("Xoá lệnh".to_owned()));
    app.press("role:button[Xoá lệnh]").expect("the delete button");
    shows(&mut app, "Hiển thị 2 / 2 lệnh");
    // Behind the list are the trade, which is gone, and the list it was opened from, which is on screen: one
    // press goes past both.
    app.press_key("alt+left").expect("a key");
    shows(&mut app, MISSED);
}

#[test]
fn j_and_k_step_through_the_trades_but_not_while_typing() {
    let fixture = Fixture::new();
    seed(&mut fixture.db());
    let mut app = start(&fixture);
    open_trades(&mut app);
    open_trade(&mut app, "XAUUSD");
    // The list runs newest first: the next trade in time is the one above.
    app.press_key("j").expect("a key");
    on_trade(&mut app, "GBPJPY");
    app.press_key("k").expect("a key");
    on_trade(&mut app, "XAUUSD");
    app.press_key("k").expect("a key");
    on_trade(&mut app, "EURUSD");

    app.type_text("label:Ghi chú", "bán ở kháng cự ").expect("the notes take the focus");
    app.press_key("j").expect("a key");
    app.wait_until("the j in the notes", WAIT, |screen| {
        screen.input_text("label:Ghi chú") == Ok(Some("bán ở kháng cự j"))
    })
    .expect("a j is a letter while typing");
    shows(&mut app, "Có thay đổi chưa lưu");
    assert!(app.screen().matches("text:/· EURUSD$/").expect("a selector"), "a j typed in the notes stays there");
}

#[test]
fn a_journal_being_written_is_saved_when_another_page_is_asked_for() {
    let fixture = Fixture::new();
    seed(&mut fixture.db());
    let mut app = start(&fixture);
    open_trades(&mut app);
    open_trade(&mut app, "XAUUSD");
    app.type_text("label:Ghi chú", "vào theo kế hoạch").expect("notes are typed");
    shows(&mut app, "Có thay đổi chưa lưu");
    app.press("role:button[Playbook]").expect("a row of the sidebar");
    shows(&mut app, PLAYBOOK);
    let db = fixture.db();
    let key = key_of(&db, "XAUUSD");
    let notes = db.journal(&key).expect("the journal reads").map(|entry| entry.notes);
    assert_eq!(notes.as_deref(), Some("vào theo kế hoạch"), "saved before the page went");
}

#[test]
fn the_answers_of_a_review_are_saved_when_another_page_is_asked_for() {
    // No account: the page then counts the week on the machine's own clock, as the test does.
    let fixture = Fixture::new();
    let mut app = start(&fixture);
    app.press_key("ctrl+7").expect("a key");
    shows(&mut app, "role:button[Điểm kỷ luật: 4 sao]");
    app.press("role:button[Điểm kỷ luật: 4 sao]").expect("a grade");
    shows(&mut app, "Chưa lưu — bấm Lưu tổng kết trước khi đổi kỳ");
    app.press_key("ctrl+8").expect("a key");
    shows(&mut app, MISSED);
    let start = Period::Week.bounds(chrono::Local::now().date_naive()).0;
    let stored = fixture.db().review(None, Period::Week, start).expect("the review reads");
    assert_eq!(stored.map(|review| review.rating), Some(4), "saved before the page went");
}

#[test]
fn a_trade_half_typed_is_asked_about_before_its_form_is_left() {
    let fixture = Fixture::new();
    let mut app = start(&fixture);
    app.press_key("ctrl+n").expect("a key");
    shows(&mut app, MANUAL);
    app.type_text("label:Symbol", "XAUUSD").expect("a symbol");

    app.on_dialog(|dialog| {
        assert_eq!(dialog.title.as_deref(), Some("Rời trang mà chưa lưu?"));
        DialogAnswer::Press("Huỷ".to_owned())
    });
    app.press("role:button[Playbook]").expect("a row of the sidebar");
    app.wait(std::time::Duration::from_millis(400)).expect("the app runs");
    assert!(app.screen().matches(MANUAL).expect("a selector"), "declining stays on the form");

    app.on_dialog(|_| DialogAnswer::Press("Rời đi, không lưu".to_owned()));
    app.press("role:button[Playbook]").expect("a row of the sidebar");
    shows(&mut app, PLAYBOOK);
}

#[test]
fn a_form_nothing_was_typed_in_is_left_without_a_question() {
    let fixture = Fixture::new();
    let mut app = start(&fixture);
    app.press_key("ctrl+n").expect("a key");
    shows(&mut app, MANUAL);
    // No handler for a dialog: one that opened would keep the form on screen.
    app.press_key("ctrl+8").expect("a key");
    shows(&mut app, MISSED);
}

#[test]
fn a_right_click_offers_what_can_be_done_with_the_trade() {
    let fixture = Fixture::new();
    seed(&mut fixture.db());
    let mut app = start(&fixture);
    open_trades(&mut app);
    app.right_click(&trade_button("XAUUSD")).expect("a right click");
    shows(&mut app, "role:menuitem[Sửa lệnh]");
    app.press("role:menuitem[Sửa lệnh]").expect("a line of the menu");
    shows(&mut app, "Sửa lệnh");
    shows(&mut app, "role:button[Lưu thay đổi]");

    // A trade of the terminal keeps its facts: nothing to edit.
    app.press("role:button[Huỷ]").expect("cancel");
    on_trade(&mut app, "XAUUSD");
    app.press("role:button[‹ Lệnh]").expect("back to the list");
    shows(&mut app, "Hiển thị 3 / 3 lệnh");
    app.right_click(&trade_button("GBPJPY")).expect("a right click");
    shows(&mut app, "role:menuitem[Chia sẻ]");
    assert!(!app.screen().matches("role:menuitem[Sửa lệnh]").expect("a selector"), "a trade of MT5 is not edited");
    app.press_key("escape").expect("a key");
    app.wait_for_gone("role:menuitem[Chia sẻ]", WAIT).expect("Escape closes the menu");
}

#[test]
fn a_trade_is_deleted_from_its_menu_after_a_question() {
    let fixture = Fixture::new();
    seed(&mut fixture.db());
    let mut app = start(&fixture);
    open_trades(&mut app);
    app.on_dialog(|_| DialogAnswer::Press("Xoá lệnh".to_owned()));
    app.right_click(&trade_button("EURUSD")).expect("a right click");
    shows(&mut app, "role:menuitem[Xoá lệnh]");
    app.press("role:menuitem[Xoá lệnh]").expect("a line of the menu");
    shows(&mut app, "Hiển thị 2 / 2 lệnh");
    let db = fixture.db();
    wait_until("the deals being gone", || {
        db.deals(None).expect("the deals read").iter().all(|(_, deal)| deal.symbol != "EURUSD")
    });
}
