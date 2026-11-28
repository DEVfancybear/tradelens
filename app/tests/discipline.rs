//! Accounts and discipline, the daily journal and the settings, headless on the real engine
//! over a database in a temporary data directory.

mod common;

use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate};
use nsh_core::{Checked, platform::Os};
use nsh_testing::{Headless, Screen};
use tradelens_core::{
    ChecklistItem, DayNote, Db, Deal, DealBatch, DealEntry, DealKind,
    catalog::{FieldDef, FieldKind, FieldScope, Requirement},
    model::{AccountInfo, JournalEntry, TradeKey},
};

mod server_clock;
mod support;
use support::{WAIT, wait_until};

const HOUR_MS: i64 = 3_600_000;

struct Fixture(support::Fixture);

impl std::ops::Deref for Fixture {
    type Target = support::Fixture;

    fn deref(&self) -> &support::Fixture {
        &self.0
    }
}

impl Fixture {
    fn new() -> Self {
        Self(support::Fixture::new())
    }

    fn start(&self) -> Headless {
        self.0.start(1280.0, 1100.0, |_| {})
    }
}

fn now_ms() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after 1970")
            .as_millis(),
    )
    .expect("milliseconds fit")
}

fn deal(ticket: i64, position: i64, at_ms: i64, kind: DealKind, entry: DealEntry, profit: f64) -> Deal {
    Deal {
        ticket,
        order: ticket,
        position_id: position,
        time_msc: at_ms,
        symbol: "EURUSD".into(),
        kind,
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
        gaps: tradelens_core::Gaps::NONE,
        reason: None,
    }
}

/// One account whose server runs on UTC, so the times below are the machine's today, and one
/// trade that closed a moment ago with `profit`.
fn seed_today(db: &mut Db, profit: f64) -> i64 {
    let exit = now_ms();
    let batch = DealBatch {
        account: AccountInfo {
            login: "52012345".into(),
            server: "Demo".into(),
            currency: "USD".into(),
            balance: Some(10_000.0),
            ..AccountInfo::default()
        },
        deals: vec![
            deal(10, 1, exit - HOUR_MS / 2, DealKind::Buy, DealEntry::In, 0.0),
            deal(11, 1, exit, DealKind::Sell, DealEntry::Out, profit),
        ],
        positions: Vec::new(),
    };
    db.upsert_batch(&batch, "test").expect("the batch is stored");
    server_clock::on_utc(db);
    db.accounts().expect("accounts read").remove(0).id
}

fn open_accounts(app: &mut Headless) {
    app.press("role:button[Tài khoản & kỷ luật]").expect("the accounts row is a button");
    app.wait_for("Quy tắc kỷ luật").expect("the page opens");
}

#[test]
fn saving_the_rules_updates_the_status_of_today() {
    let fixture = Fixture::new();
    let account = seed_today(&mut fixture.db(), -40.0);
    let mut app = fixture.start();
    open_accounts(&mut app);
    app.wait_for("Chưa bật quy tắc nào: bật ở khối Quy tắc kỷ luật.").expect("no rule is on yet");

    app.press("label:Lỗ tối đa trong ngày").expect("the loss rule has a switch");
    app.press("role:button[Lưu quy tắc]").expect("the save button works");
    let db = fixture.db();
    wait_until("the rules being saved", || db.rules(account).expect("rules read").max_daily_loss.is_some());
    assert_eq!(db.rules(account).expect("rules read").max_daily_loss, Some(300.0));

    app.wait_for("Lỗ trong ngày").expect("the status shows the rule that is on now");
    app.wait_for("\u{2212}$40.00 / $300.00").expect("today's loss against the limit");
    app.wait_for("Đã lưu quy tắc").expect("the page says so");
}

