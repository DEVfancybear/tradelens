//! Kết nối MT5, headless on the real engine, over the broker in memory (`mt5.mode = memory`): signing
//! in brings the account's deals into the journal, a position that opens puts the plan prompt on
//! screen, a position is closed from the app, a wrong password keeps nothing, and a saved account
//! connects by itself at the next start.

use nsh_core::platform::Os;
use nsh_testing::{DialogAnswer, Headless};
use tradelens_core::{AccountInfo, Db};
use tradelens_mt5::{Direction, Position, memory::Broker};

mod support;
use support::{Fixture, WAIT, wait_until};

const LOGIN: &str = "52012345";
const PASSWORD: &str = "mật-khẩu-thử";

/// A broker named `server` with the test's account on it, and a fixture set to the demo.
fn demo(server: &str) -> (Fixture, std::sync::Arc<Broker>) {
    let broker = Broker::named(server);
    broker.add_account(
        LOGIN,
        PASSWORD,
        AccountInfo {
            server: server.to_owned(),
            name: "Demo Thử".to_owned(),
            currency: "USD".to_owned(),
            balance: Some(10_000.0),
            equity: Some(10_050.0),
            ..AccountInfo::default()
        },
    );
    let fixture = Fixture::new();
    fixture.db().set_setting("mt5.mode", "memory").expect("the demo is chosen");
    (fixture, broker)
}

fn position(ticket: i64, symbol: &str) -> Position {
    Position {
        ticket,
        time_msc: chrono::Utc::now().timestamp_millis(),
        symbol: symbol.to_owned(),
        side: Direction::Buy,
        volume: 0.2,
        open_price: 2650.0,
        current_price: 2655.0,
        sl: 2640.0,
        tp: 2680.0,
        profit: 100.0,
        swap: 0.0,
        magic: 0,
        comment: String::new(),
    }
}

fn start(fixture: &Fixture) -> Headless {
    fixture.start(1400.0, 1300.0, |config| config.environment.os = Os::Linux)
}

fn open_data_sources(app: &mut Headless) {
    app.press("role:button[Nguồn dữ liệu]").expect("the data sources row is a button");
    app.wait_for_within("Kết nối MT5", WAIT).expect("the page opens");
    app.wait_for_within("text:/^Chế độ thử/", WAIT).expect("the demo says so");
}

fn sign_in(app: &mut Headless, server: &str, password: &str) {
    sign_in_as(app, LOGIN, server, password);
}

fn sign_in_as(app: &mut Headless, login: &str, server: &str, password: &str) {
    app.type_text("label:Số tài khoản", login).expect("types the login");
    app.type_text("label:Mật khẩu", password).expect("types the password");
    app.type_text("label:Server", server).expect("types the server");
    app.press("role:button[Đăng nhập]").expect("the sign-in button");
}

fn deals_of(db: &Db) -> usize {
    db.deals(None).map_or(0, |deals| deals.len())
}

