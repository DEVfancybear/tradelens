//! Trợ lý AI, headless on the real engine. A local server plays OpenAI and the setting `ai.url` points
//! the app at it, so nothing reaches the network; the API key is typed in the settings, as a trader does,
//! and stays in memory.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

use chrono::{Duration, Local};
use nsh_core::platform::Os;
use nsh_testing::{DialogAnswer, Headless, LayoutNode};
use serde_json::{Value, json};
use tradelens_core::{Db, ManualTrade, Side, TradeKey, model::AccountInfo, time::to_ms};

mod support;
use support::{Fixture, WAIT, wait_until};

/// The box the message is written in.
const MESSAGE: &str = "label:Tin nhắn cho trợ lý AI";
/// The smallest thing taken for a picture: a PNG's signature.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// OpenAI, answering each question with the next of the answers it was given.
struct OpenAi {
    server: Arc<tiny_http::Server>,
    asked: Arc<Mutex<Vec<Value>>>,
    /// Held by a test, no question is answered: the assistant keeps thinking.
    answers: Arc<Mutex<()>>,
    thread: Option<JoinHandle<()>>,
}

/// An answer: the status and the body.
type Answer = (u16, String);

/// An answer made of `items`, streamed as the service streams it.
fn answer(items: &[Value]) -> Answer {
    let mut events: Vec<Value> = Vec::new();
    for (place, item) in items.iter().enumerate() {
        if let Some(text) = item.pointer("/content/0/text") {
            events.push(json!({ "type": "response.output_text.delta", "delta": text }));
        }
        events.push(json!({ "type": "response.output_item.done", "output_index": place, "item": item }));
    }
    events.push(json!({ "type": "response.completed", "response": { "output": [] } }));
    (200, events.iter().flat_map(|event| ["data: ".to_owned(), event.to_string(), "\n\n".to_owned()]).collect())
}

fn said(text: &str) -> Answer {
    answer(&[json!({
        "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }],
    })])
}

fn uses(tool: &str, arguments: &Value) -> Answer {
    answer(&[json!({
        "type": "function_call", "id": "fc_1", "call_id": "call_1", "name": tool, "arguments": arguments.to_string(),
    })])
}

impl OpenAi {
    fn serve(answers: impl IntoIterator<Item = Answer>) -> Self {
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").expect("a local port"));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let mut left: VecDeque<Answer> = answers.into_iter().collect();
        let answers = Arc::new(Mutex::new(()));
        let thread = {
            let (server, asked, answers) = (Arc::clone(&server), Arc::clone(&asked), Arc::clone(&answers));
            std::thread::spawn(move || {
                while let Ok(mut request) = server.recv() {
                    let (status, body) = if request.url().ends_with("/models") {
                        (200, json!({ "data": [{ "id": "gpt-6.2-sol", "created": 7 }] }).to_string())
                    } else {
                        let mut body = String::new();
                        request.as_reader().read_to_string(&mut body).expect("a body");
                        asked.lock().expect("lock").push(serde_json::from_str(&body).expect("JSON"));
                        drop(answers.lock().expect("lock"));
                        left.pop_front().unwrap_or((500, "no answer left".to_owned()))
                    };
                    drop(request.respond(tiny_http::Response::from_string(body).with_status_code(status)));
                }
            })
        };
        Self { server, asked, answers, thread: Some(thread) }
    }

    /// The question number `at`, as it was sent.
    fn question(&self, at: usize) -> String {
        self.asked.lock().expect("lock").get(at).map_or_default(|question| question["input"].to_string())
    }

    /// Waits until `count` questions have been asked.
    fn wait_asked(&self, count: usize) {
        wait_until("the question being asked", || self.asked.lock().expect("lock").len() >= count);
    }