#[test]
fn emptying_a_limit_keeps_its_rule_on_and_its_field_there() {
    let fixture = Fixture::new();
    let account = seed_today(&mut fixture.db(), -40.0);
    // Backspace only reaches the focused field on the Linux key map.
    let mut app = fixture.0.start(1280.0, 1100.0, |config| config.environment.os = Os::Linux);
    open_accounts(&mut app);
    app.press("label:Số lệnh tối đa mỗi ngày").expect("the trades rule has a switch");
    app.wait_for_within("label:Số lệnh tối đa mỗi ngày: giá trị", WAIT).expect("its field shows once it is on");
    // Typing gives the field the focus; then every digit is erased.
    app.type_text("label:Số lệnh tối đa mỗi ngày: giá trị", "9").expect("the field takes the focus");
    for _ in 0..6 {
        app.press_key("Backspace").expect("a digit is erased");
    }
    // The field is still there to type in: read as off, the rule had taken it away.
    app.type_text("label:Số lệnh tối đa mỗi ngày: giá trị", "2").expect("a new limit is typed");
    app.press("role:button[Lưu quy tắc]").expect("the save button works");
    let db = fixture.db();
    wait_until("the new limit being saved", || db.rules(account).expect("rules read").max_daily_trades == Some(2));
}

#[test]
fn a_rule_that_is_broken_is_listed_with_its_day() {
    let fixture = Fixture::new();
    let account = seed_today(&mut fixture.db(), -400.0);
    fixture
        .db()
        .save_rules(account, &tradelens_core::Rules { max_daily_loss: Some(300.0), ..Default::default() })
        .expect("rules are stored");
    let mut app = fixture.start();
    open_accounts(&mut app);
    app.wait_for("Lỗ trong ngày 400.00 vượt giới hạn 300.00").expect("the violation is listed");
    app.wait_for("vi phạm · tuân thủ 0.0% số ngày").expect("the day traded was broken");
    assert!(app.screen().shows(&Local::now().format("%d/%m").to_string()), "the day is shown");
}

#[test]
fn pressing_a_violation_opens_the_trades_behind_it() {
    let fixture = Fixture::new();
    let account = seed_today(&mut fixture.db(), -400.0);
    fixture
        .db()
        .save_rules(account, &tradelens_core::Rules { max_daily_loss: Some(300.0), ..Default::default() })
        .expect("rules are stored");
    let mut app = fixture.start();
    open_accounts(&mut app);
    let day = Local::now().format("%d/%m").to_string();
    let row = format!("label:Xem lệnh của vi phạm {day}: Lỗ trong ngày 400.00 vượt giới hạn 300.00");
    app.wait_for_within(&row, WAIT).expect("the violation is a button");
    app.press(&row).expect("opens its trades");
    app.wait_for_within(&format!("Đang xem: Vi phạm {day}"), WAIT).expect("the trades list says what it shows");
    app.wait_for_within("EURUSD", WAIT).expect("the day's losing trade is listed");
}

#[test]
fn the_day_and_the_violations_name_the_account_they_measure() {
    let fixture = Fixture::new();
    let mut db = fixture.db();
    // An account with no trades listed first, as the Notion journal is, with limits of its own.
    let journal = AccountInfo { login: "7".into(), server: "Demo".into(), ..AccountInfo::default() };
    let journal_id = db.upsert_account(&journal).expect("the journal account is stored");
    let limits = tradelens_core::Rules { max_daily_loss: Some(300.0), ..Default::default() };
    db.save_rules(journal_id, &limits).expect("its rules are stored");
    let trading = seed_today(&mut db, -400.0);
    db.save_rules(trading, &limits).expect("rules are stored");
    let mut app = fixture.start();
    open_accounts(&mut app);
    // Each title shows on its card, in the picker and on the details; the one measured, twice more.
    let shown = |app: &Headless, title: &str| app.screen().texts().iter().filter(|t| **t == title).count();
    app.wait_for_within("Không có vi phạm nào trong 30 ngày qua.", WAIT).expect("the journal broke nothing");
    assert_eq!(shown(&app, "7 · Demo"), shown(&app, "52012345 · Demo") + 4, "the journal's cards are named");

    app.press("role:button[Tài khoản 52012345]").expect("the trading account's card is a button");
    app.wait_for_within("Lỗ trong ngày 400.00 vượt giới hạn 300.00", WAIT).expect("its violation is listed");
    assert_eq!(shown(&app, "52012345 · Demo"), shown(&app, "7 · Demo") + 4, "the trading account's cards are named");
}