#[test]
fn signing_in_brings_the_deals_prompts_a_plan_for_a_new_position_and_closes_one_from_the_app() {
    let server = "Thử-Đăng-Nhập";
    let (fixture, broker) = demo(server);
    broker.open(LOGIN, position(77, "XAUUSD"));
    let mut app = start(&fixture);
    open_data_sources(&mut app);
    sign_in(&mut app, server, PASSWORD);
    app.wait_for_within("Đã kết nối", WAIT).expect("the account connects");
    app.wait_for_within("Demo Thử (52012345)", WAIT).expect("the account is named as the broker names it");
    app.wait_for_within("MT5 · đã kết nối", WAIT).expect("the sidebar follows");
    app.wait_for_within("Lệnh đang mở (1)", WAIT).expect("the open position is listed");
    let db = fixture.db();
    wait_until("the entry deal being stored", || deals_of(&db) == 1);
    // The account is kept by a write that follows the login, on a thread of its own.
    let saved = || db.setting("mt5.accounts").ok().flatten().unwrap_or_default();
    wait_until("the account being kept once it logged in", || saved().contains(LOGIN));
    assert!(!saved().contains(PASSWORD), "the password is never in the settings");

    // A position that opens while connected puts the plan prompt on screen, seeded from its levels.
    broker.open(LOGIN, position(78, "EURUSD"));
    app.wait_for_within("Kế hoạch vào lệnh", WAIT).expect("the prompt opens");
    app.wait_for_within("text:/lệnh 78 vừa mở/", WAIT).expect("the prompt names the new position");
    wait_until("the new entry deal being stored", || deals_of(&db) == 2);
    app.press_key("Escape").expect("Escape closes the prompt");
    app.wait_until("the prompt closing", WAIT, |s| !s.shows("Kế hoạch vào lệnh")).expect("the prompt closes");

    // Close the first position from the card, after saying yes.
    app.wait_for_within("Lệnh đang mở (2)", WAIT).expect("both positions are listed");
    app.press("role:button[Quản lý] >> nth=0").expect("the first position's button");
    app.wait_for_within("Quản lý lệnh 77", WAIT).expect("the dialog opens");
    app.on_dialog(|dialog| {
        let title = dialog.title.clone().unwrap_or_default();
        assert!(title.contains("Đóng lệnh"), "{title}");
        DialogAnswer::Press("Đóng lệnh".to_owned())
    });
    app.press("role:button[Đóng lệnh]").expect("the close button");
    app.wait_for_within("Đã đóng lệnh.", WAIT).expect("the dialog says it closed");
    assert!(broker.positions(LOGIN).iter().all(|p| p.ticket != 77), "the broker closed the position");
    wait_until("the exit deal being stored", || deals_of(&db) == 3);
    app.wait_for_within("text:/không còn mở/", WAIT).expect("the dialog follows the closed position");
}

#[test]
fn a_wrong_password_is_said_and_nothing_is_kept() {
    let server = "Thử-Sai-Mật-Khẩu";
    let (fixture, _broker) = demo(server);
    let mut app = start(&fixture);
    open_data_sources(&mut app);
    sign_in(&mut app, server, "sai");
    app.wait_for_within("text:/^MT5 từ chối đăng nhập/", WAIT).expect("the form says why");
    app.wait_for_within("Chưa có tài khoản MT5 nào kết nối.", WAIT).expect("nothing is listed");
    let saved = fixture.db().setting("mt5.accounts").expect("the setting reads");
    assert!(saved.is_none_or(|json| !json.contains(LOGIN)), "a refused account is not kept");
}

/// The Terminal MT5 select, and the choice of the account kept on `server`.
const SELECT: &str = "role:combobox[Terminal MT5]";

fn kept_choice(server: &str) -> String {
    format!("{LOGIN}@{server}")
}

/// The row `choice` of the open select: the trigger shows the same title as the first row.
fn row(choice: &str) -> String {
    format!("text:{choice} >> nth=1")
}

/// Opens the Terminal MT5 select until its row `choice` is on screen (a press may be lost while
/// the page draws).
fn open_select(app: &mut Headless, choice: &str) {
    app.wait_for_within(SELECT, WAIT).expect("the select offers the accounts kept");
    let text = format!("text:{choice}");
    for _ in 0..20 {
        if app.screen().count(&text).unwrap_or_default() > 1 {
            return;
        }
        app.press(SELECT).expect("the select's trigger");
        let opened = app.wait_until("the list opening", std::time::Duration::from_secs(5), |s| {
            s.count(&text).unwrap_or_default() > 1
        });
        if opened.is_ok() {
            return;
        }
    }
    panic!("the Terminal MT5 select never listed {choice}");
}

/// What the password field holds.
fn password_held(app: &Headless) -> String {
    app.screen().input_text("label:Mật khẩu").ok().flatten().unwrap_or_default().to_owned()
}