    /// The app of `fixture` with this service and its key, its settings on screen.
    fn start(&self, fixture: &Fixture) -> Headless {
        let mut db = fixture.db();
        // The keys kept in memory are the whole process's: each test has a drawer of its own.
        db.set_setting("cloud.mode", "memory").expect("in memory");
        db.set_setting("cloud.demo_drive", &fixture.path().to_string_lossy()).expect("a drawer");
        let url = format!("http://{}", self.server.server_addr());
        db.set_setting(nsh_app_tradelens::AI_URL_SETTING, &url).expect("the service");
        db.set_setting("ai.on", "1").expect("on");
        db.set_setting("ai.service", "openai").expect("OpenAI");
        // A desktop: files are dropped on one only.
        let mut app = fixture.start(1400.0, 1000.0, |config| config.environment.os = Os::Linux);
        app.press("role:button[Cài đặt]").expect("the settings");
        app.wait_for_within("label:API key của OpenAI API", WAIT).expect("the field of the key");
        app.type_text("label:API key của OpenAI API", "test-key").expect("typed");
        app.press("role:button[Lưu khoá]").expect("saved");
        app.wait_for_within("Kết nối được, có 1 model để chọn", WAIT).expect("the key works");
        app
    }

    /// [`OpenAi::start`], on the conversation.
    fn start_talking(&self, fixture: &Fixture) -> Headless {
        let mut app = self.start(fixture);
        app.press("role:button[Trợ lý AI]").expect("the assistant's page");
        app.wait_for_within(MESSAGE, WAIT).expect("the box");
        app
    }
}