#[test]
fn editing_the_checklist_keeps_the_ids_of_the_items() {
    let fixture = Fixture::new();
    seed_today(&mut fixture.db(), 10.0);
    let mut db = fixture.db();
    db.save_checklist(
        None,
        &[
            ChecklistItem { id: 0, text: "Cùng chiều trend H4".into() },
            ChecklistItem { id: 0, text: "Có vùng cản".into() },
        ],
    )
    .expect("the checklist is stored");
    let before = db.checklist(None).expect("reads");
    let mut app = fixture.start();
    open_accounts(&mut app);
    app.wait_for("Cùng chiều trend H4").expect("the items show");

    app.type_text("label:Checklist dùng chung: mục 1", " (đã sửa)").expect("renames");
    app.submit("label:Checklist dùng chung: mục 1").expect("Enter keeps the name");
    app.type_text("label:Checklist dùng chung: mục mới", "Risk 1.5%").expect("types a new item");
    app.submit("label:Checklist dùng chung: mục mới").expect("Enter adds it");

    wait_until("the checklist being saved", || db.checklist(None).expect("reads").len() == 3);
    let after = db.checklist(None).expect("reads");
    assert_eq!(after[0].id, before[0].id, "the renamed item keeps its id");
    assert_eq!(after[0].text, "Cùng chiều trend H4 (đã sửa)");
    assert_eq!(after[1], before[1], "the untouched item is the same");
    assert_eq!(after[2].text, "Risk 1.5%");
    assert!(after[2].id > before[1].id, "the new item has an id of its own");
}

#[test]
fn a_removed_checklist_item_stays_removed_on_the_next_visit() {
    let fixture = Fixture::new();
    seed_today(&mut fixture.db(), 10.0);
    let mut db = fixture.db();
    db.save_checklist(None, &[ChecklistItem { id: 0, text: "kkkk".into() }]).expect("the item is stored");
    {
        let mut app = fixture.start();
        open_accounts(&mut app);
        app.wait_for_within("label:Xoá mục kkkk", WAIT).expect("the item shows with its remove button");
        app.press("label:Xoá mục kkkk").expect("removes the item");
        // The row goes at once; the save must still be done after the row that asked for it is gone.
        wait_until("the removal being stored", || db.checklist(None).expect("reads").is_empty());
    }
    let mut again = fixture.start();
    open_accounts(&mut again);
    again.wait_for_within("52012345 · Demo", WAIT).expect("the accounts are read");
    assert_eq!(
        again.screen().input_text("label:Checklist dùng chung: mục 1").ok().flatten(),
        None,
        "the item does not come back"
    );
}

#[test]
fn account_details_are_saved() {
    let fixture = Fixture::new();
    let account = seed_today(&mut fixture.db(), 5.0);
    let mut app = fixture.start();
    open_accounts(&mut app);
    app.wait_for("Thông tin tài khoản").expect("the details card shows");
    app.type_text("label:Tên hiển thị", "IC Markets").expect("types a name");
    app.press("role:button[Lưu thông tin]").expect("saves");
    let db = fixture.db();
    wait_until("the account being renamed", || {
        db.accounts().expect("reads").iter().any(|a| a.id == account && a.name == "IC Markets")
    });
    assert_eq!(db.accounts().expect("reads")[0].server_offset_min, Some(0), "the server offset is kept as it was");
    app.wait_for("Đã lưu thông tin").expect("the page says so");
}