/// Signs out of the account the card shows, saying yes to the question.
fn sign_out(app: &mut Headless) {
    app.on_dialog(|dialog| {
        let title = dialog.title.clone().unwrap_or_default();
        assert!(title.contains("Đăng xuất"), "{title}");
        DialogAnswer::Press("Đăng xuất".to_owned())
    });
    app.press("role:button[Đăng xuất]").expect("the sign-out button");
    app.wait_for_within("Chưa có tài khoản MT5 nào kết nối.", WAIT).expect("the card is gone");
    app.wait_for_within("MT5: chưa kết nối", WAIT).expect("the sidebar follows");
}

#[test]
fn a_saved_account_connects_by_itself_at_the_next_start_stays_kept_when_signed_out_and_goes_with_its_cross() {
    let server = "Thử-Tự-Kết-Nối";
    let (fixture, broker) = demo(server);
    // A second account, still signed in to, that connects at each start: once it has, the start's
    // connections are made, and the one signed out of would have been among them.
    let other = "52012346";
    let info = AccountInfo { server: server.to_owned(), name: "Demo Hai".to_owned(), ..AccountInfo::default() };
    broker.add_account(other, PASSWORD, info);
    let db = fixture.db();
    let saved = || db.setting("mt5.accounts").ok().flatten().unwrap_or_default();
    {
        let mut app = start(&fixture);
        open_data_sources(&mut app);
        sign_in(&mut app, server, PASSWORD);
        app.wait_for_within("Đã kết nối", WAIT).expect("the account connects");
        wait_until("the account being kept", || saved().contains(LOGIN));
    }
    {
        let mut app = start(&fixture);
        app.wait_for_within("MT5 · đã kết nối", WAIT).expect("the saved account connects at the start");
        open_data_sources(&mut app);
        app.wait_for_within("Demo Thử (52012345)", WAIT).expect("the account is listed");
        app.wait_for_within("Đã kết nối", WAIT).expect("the account card says it is connected");
        assert!(!app.screen().shows("Kết nối lại"), "a connected account offers no reconnect");
        sign_out(&mut app);
        // Signing out only disconnects: the account stays kept and offered.
        wait_until("the account being kept as signed out of", || saved().contains("\"signed_out\":true"));
        assert!(saved().contains(LOGIN), "the account is still kept: {}", saved());
        sign_in_as(&mut app, other, server, PASSWORD);
        app.wait_for_within("Demo Hai (52012346)", WAIT).expect("the second account connects");
        wait_until("the second account being kept", || saved().contains(other));
        open_select(&mut app, &kept_choice(server));
    }
    let mut app = start(&fixture);
    open_data_sources(&mut app);
    app.wait_for_within(SELECT, WAIT).expect("the account signed out of is still offered");
    app.wait_for_within("Demo Hai (52012346)", WAIT).expect("the account still signed in to has its card");
    app.wait_for_within("Đã kết nối", WAIT).expect("and connects by itself at the start");
    // The start connected the accounts kept in one go: one signed out of would have its card by now.
    let screen = app.screen();
    assert!(
        !screen.shows("Demo Thử (52012345)") && !screen.shows(&format!("{LOGIN} · {server}")),
        "an account signed out of neither connects at the next start nor gets a card"
    );

    // Only the ✕ of its row forgets it.
    app.on_dialog(|dialog| {
        let title = dialog.title.clone().unwrap_or_default();
        assert!(title.contains("Xoá tài khoản đã lưu"), "{title}");
        DialogAnswer::Press("Xoá".to_owned())
    });
    open_select(&mut app, &kept_choice(server));
    app.press(&format!("label:Xoá tài khoản đã lưu {}", kept_choice(server))).expect("the ✕ of the account");
    wait_until("the account being forgotten", || !saved().contains(LOGIN));
    let gone = format!("text:{}", kept_choice(server));
    app.wait_until("its choice going", WAIT, |s| !s.shows(&gone)).expect("the account is not offered any more");
    assert!(saved().contains(other), "the other account stays kept: {}", saved());
}

