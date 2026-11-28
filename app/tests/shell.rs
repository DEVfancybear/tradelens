//! The shell's flows, headless on the real engine (the main window's content).

use std::time::Duration;

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

/// The longest a wait lasts, as `support::WAIT` in the screen tests: a loaded machine draws the
/// first page well after `wait_for`'s fixed 5 s.
const WAIT: Duration = Duration::from_secs(30);

fn start() -> Headless {
    let mut app =
        Headless::start(EngineConfig::new(Root::of::<nsh_app_tradelens::Workspace>())).expect("the app starts");
    app.wait_for_within("Tổng quan", WAIT).expect("the dashboard opens first");
    app
}

#[test]
fn opens_on_the_dashboard() {
    let mut app = start();
    assert!(app.screen().shows("Net P/L"));
    app.wait_for_within("Cloud: chưa đăng nhập", WAIT).expect("the sidebar says how the data sources stand");
}

#[test]
fn the_sidebar_switches_pages() {
    let mut app = start();
    app.press("role:button[Lệnh]").expect("the trades row is a button");
    app.wait_for_within("Gom từ các deal theo position; bấm một lệnh để mở nhật ký", WAIT)
        .expect("the trades page opens");
    app.press("role:button[Đăng nhập & sync]").expect("the cloud row is a button");
    app.wait_for_within("Dùng TradeLens trên nhiều máy và không lo mất nhật ký", WAIT).expect("the cloud page opens");
}

#[test]
fn the_journal_extras_have_pages() {
    let mut app = start();
    app.press("role:button[Tổng kết & xem lại]").expect("the review row is a button");
    app.wait_for_within("Nhìn lại tuần/tháng, trả lời câu hỏi tổng kết và dọn hàng chờ xem lại.", WAIT)
        .expect("the review page opens");
    app.press("role:button[Lệnh bỏ lỡ]").expect("the missed row is a button");
    app.wait_for_within("Setup đúng nhưng không vào — ghi lại để biết do dự tốn bao nhiêu.", WAIT)
        .expect("the missed page opens");
    app.press("role:button[Playbook]").expect("the playbook row is a button");
    app.wait_for_within("Mỗi setup một bộ quy tắc, checklist và ảnh mẫu, kèm số liệu thật.", WAIT)
        .expect("the playbook page opens");
}