#[test]
fn an_account_is_deleted_with_its_trades_after_saying_yes() {
    let fixture = Fixture::new();
    let real = seed_today(&mut fixture.db(), 5.0);
    // A copy of the first account's deals under another login (as a terminal still signing in once
    // stored under login 0, which is now refused), journalled.
    let mut db = fixture.db();
    let phantom = DealBatch {
        account: AccountInfo { login: "7".into(), server: "Demo".into(), ..AccountInfo::default() },
        deals: vec![deal(10, 1, now_ms(), DealKind::Buy, DealEntry::In, 0.0)],
        positions: Vec::new(),
    };
    let phantom_id = db.upsert_batch(&phantom, "test").expect("the copy is stored").account_id;
    let trade = |account_id| TradeKey { account_id, position_id: 1, segment: 0 };
    let note = JournalEntry { notes: "ghi trên bản sao".into(), ..JournalEntry::default() };
    db.save_journal(&trade(phantom_id), &note).expect("the copy's trade is journalled");
    let mut app = fixture.start();
    open_accounts(&mut app);
    app.press("role:button[Tài khoản 7]").expect("the copy's card is a button");
    app.wait_for_within("7 · Demo", WAIT).expect("its details show");

    app.on_dialog(|dialog| {
        let title = dialog.title.clone().unwrap_or_default();
        assert!(title.contains("Xoá tài khoản"), "{title}");
        let message = dialog.message.clone().unwrap_or_default();
        assert!(message.contains("1 ghi chú bạn viết trên tài khoản này"), "says the note moves: {message}");
        assert!(message.contains("cập nhật TradeLens trên mọi máy"), "{message}");
        nsh_testing::DialogAnswer::Press("Xoá".to_owned())
    });
    app.press("role:button[Xoá tài khoản]").expect("the delete button");
    // The question comes once what the deletion does is read: the app runs meanwhile, to ask it.
    app.wait_until("the copy being deleted", WAIT, |_| {
        db.accounts().expect("reads").iter().all(|a| a.id != phantom_id)
    })
    .expect("the copy is deleted");
    let left: Vec<String> = db.accounts().expect("reads").into_iter().map(|a| a.login).collect();
    assert_eq!(left, ["52012345"], "the real account stays");
    assert_eq!(db.deals(None).expect("deals").len(), 2, "with its own deals only");
    let moved = db.journal(&trade(real)).expect("reads").expect("the note moved to the real account");
    assert_eq!(moved.notes, "ghi trên bản sao");
    app.wait_until("the card going", WAIT, |s| !s.shows("7 · Demo")).expect("the page reads again");
}

fn open_journal(app: &mut Headless) {
    app.press("role:button[Nhật ký ngày]").expect("the journal row is a button");
    app.wait_for("Kế hoạch và tổng kết").expect("the page opens");
    // The form appears once the day is read; typing before would be overwritten by what was read.
    app.wait_for("label:Kế hoạch ngày").expect("the day is read and the form is there");
}

#[test]
fn a_daily_note_is_saved_and_comes_back_on_the_next_run() {
    let fixture = Fixture::new();
    seed_today(&mut fixture.db(), 25.0);
    let today = Local::now().date_naive();
    {
        let mut app = fixture.start();
        open_journal(&mut app);
        app.wait_for("Lệnh trong ngày").expect("the day's trades card shows");
        app.wait_for("+$25.00").expect("the day's result shows");
        app.type_text("label:Kế hoạch ngày", "Chờ tin 19:30, không vào lệnh trước đó").expect("types the plan");
        app.press("role:button[Lưu nhật ký]").expect("saves");
        let db = fixture.db();
        wait_until("the note being saved", || db.day_note(0, today).expect("reads").plan.starts_with("Chờ tin"));
        app.wait_until("the saved note", WAIT, |screen| {
            screen.texts().iter().any(|t| t.starts_with("Tự động lưu · đã lưu lúc"))
        })
        .expect("the page says when");
    }
    let mut again = fixture.start();
    open_journal(&mut again);
    again
        .wait_until("the plan back in its box", WAIT, |screen| {
            screen.input_text("label:Kế hoạch ngày") == Ok(Some("Chờ tin 19:30, không vào lệnh trước đó"))
        })
        .expect("the plan is there again");
}