#[test]
fn choosing_an_account_kept_fills_its_saved_password_and_signs_in_without_retyping() {
    let server = "Thử-Điền-Mật-Khẩu";
    let (fixture, _broker) = demo(server);
    let db = fixture.db();
    let saved = || db.setting("mt5.accounts").ok().flatten().unwrap_or_default();
    {
        let mut app = start(&fixture);
        open_data_sources(&mut app);
        sign_in(&mut app, server, PASSWORD);
        app.wait_for_within("Đã kết nối", WAIT).expect("the account connects");
        wait_until("the account being kept", || saved().contains(LOGIN));
    }
    // At the next start the password comes from the credential store (in memory for the test).
    let mut app = start(&fixture);
    open_data_sources(&mut app);
    app.wait_for_within("Đã kết nối", WAIT).expect("the saved account connects at the start");
    sign_out(&mut app);
    assert!(password_held(&app).is_empty(), "the form starts empty");
    open_select(&mut app, &kept_choice(server));
    app.press(&row(&kept_choice(server))).expect("chooses the account kept");
    app.wait_until("the saved password being filled in", WAIT, |s| {
        s.input_text("label:Mật khẩu").ok().flatten() == Some(PASSWORD)
    })
    .expect("choosing the account fills its saved password");
    assert_eq!(app.screen().input_text("label:Số tài khoản").ok().flatten(), Some(LOGIN), "and its login");
    assert_eq!(app.screen().input_text("label:Server").ok().flatten(), Some(server), "and its server");
    app.press("role:button[Đăng nhập]").expect("signs in without typing the password");
    app.wait_for_within("Đã kết nối", WAIT).expect("the account connects with the saved password");
    wait_until("the account being signed in to again", || !saved().contains("\"signed_out\":true"));
}

#[test]
fn an_account_signed_in_without_remembering_its_password_asks_for_it_at_the_next_start() {
    let server = "Thử-Không-Lưu-Mật-Khẩu";
    let (fixture, broker) = demo(server);
    {
        let mut app = start(&fixture);
        open_data_sources(&mut app);
        app.wait_for_within("role:checkbox[Lưu mật khẩu]", WAIT).expect("the box is there, ticked");
        app.press("role:checkbox[Lưu mật khẩu]").expect("the trader unticks it");
        sign_in(&mut app, server, PASSWORD);
        app.wait_for_within("Đã kết nối", WAIT).expect("the account connects with the password typed");
        let db = fixture.db();
        wait_until("the account being kept", || {
            db.setting("mt5.accounts").ok().flatten().is_some_and(|json| json.contains(LOGIN))
        });
        // Until the app closes the password stays in memory: "Kết nối lại" logs in with it.
        broker.set_unreachable(Some("mất mạng"));
        app.wait_for_within("role:button[Kết nối lại]", WAIT).expect("the link retries and offers to reconnect");
        broker.set_unreachable(None);
        app.press("role:button[Kết nối lại]").expect("the reconnect button");
        let asked = app.wait_until("the card asking for the password", std::time::Duration::from_secs(3), |s| {
            s.shows("Mật khẩu của tài khoản này không được lưu: hãy đăng nhập lại.")
        });
        assert!(asked.is_err(), "a reconnect in the same run does not ask for the password");
        app.wait_for_within("Đã kết nối", WAIT).expect("connected again");
    }
    let mut app = start(&fixture);
    open_data_sources(&mut app);
    app.wait_for_within(&format!("{LOGIN} · {server}"), WAIT).expect("the account is still listed");
    app.wait_for_within("Mật khẩu của tài khoản này không được lưu: hãy đăng nhập lại.", WAIT)
        .expect("its password was not kept, so the card asks for it");
    assert!(!app.screen().shows("MT5 · đã kết nối"), "it does not connect on its own");
}