impl Drop for OpenAi {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Waits until the last question is over. Its answer is on screen a moment before that, and until then
/// Enter asks nothing and the conversation cannot be started over.
fn wait_until_answered(app: &mut Headless) {
    app.wait_for_gone("role:button[Dừng]", WAIT).expect("the last question is over");
}

fn send(app: &mut Headless, message: &str) {
    wait_until_answered(app);
    app.type_text(MESSAGE, message).expect("typed");
    app.submit(MESSAGE).expect("Enter sends");
}

/// A picture on disk, and its URL.
fn chart(folder: &Path) -> (PathBuf, String) {
    let path = folder.join("chart.png");
    std::fs::write(&path, PNG).expect("written");
    let url = url::Url::from_file_path(&path).map(String::from).expect("absolute");
    (path, url)
}

/// A trade closed a moment ago, 2R up.
fn won(db: &mut Db) -> TradeKey {
    let account = db
        .upsert_account(&AccountInfo {
            login: "5012345".into(),
            server: "Demo".into(),
            currency: "USD".into(),
            ..AccountInfo::default()
        })
        .expect("an account");
    let now = Local::now().naive_local();
    let trade = ManualTrade {
        symbol: "EURUSD".into(),
        side: Side::Long,
        volume: Some(0.5),
        open_time: to_ms(now - Duration::minutes(1)),
        open_price: Some(1.0850),
        close_time: Some(to_ms(now)),
        close_price: Some(1.0870),
        date_only: false,
        sl: 1.0840,
        tp: 1.0870,
        profit: Some(100.0),
        commission: 0.0,
        swap: 0.0,
        result_r: None,
    };
    db.add_manual_trade(account, &trade).expect("stored")
}

fn deals(fixture: &Fixture) -> usize {
    fixture.db().deals(None).expect("deals").len()
}

#[test]
fn a_chart_sent_becomes_a_trade_with_its_picture_and_can_be_taken_back() {
    let fixture = Fixture::new();
    let service = OpenAi::serve([
        uses(
            "add_trade",
            &json!({
                "symbol": "USDJPY", "side": "sell", "status": "open", "opened": "2026-12-01 16:20",
                "entry": 151.564, "stop_loss": 151.595, "take_profit": 151.469, "images": [1],
            }),
        ),
        said("Đã ghi lệnh **Sell USDJPY** ở 151.564."),
        said("Được."),
    ]);
    let mut app = service.start_talking(&fixture);
    let (_, picture) = chart(fixture.path());
    app.drop_files(MESSAGE, vec![picture]).expect("dropped on the page");
    app.wait_for_within("role:button[Bỏ ảnh 1]", WAIT).expect("the picture is in the message");
    send(&mut app, "ghi lệnh này");

    app.wait_for_within("Đã thêm lệnh", WAIT).expect("the card of the trade");
    app.wait_for_within("Đã ghi lệnh Sell USDJPY ở 151.564.", WAIT).expect("the answer, without its marks");
    for shown in ["Đang mở", "151.564", "151.595", "151.469"] {
        assert!(app.shows(shown), "the card shows {shown}");
    }
    assert!(service.question(0).contains("data:image/png;base64,"), "the picture was sent");
    let db = fixture.db();
    let stored = db.deals(None).expect("deals");
    let account = stored.first().expect("a deal").0;
    let deals_of: Vec<_> = stored.into_iter().map(|(_, deal)| deal).collect();
    let trades = tradelens_core::trades::build_trades(account, &deals_of);
    let trade = trades.first().expect("the trade");
    assert_eq!((trade.symbol.as_str(), trade.sl, trade.tp), ("USDJPY", 151.595, 151.469));
    let journal = db.journal(&trade.key).expect("reads").expect("a journal");
    assert_eq!(journal.screenshots.len(), 1, "the picture is kept with it");

    app.press("role:button[Hoàn tác]").expect("the way back");
    app.wait_for_within("Đã hoàn tác", WAIT).expect("taken back");
    assert_eq!(deals(&fixture), 0);
    send(&mut app, "cảm ơn");
    app.wait_for_within("Được.", WAIT).expect("the next answer");
    let last = service.question(2);
    assert!(last.contains("took back what you stored"), "the model hears of it: {last}");
}

#[test]
fn a_chart_of_a_missed_trade_goes_to_the_missed_trades() {
    let fixture = Fixture::new();
    let service = OpenAi::serve([
        uses(
            "add_missed_trade",
            &json!({
                "symbol": "USDJPY", "side": "sell", "seen": "2026-12-01 16:20", "entry": 151.564,
                "stop_loss": 151.595, "take_profit": 151.469, "outcome_price": 151.469, "reason": "Không ở máy",
                "images": [1],
            }),
        ),
        said("Đã ghi vào Lệnh bỏ lỡ."),
    ]);
    let mut app = service.start_talking(&fixture);
    let (_, picture) = chart(fixture.path());
    app.drop_files(MESSAGE, vec![picture]).expect("dropped on the page");
    app.wait_for_within("role:button[Bỏ ảnh 1]", WAIT).expect("the picture is in the message");
    send(&mut app, "cho vào mục Lệnh bỏ lỡ");

    app.wait_for_within("Đã ghi lệnh bỏ lỡ", WAIT).expect("the card");
    app.wait_for_within("Đã ghi vào Lệnh bỏ lỡ.", WAIT).expect("the answer");
    for shown in ["Không ở máy", "151.564", "Giá sau đó", "Nếu đã vào", "+3.1R"] {
        assert!(app.shows(shown), "the card shows {shown}");
    }
    assert_eq!(deals(&fixture), 0, "it is no trade");
    let missed = fixture.db().missed_trades(0, i64::MAX).expect("reads");
    assert_eq!((missed.len(), missed[0].screenshots.len()), (1, 1), "kept with its picture");
    wait_until_answered(&mut app);
    app.press("role:button[Mở lệnh bỏ lỡ]").expect("the way to it");
    app.wait_for_within("Sửa lệnh bỏ lỡ", WAIT).expect("its form");
}

#[test]
fn a_deletion_waits_for_the_traders_yes() {
    let fixture = Fixture::new();
    let key = won(&mut fixture.db());
    let ask =
        uses("delete_trades", &json!({ "ids": [format!("{}:{}:{}", key.account_id, key.position_id, key.segment)] }));
    let service = OpenAi::serve([ask.clone(), said("Bạn bấm xác nhận nhé."), ask, said("Xác nhận trên thẻ.")]);
    let mut app = service.start_talking(&fixture);
    let before = deals(&fixture);
    assert!(before > 0);

    send(&mut app, "xoá lệnh EURUSD");
    app.wait_for_within("Xoá 1 lệnh này?", WAIT).expect("the question");
    app.wait_for_within("Bạn bấm xác nhận nhé.", WAIT).expect("the answer");
    assert_eq!(deals(&fixture), before, "asking deletes nothing");
    app.press("role:button[Giữ lại]").expect("no");
    app.wait_for_within("Đã giữ lại, không xoá gì", WAIT).expect("kept");

    send(&mut app, "thôi, xoá đi");
    app.wait_for_within("Xác nhận trên thẻ.", WAIT).expect("the answer");
    app.press("role:button[Xoá]").expect("yes");
    app.wait_for_within("Đã xoá 1 lệnh", WAIT).expect("deleted");
    assert_eq!(deals(&fixture), 0);
}

#[test]
fn a_question_that_failed_is_asked_again_as_it_was() {
    let fixture = Fixture::new();
    let refused = json!({ "error": { "message": "no", "code": "invalid_api_key" } }).to_string();
    let service = OpenAi::serve([(401, refused), said("Bạn chưa có lệnh nào.")]);
    let mut app = service.start_talking(&fixture);
    send(&mut app, "tuần này thế nào?");
    app.wait_for_within("role:button[Thử lại]", WAIT).expect("the failure");
    app.press("role:button[Thử lại]").expect("again");
    app.wait_for_within("Bạn chưa có lệnh nào.", WAIT).expect("the answer");
    assert_eq!(service.question(0), service.question(1));
    assert!(!app.shows("Thử lại"), "the failure is gone");

    wait_until_answered(&mut app);
    app.press("role:button[Cuộc trò chuyện mới]").expect("starts over");
    app.wait_for_within("Bạn muốn ghi hay hỏi gì?", WAIT).expect("an empty conversation");
}

#[test]
fn a_key_is_kept_out_of_the_database_and_can_be_removed() {
    let fixture = Fixture::new();
    let service = OpenAi::serve([]);
    let mut app = service.start(&fixture);
    app.press("label:Cho AI đọc ghi chú").expect("the switch");
    wait_until("the choice being kept", || {
        fixture.db().setting("ai.share_notes").is_ok_and(|on| on.as_deref() == Some("1"))
    });
    let bytes = std::fs::read(fixture.path().join("tradelens.db")).expect("the file");
    assert!(!bytes.windows(8).any(|part| part == b"test-key"), "the key is not in the database");

    app.on_dialog(|_| DialogAnswer::Press("Xoá khoá".to_owned()));
    app.press("role:button[Xoá khoá]").expect("the button");
    app.wait_for_within("role:button[Lưu khoá]", WAIT).expect("the field is back");
    app.press("role:button[Trợ lý AI]").expect("the page");
    app.wait_for_within("Chưa có khoá OpenAI API", WAIT).expect("it is on, with nothing to ask with");
    assert!(!app.shows("Trợ lý AI đang tắt"), "not said to be off");
}

#[test]
fn the_summary_of_a_week_goes_into_its_review_once_the_trader_inserts_it() {
    let fixture = Fixture::new();
    won(&mut fixture.db());
    let service = OpenAi::serve([said("Tuần này lời 2R với một lệnh.")]);
    let mut app = service.start(&fixture);
    app.press("role:button[Tổng kết & xem lại]").expect("the review");
    app.wait_for_within("role:button[Tạo tóm tắt]", WAIT).expect("the card");
    app.press("role:button[Tạo tóm tắt]").expect("asks");
    app.wait_for_within("Tuần này lời 2R với một lệnh.", WAIT).expect("the summary");
    let sent = service.question(0);
    assert!(sent.contains("EURUSD") && !sent.contains("profit"), "figures without money: {sent}");
    app.press("role:button[Chèn vào tổng kết]").expect("inserts");
    app.wait_until("the answer", WAIT, |screen| {
        screen.input_text("label:Tóm tắt bằng AI").is_ok_and(|text| text == Some("Tuần này lời 2R với một lệnh."))
    })
    .expect("a new answer of the review");
}

#[test]
fn a_comment_on_a_trade_goes_into_its_notes_once_the_trader_inserts_it() {
    let fixture = Fixture::new();
    won(&mut fixture.db());
    let service = OpenAi::serve([said("Vào đúng kế hoạch.")]);
    let mut app = service.start(&fixture);
    app.press("role:button[Lệnh]").expect("the trades");
    app.wait_for_within("role:button[Mở nhật ký lệnh EURUSD]", WAIT).expect("the trade");
    app.press("role:button[Mở nhật ký lệnh EURUSD]").expect("opens");
    app.wait_for_within("role:button[Nhận xét lệnh này]", WAIT).expect("the card");
    app.press("role:button[Nhận xét lệnh này]").expect("asks");
    app.wait_for_within("Vào đúng kế hoạch.", WAIT).expect("the comment");
    app.press("role:button[Chèn vào ghi chú]").expect("inserts");
    app.wait_until("the note", WAIT, |screen| {
        screen.input_text("label:Ghi chú").is_ok_and(|text| text == Some("Vào đúng kế hoạch."))
    })
    .expect("in the notes");
}

#[test]
fn the_assistant_is_off_until_the_trader_turns_it_on() {
    let fixture = Fixture::new();
    let mut app = fixture.start(1400.0, 1000.0, |_| {});
    app.press("role:button[Trợ lý AI]").expect("the page");
    app.wait_for_within("Trợ lý AI đang tắt", WAIT).expect("off");
    app.press("role:button[Mở Cài đặt]").expect("the way to turn it on");
    app.wait_for_within("label:Bật trợ lý AI", WAIT).expect("the switch");
    assert!(!app.shows("Dịch vụ trả lời"), "nothing to choose while it is off");
    app.press("label:Bật trợ lý AI").expect("on");
    app.wait_for_within("role:button[Tiếp tục với ChatGPT]", WAIT).expect("the way in");
    wait_until("the choice being kept", || fixture.db().setting("ai.on").is_ok_and(|on| on.as_deref() == Some("1")));
}

/// Goes to the settings and turns the switch `label` over.
fn switch(app: &mut Headless, label: &str) {
    app.press("role:button[Cài đặt]").expect("the settings");
    app.wait_for_within(label, WAIT).expect("the switch");
    app.press(label).expect("turned over");
}

fn talk(app: &mut Headless) {
    app.press("role:button[Trợ lý AI]").expect("the assistant's page");
    app.wait_for_within(MESSAGE, WAIT).expect("the box");
}

#[test]
fn what_is_no_longer_shared_is_not_sent_again_with_the_conversation() {
    let fixture = Fixture::new();
    won(&mut fixture.db());
    fixture.db().set_setting("ai.share_money", "1").expect("shared");
    let service = OpenAi::serve([uses("find_trades", &json!({})), said("Bạn lãi 275 đô."), said("Bạn có 1 lệnh.")]);
    let mut app = service.start_talking(&fixture);
    send(&mut app, "lệnh gần nhất lãi bao nhiêu?");
    app.wait_for_within("Bạn lãi 275 đô.", WAIT).expect("the answer");
    assert!(service.question(1).contains("net"), "the amount was shared: {}", service.question(1));

    switch(&mut app, "label:Cho AI xem số tiền");
    talk(&mut app);
    app.wait_for_within("text:/AI không còn thấy phần trò chuyện phía trên/", WAIT).expect("the trader is told");
    assert!(app.shows("Bạn lãi 275 đô."), "the conversation stays on screen");
    send(&mut app, "tôi có mấy lệnh?");
    app.wait_for_within("Bạn có 1 lệnh.", WAIT).expect("the answer");
    let last = service.question(2);
    assert!(last.contains("tôi có mấy lệnh?"), "{last}");
    assert!(!last.contains("net") && !last.contains("275") && !last.contains("lệnh gần nhất"), "{last}");
}

#[test]
fn a_trade_goes_to_the_account_in_view_when_it_was_asked_for() {
    let fixture = Fixture::new();
    let (first, second) = {
        let mut db = fixture.db();
        let mut account = |login: &str| {
            let info = AccountInfo { login: login.into(), server: "Demo".into(), ..AccountInfo::default() };
            db.upsert_account(&info).expect("an account")
        };
        (account("111111"), account("222222"))
    };
    let trade = json!({
        "symbol": "USDJPY", "side": "sell", "status": "open", "opened": Local::now().format("%Y-%m-%d").to_string(),
        "entry": 151.564, "stop_loss": 151.595, "take_profit": 151.469,
    });
    let service = OpenAi::serve([uses("add_trade", &trade), said("Đã ghi.")]);
    let mut app = service.start(&fixture);
    let look_at = |app: &mut Headless, account: &str| {
        app.press("role:button[Lệnh]").expect("the trades");
        app.wait_for_within("role:combobox[Tài khoản]", WAIT).expect("the account switch");
        app.press("role:combobox[Tài khoản]").expect("opens");
        let row = format!("role:option[{account} · Demo]");
        app.wait_for_within(row.as_str(), WAIT).expect("the account");
        app.press(row.as_str()).expect("chosen");
    };
    look_at(&mut app, "222222");
    talk(&mut app);
    let thinking = service.answers.lock().expect("lock");
    send(&mut app, "ghi lệnh này");
    service.wait_asked(1);
    look_at(&mut app, "111111");
    drop(thinking);
    talk(&mut app);
    app.wait_for_within("Đã ghi.", WAIT).expect("the answer");
    let of = |account: i64| fixture.db().deals(Some(account)).expect("reads").len();
    assert_eq!((of(first), of(second)), (0, 1), "the trade is in the account it was asked in");
    assert!(app.shows("222222 · Demo"), "the card says which account");
}

#[test]
fn turned_off_the_assistant_asks_and_stores_nothing_more() {
    let fixture = Fixture::new();
    let key = won(&mut fixture.db());
    let id = format!("{}:{}:{}", key.account_id, key.position_id, key.segment);
    let service = OpenAi::serve([uses("update_trade", &json!({ "id": id, "rating": 5 })), said("Chào bạn.")]);
    let mut app = service.start_talking(&fixture);
    let thinking = service.answers.lock().expect("lock");
    send(&mut app, "cho lệnh này 5 sao");
    service.wait_asked(1);
    switch(&mut app, "label:Bật trợ lý AI");
    drop(thinking);

    switch(&mut app, "label:Bật trợ lý AI");
    talk(&mut app);
    send(&mut app, "chào");
    app.wait_for_within("Chào bạn.", WAIT).expect("the answer");
    assert!(service.question(1).contains("chào"), "nothing was asked in between: {}", service.question(1));
    let journal = fixture.db().journal(&key).expect("reads").unwrap_or_default();
    assert_eq!(journal.rating, 0, "what it had asked for was not done");
}

#[test]
fn an_answer_that_was_stopped_says_so_and_can_be_asked_for_again() {
    const STOPPED: &str = "Bạn đã dừng câu trả lời này.";
    let fixture = Fixture::new();
    let service = OpenAi::serve([said("Trả lời muộn."), said("Bạn chưa có lệnh nào.")]);
    let mut app = service.start_talking(&fixture);
    let thinking = service.answers.lock().expect("lock");
    send(&mut app, "tuần này thế nào?");
    service.wait_asked(1);
    app.press("role:button[Dừng]").expect("stops");
    app.wait_for_within(STOPPED, WAIT).expect("it says so");
    drop(thinking);

    app.press("role:button[Thử lại]").expect("again");
    app.wait_for_within("Bạn chưa có lệnh nào.", WAIT).expect("the answer");
    assert_eq!(service.question(0), service.question(1), "the same question");
    assert!(!app.shows(STOPPED) && !app.shows("Trả lời muộn."), "nothing of the stopped answer is left");
}

#[test]
fn a_suggestion_leaves_what_is_being_typed() {
    let fixture = Fixture::new();
    let service = OpenAi::serve([said("Tuần này chưa có lệnh.")]);
    let mut app = service.start_talking(&fixture);
    app.type_text(MESSAGE, "đang viết dở").expect("typed");
    app.press("role:button[Tuần này tôi giao dịch thế nào?]").expect("a suggestion");
    app.wait_for_within("Tuần này chưa có lệnh.", WAIT).expect("the answer");
    assert!(!service.question(0).contains("đang viết dở"), "only the suggestion was asked");
    assert_eq!(app.screen().input_text(MESSAGE), Ok(Some("đang viết dở")));
}

#[test]
fn the_level_of_thinking_chosen_is_asked_for_until_the_model_decides_again() {
    let fixture = Fixture::new();
    let openai = OpenAi::serve([said("Một"), said("Hai")]);
    let mut app = openai.start(&fixture);
    let effort = |at: usize| openai.asked.lock().expect("lock")[at]["reasoning"]["effort"].clone();
    let choose = |app: &mut Headless, level: &str| {
        app.press("role:combobox[Mức suy nghĩ]").expect("the levels");
        let row = format!("role:option[{level}]");
        app.wait_for_within(row.as_str(), WAIT).expect("the level is offered");
        app.press(row.as_str()).expect("chosen");
    };

    choose(&mut app, "Cao");
    wait_until("the level is stored", || {
        fixture.db().setting("ai.effort.openai").expect("reads").as_deref() == Some("high")
    });
    app.press("role:button[Trợ lý AI]").expect("the assistant's page");
    app.wait_for_within(MESSAGE, WAIT).expect("the box");
    send(&mut app, "Một?");
    app.wait_for_within("Một", WAIT).expect("answered");
    assert_eq!(effort(0), "high");

    app.press("role:button[Cài đặt]").expect("the settings");
    app.wait_for_within("role:combobox[Mức suy nghĩ]", WAIT).expect("the levels");
    // The list is as wide as its longest title, however short the one chosen is.
    app.press("role:combobox[Mức suy nghĩ]").expect("the levels");
    app.wait_for_within("role:option[Mặc định của model]", WAIT).expect("the level is offered");
    let nodes = app.screen().layout_nodes();
    let title = |n: &&LayoutNode| n.text.as_ref().is_some_and(|t| t.text.text.as_str() == "Mặc định của model");
    let height = nodes.iter().find(title).expect("its title").bounds.size.height.0;
    assert!(height < 24.0, "the title is on one line: {height}");
    app.press_key("escape").expect("closes");
    app.wait_for_within("role:combobox[Mức suy nghĩ]", WAIT).expect("the levels");
    choose(&mut app, "Mặc định của model");
    app.press("role:button[Trợ lý AI]").expect("the assistant's page");
    app.wait_for_within(MESSAGE, WAIT).expect("the box");
    send(&mut app, "Hai?");
    app.wait_for_within("Hai", WAIT).expect("answered");
    assert_eq!(effort(1), Value::Null, "left to the model");
}

#[test]
fn a_long_conversation_shows_its_last_answer_until_the_trader_scrolls_up() {
    let fixture = Fixture::new();
    let long = |end: &str| said(&format!("{}{end}", "Một dòng của câu trả lời dài.\n\n".repeat(30)));
    let openai = OpenAi::serve([long("Hết câu một"), long("Hết câu hai")]);
    let mut app = openai.start_talking(&fixture);
    let in_sight = |line: &'static str| {
        move |screen: &nsh_testing::Screen| {
            screen.layout(line).ok().flatten().is_some_and(|placed| !placed.clipped && !placed.hidden)
        }
    };
    send(&mut app, "Một?");
    app.wait_until("the end of the first answer in sight", WAIT, in_sight("Hết câu một")).expect("followed");
    // What was read above stays in sight until something new is said.
    app.scroll("Hết câu một", nsh_core::Points(-400.0)).expect("scrolls up");
    assert!(!in_sight("Hết câu một")(app.screen()), "the trader is reading further up");
    send(&mut app, "Hai?");
    app.wait_until("the end of the second answer in sight", WAIT, in_sight("Hết câu hai")).expect("followed");
}