#[test]
fn the_form_of_the_day_shows_the_traders_own_properties() {
    let fixture = Fixture::new();
    seed_today(&mut fixture.db(), 5.0);
    fixture
        .db()
        .save_field_def(&FieldDef {
            id: 0,
            scope: FieldScope::Day,
            key: "sleep".into(),
            label: "Giấc ngủ".into(),
            kind: FieldKind::Text,
            options: Vec::new(),
            max: None,
            required: Requirement::Optional,
            analysed: false,
            position: 0,
            archived: false,
        })
        .expect("a day property is defined");
    let mut app = fixture.start();
    open_journal(&mut app);
    app.wait_for("Giấc ngủ").expect("the property is in the form");
    app.type_text("label:Giấc ngủ", "7 tiếng").expect("types a value");
    app.press("role:button[Lưu nhật ký]").expect("saves");
    let db = fixture.db();
    let today = Local::now().date_naive();
    wait_until("the value being saved", || !db.day_values(0, today).expect("reads").is_empty());
    assert_eq!(
        db.day_values(0, today).expect("reads").get("sleep"),
        Some(&tradelens_core::catalog::FieldValue::Text("7 tiếng".into()))
    );
}

#[test]
fn going_to_another_day_saves_the_edits_of_this_one() {
    let fixture = Fixture::new();
    seed_today(&mut fixture.db(), 5.0);
    let today = Local::now().date_naive();
    let mut app = fixture.start();
    open_journal(&mut app);
    app.type_text("label:Tổng kết cuối ngày", "Giữ kỷ luật").expect("types the review");
    app.press("role:button[Ngày trước]").expect("goes to yesterday");
    let db = fixture.db();
    wait_until("the review being saved on leaving", || db.day_note(0, today).expect("reads").review == "Giữ kỷ luật");
}

#[test]
fn settings_are_kept_in_the_database() {
    let fixture = Fixture::new();
    let mut app = fixture.start();
    common::press_until(&mut app, "role:button[Cài đặt]", |screen| screen.shows("Chế độ màu"));

    common::toggle_on(&mut app, "role:button[Chế độ màu: Sáng]");
    common::toggle_on(&mut app, "role:button[Giờ hiển thị: Giờ server]");
    let db = fixture.db();
    wait_until("the settings being saved", || {
        db.setting("appearance").expect("reads").as_deref() == Some("light")
            && db.setting("time_display").expect("reads").as_deref() == Some("server")
    });
}

#[test]
fn opening_a_day_of_the_calendar_shows_that_days_journal() {
    let fixture = Fixture::new();
    // The 15th of last month, whatever today is.
    let first_of_month = Local::now().date_naive().with_day(1).expect("every month has a first");
    let day = first_of_month.pred_opt().expect("a day before").with_day(15).expect("every month has a 15th");
    let note = DayNote { plan: "Ghi chú của ngày cũ".into(), ..DayNote::default() };
    fixture.db().save_day_note(0, day, &note).expect("the note is stored");
    let mut app = fixture.start();

    app.press("role:button[Lịch P/L]").expect("the calendar row is a button");
    app.wait_for("Kết quả tháng").expect("the page opens");
    let last_month = format!("Tháng {}, {}", day.month(), day.year());
    let cell = format!("role:button[Xem ngày {}]", day.format("%d/%m"));
    // The day card's title ("Thứ 5, 15/10") names the picked day; "." stands for the "/" between day
    // and month, which would end the pattern.
    let title = format!("text:/, {}$/", day.format("%d.%m"));
    // Once its data is read the page opens on the latest month with trades (here the current one),
    // which undoes a "Tháng trước" pressed before that; and a press that lands while the month is
    // drawn again is lost. So last month is asked for again while it is not shown, and the day is
    // picked again until the card follows.
    let picked = (0..10).any(|_| {
        if !app.screen().shows(&last_month) {
            let _pressed = app.press("role:button[Tháng trước]");
            let _drawn = app.wait_for_within(&cell, Duration::from_secs(2));
            return false;
        }
        app.press(&cell).is_ok() && app.wait_for_within(&title, Duration::from_secs(2)).is_ok()
    });
    assert!(picked, "the day card shows {day}");
    app.press("role:button[Mở nhật ký ngày]").expect("opens its journal");

    app.wait_for("Kế hoạch và tổng kết").expect("the day journal opens");
    app.wait_until("the day's note", WAIT, |screen| {
        screen.input_text("label:Kế hoạch ngày") == Ok(Some("Ghi chú của ngày cũ"))
    })
    .expect("the note of the day asked for is there, not today's");
    app.wait_for(&format!("text:/{}$/", day.format("%d.%m.%Y"))).expect("the header names the day");
}

#[test]
fn the_time_display_setting_changes_the_times_the_pages_show() {
    let fixture = Fixture::new();
    // A server three hours ahead of the machine, so that the two clocks never agree.
    let machine_offset = Local::now().offset().local_minus_utc() / 60;
    let closed_on_server =
        NaiveDate::from_ymd_opt(2026, 11, 20).and_then(|d| d.and_hms_opt(10, 0, 0)).expect("a date and time");
    let closed_ms = closed_on_server.and_utc().timestamp_millis();
    {
        let mut db = fixture.db();
        let batch = DealBatch {
            account: AccountInfo {
                login: "52012345".into(),
                server: "Demo".into(),
                currency: "USD".into(),
                balance: Some(10_000.0),
                server_offset_min: Some(machine_offset + 180),
                ..AccountInfo::default()
            },
            deals: vec![
                deal(10, 1, closed_ms - HOUR_MS, DealKind::Buy, DealEntry::In, 0.0),
                deal(11, 1, closed_ms, DealKind::Sell, DealEntry::Out, 25.0),
            ],
            positions: Vec::new(),
        };
        db.upsert_batch(&batch, "test").expect("the batch is stored");
    }
    let on_server = closed_on_server.format("%d/%m %H:%M").to_string();
    let on_machine = (closed_on_server - chrono::Duration::minutes(180)).format("%d/%m %H:%M").to_string();
    assert_ne!(on_server, on_machine);

    let mut app = fixture.start();
    app.press("role:button[Lệnh]").expect("the trades row is a button");
    app.wait_for(&on_machine).expect("the trade's time is on the trader's clock");

    common::press_until(&mut app, "role:button[Cài đặt]", |screen| screen.shows("Chế độ màu"));
    common::toggle_on(&mut app, "role:button[Giờ hiển thị: Giờ server]");
    app.press("role:button[Lệnh]").expect("back to the trades");
    app.wait_for(&on_server).expect("the same trade now shows the time MT5 reports");
    app.wait_for_gone(&on_machine, WAIT).expect("and no longer the machine's");

    app.press("role:button[Cài đặt]").expect("the settings row is a button");
    // Until the stored choice is read the switch shows the default, the trader's clock, and
    // pressing an option already on changes nothing.
    let server_chosen = |screen: &Screen| {
        screen
            .accessibility_state("role:button[Giờ hiển thị: Giờ server]")
            .is_ok_and(|state| state.pressed == Some(Checked::True))
    };
    app.wait_until("the stored choice being shown", Duration::from_secs(5), server_chosen)
        .expect("the settings show the server's clock as chosen");
    common::toggle_on(&mut app, "role:button[Giờ hiển thị: Giờ của bạn]");
    app.press("role:button[Lệnh]").expect("back to the trades");
    app.wait_for(&on_machine).expect("the trader's clock is back");
}

#[test]
fn the_settings_button_opens_the_form_editor() {
    let fixture = Fixture::new();
    let mut app = fixture.start();
    common::press_until(&mut app, "role:button[Cài đặt]", |screen| screen.shows("Chế độ màu"));
    assert!(app.screen().enabled("role:button[Mở Tuỳ biến form]").expect("the button"), "the button is on");
    app.press("role:button[Mở Tuỳ biến form]").expect("opens the form editor");
    app.wait_for("Tuỳ biến form nhập liệu").expect("the editor opens over the page");
    app.press("Xong").expect("closes the editor");
    app.wait_for("Chế độ màu").expect("back on the settings");
}
