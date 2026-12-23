//! The assistant's tools over a database on disk: what a model can add, change and read, what it is
//! refused, and taking its changes back.

use std::path::PathBuf;

use serde_json::{Value, json};
use tempfile::TempDir;
use tradelens_core::{
    Db, Deal, DealBatch, DealEntry, DealKind, Gaps, TradeKey,
    assistant::{
        Change, Context, Deletion, Effect, Field, Picture, Reply, Share, Subject, chat_instructions, delete,
        period_facts, run, tools, trade_facts, undo,
    },
    i18n::Lang,
    model::AccountInfo,
    review::Period,
    time::{TimeDisplay, parse_mt5_time, to_ms},
};

/// 2026-12-22 10:00 at UTC+7.
fn now_utc_ms() -> i64 {
    parse_mt5_time("2026.12.22 03:00:00").expect("fixture")
}

struct Journal {
    dir: TempDir,
    db: Db,
    ctx: Context,
}

impl Journal {
    fn new() -> Self {
        let dir = TempDir::new().expect("a scratch folder");
        let db = Db::open(dir.path().join("tradelens.db")).expect("opens");
        let ctx = Context {
            now_utc_ms: now_utc_ms(),
            local_offset_min: 420,
            display: TimeDisplay::Local,
            account: None,
            pictures: vec![picture("first.png", 1), picture("second.webp", 2)],
            share: Share::default(),
            lang: Lang::Vi,
        };
        Self { dir, db, ctx }
    }

    fn run(&mut self, name: &str, args: &Value) -> Reply {
        run(&mut self.db, &self.ctx, name, args)
    }

    /// Runs a call that must go through.
    fn done(&mut self, name: &str, args: &Value) -> Reply {
        let reply = self.run(name, args);
        assert!(!reply.is_error(), "{name} {args}: {}", reply.content);
        reply
    }

    /// Runs a call that must be refused, and returns what is said of it.
    fn refused(&mut self, name: &str, args: &Value) -> String {
        let reply = self.run(name, args);
        assert_eq!(reply.effect, Effect::None, "a refused call changes nothing");
        reply.content["error"]
            .as_str()
            .unwrap_or_else(|| panic!("{name} {args} went through: {}", reply.content))
            .into()
    }

    /// The image files kept.
    fn files(&self) -> Vec<PathBuf> {
        let folder = self.dir.path().join("attachments").join("images");
        std::fs::read_dir(folder).map_or_default(|files| files.map(|f| f.expect("a file").path()).collect())
    }
}

fn picture(name: &str, byte: u8) -> Picture {
    Picture { name: name.into(), bytes: vec![byte; 16] }
}

fn change(reply: &Reply) -> &Change {
    match &reply.effect {
        Effect::Changed(change) => change,
        other => panic!("nothing was changed: {other:?}"),
    }
}

fn id(reply: &Reply) -> String {
    reply.content["stored"]["id"].as_str().expect("the trade's id").to_owned()
}

/// A sell still running, as read from a chart.
fn open_sell() -> Value {
    json!({
        "symbol": "usdjpy", "side": "sell", "status": "open", "opened": "2026-12-21 16:20",
        "entry": 151.564, "stop_loss": 151.595, "take_profit": 151.469, "images": [1],
        // A strict service sends every argument, null when there is none.
        "closed": null, "exit": null, "tags": null, "allow_duplicate": null,
    })
}

/// A sell that reached its target.
fn won_sell() -> Value {
    json!({
        "symbol": "XAUUSD", "side": "sell", "status": "closed", "opened": "2026-12-21 12:23",
        "closed": "2026-12-21 12:40", "entry": 2662.517, "stop_loss": 2665.648, "take_profit": 2654.558,
        "exit_reason": "Chạm TP", "images": [1, 2],
    })
}

#[test]
fn a_trade_read_from_an_image_is_kept_with_it_and_can_be_taken_back() {
    let mut journal = Journal::new();
    let reply = journal.done("add_trade", &open_sell());
    let stored = &reply.content["stored"];
    assert_eq!(
        (&stored["symbol"], &stored["side"], &stored["status"], &stored["opened"]),
        (&json!("USDJPY"), &json!("sell"), &json!("open"), &json!("2026-12-21 16:20"))
    );
    assert_eq!(
        (&stored["entry"], &stored["stop_loss"], &stored["take_profit"], &stored["images"]),
        (&json!(151.564), &json!(151.595), &json!(151.469), &json!(1))
    );
    assert!(stored.get("lot").is_none() && stored.get("exit").is_none(), "what is not known is left out: {stored}");

    let accounts = journal.db.accounts().expect("reads");
    assert_eq!(accounts.len(), 1, "an empty journal gets the account of typed trades");
    assert_eq!(accounts[0].login, tradelens_core::MANUAL_LOGIN);
    assert_eq!(journal.files().len(), 1);

    undo(&mut journal.db, change(&reply)).expect("taken back");
    assert_eq!(journal.db.deals(None).expect("reads").len(), 0);
    assert_eq!(journal.files().len(), 0, "the image goes with the trade");
    assert!(undo(&mut journal.db, change(&reply)).is_err(), "it is taken back once");
}

#[test]
fn a_trade_closed_at_its_target_gets_its_exit_and_its_r() {
    let mut journal = Journal::new();
    let reply = journal.done("add_trade", &won_sell());
    let stored = &reply.content["stored"];
    assert_eq!((&stored["exit"], &stored["exit_reason"]), (&json!(2654.558), &json!("Chạm TP")));
    assert_eq!((&stored["result_r"], &stored["images"]), (&json!(2.54), &json!(2)));
    let Subject::Added(line) = &change(&reply).subject else { panic!("added") };
    assert!((line.result_r.expect("measured") - 2.54).abs() < 0.01 && !line.open);

    // The exit price alone says as much.
    let mut stopped = won_sell();
    stopped["entry"] = json!(2670.0);
    stopped["stop_loss"] = json!(2673.0);
    stopped["exit"] = json!(2673.0);
    stopped["exit_reason"] = Value::Null;
    let reply = journal.done("add_trade", &stopped);
    assert_eq!(
        (&reply.content["stored"]["exit_reason"], &reply.content["stored"]["result_r"]),
        (&json!("Chạm SL"), &json!(-1.0))
    );
}

#[test]
fn the_same_trade_is_not_added_twice() {
    let mut journal = Journal::new();
    let first = id(&journal.done("add_trade", &won_sell()));
    // Read again from another timeframe: a little later, a point off.
    let mut again = won_sell();
    again["opened"] = json!("2026-12-21 12:20");
    again["entry"] = json!(2662.52);
    let reply = journal.run("add_trade", &again);
    assert!(reply.is_error());
    assert_eq!(reply.content["existing"]["id"], json!(first));

    again["allow_duplicate"] = json!(true);
    journal.done("add_trade", &again);
    // Another entry is another trade.
    let mut other = won_sell();
    other["entry"] = json!(2663.4);
    journal.done("add_trade", &other);
}

#[test]
fn prices_and_times_that_cannot_be_are_refused() {
    let mut journal = Journal::new();
    let with = |changes: &[(&str, Value)]| {
        let mut args = open_sell();
        for (name, value) in changes {
            args[*name] = value.clone();
        }
        args
    };
    let wrong_side = journal.refused("add_trade", &with(&[("side", json!("buy"))]));
    assert!(wrong_side.contains("the other side"), "{wrong_side}");
    let target = journal.refused("add_trade", &with(&[("take_profit", json!(151.7))]));
    assert!(target.contains("take profit"), "{target}");
    let future = journal.refused("add_trade", &with(&[("opened", json!("2026-12-22 10:01"))]));
    assert!(future.contains("later than now (2026-12-22 10:00)"), "{future}");
    assert!(journal.refused("add_trade", &with(&[("images", json!([3]))])).contains("sent 2"));
    journal.done("add_trade", &with(&[("opened", json!("2026-12-22 10:00"))]));

    let mut backwards = won_sell();
    backwards["closed"] = json!("2026-12-21 12:00");
    assert!(journal.refused("add_trade", &backwards).contains("before `opened`"));
    let mut unended = won_sell();
    unended["closed"] = Value::Null;
    let why = journal.refused("add_trade", &unended);
    assert!(why.contains("`closed` is missing") && why.contains("do not ask"), "{why}");
    unended["opened"] = json!("2026-12-21");
    let by_its_day = &journal.done("add_trade", &unended).content["stored"];
    assert_eq!((&by_its_day["opened"], &by_its_day["closed"]), (&json!("2026-12-21"), &json!("2026-12-21")));
    assert!(journal.refused("add_trade", &with(&[("exit", json!(151.5))])).contains("is it closed?"));
    assert!(journal.refused("add_trade", &with(&[("price", json!(1))])).contains("unknown field `price`"));

    // Odd, but it happens: said, and stored.
    let digit = with(&[("entry", json!(1615.64)), ("stop_loss", json!(1615.95))]);
    let reply = journal.done("add_trade", &digit);
    assert!(reply.content["check"][0].as_str().expect("a remark").contains("20%"), "{}", reply.content);
}

#[test]
fn a_trade_told_in_words_is_kept_by_its_day_and_its_r() {
    let mut journal = Journal::new();
    let told = json!({ "symbol": "EURUSD", "side": "buy", "status": "closed", "opened": "2026-12-21", "result_r": -1 });
    let reply = journal.done("add_trade", &told);
    let stored = &reply.content["stored"];
    assert_eq!(
        (&stored["opened"], &stored["closed"], &stored["result_r"]),
        (&json!("2026-12-21"), &json!("2026-12-21"), &json!(-1.0))
    );
    // Without any result the model is told to ask.
    let nothing = json!({ "symbol": "GBPUSD", "side": "buy", "status": "closed", "opened": "2026-12-21" });
    let reply = journal.done("add_trade", &nothing);
    assert!(reply.content["check"][0].as_str().expect("a remark").contains("ask the trader"));
}

#[test]
fn a_trade_closed_at_a_price_nobody_remembers_has_no_r() {
    let mut journal = Journal::new();
    let id = id(&journal.done("add_trade", &open_sell()));
    let reply = journal.done("update_trade", &json!({ "id": id, "status": "closed", "closed": "2026-12-21 17:05" }));
    let stored = &reply.content["stored"];
    assert_eq!((&stored["status"], &stored["entry"]), (&json!("closed"), &json!(151.564)));
    assert!(stored.get("exit").is_none() && stored.get("result_r").is_none(), "nothing is made up: {stored}");
    assert_eq!(change(&reply).fields, [Field::Status], "no money was given");
}

#[test]
fn times_are_the_traders_and_stored_on_the_accounts_server() {
    let mut journal = Journal::new();
    let info =
        AccountInfo { login: "7".into(), server: "S".into(), server_offset_min: Some(120), ..AccountInfo::default() };
    journal.db.upsert_account(&info).expect("account");
    let reply = journal.done("add_trade", &open_sell());
    assert_eq!(reply.content["stored"]["opened"], json!("2026-12-21 16:20"), "read back as it was given");
    let deals = journal.db.deals(None).expect("reads");
    // 16:20 at UTC+7 is 11:20 on a server at UTC+2.
    assert_eq!(deals[0].1.time_msc, parse_mt5_time("2026.12.21 11:20:00").expect("fixture"));
}

#[test]
fn an_edit_changes_what_is_given_and_is_taken_back_whole() {
    let mut journal = Journal::new();
    let id = id(&journal.done("add_trade", &open_sell()));
    let close = json!({
        "id": id, "status": "closed", "closed": "2026-12-21 17:05", "exit_reason": "Chạm TP",
        "tags": ["Tin tức"], "append_notes": "Vào theo M1",
    });
    let reply = journal.done("update_trade", &close);
    let stored = &reply.content["stored"];
    assert_eq!((&stored["status"], &stored["exit"]), (&json!("closed"), &json!(151.469)));
    assert_eq!((&stored["result_r"], &stored["tags"]), (&json!(3.06), &json!(["Tin tức"])));
    assert_eq!(
        change(&reply).fields,
        [Field::Status, Field::Exit, Field::ResultR, Field::Tags, Field::ExitReason, Field::Notes]
    );

    // The R follows the prices while it is measured from them.
    let moved = journal.done("update_trade", &json!({ "id": id, "exit": 151.533 }));
    assert_eq!(moved.content["stored"]["result_r"], json!(1.0));
    undo(&mut journal.db, change(&moved)).expect("the last change");

    let same = journal.done("update_trade", &json!({ "id": id, "exit": 151.469 }));
    assert_eq!(same.effect, Effect::None, "nothing to take back: {}", same.content);

    let cleared = journal.done("update_trade", &json!({ "id": id, "clear": ["take_profit", "tags", "notes"] }));
    assert!(cleared.content["stored"].get("take_profit").is_none());
    assert!(undo(&mut journal.db, change(&reply)).is_err(), "the trade has changed since that one");
    undo(&mut journal.db, change(&cleared)).expect("the last change");
    undo(&mut journal.db, change(&reply)).expect("then the one before");
    let key = TradeKey::parse(&id).expect("an id");
    let facts = journal.db.manual_trade(&key).expect("reads").expect("still there");
    assert_eq!((facts.close_time, facts.close_price, facts.tp), (None, None, 151.469));
    assert_eq!(journal.db.journal(&key).expect("reads").expect("kept").notes, "");
}

/// An account of the terminal with one closed trade that made 40.
fn synced(journal: &mut Journal) -> String {
    let deal = |ticket: i64, entry: DealEntry, at: &str, profit: f64| Deal {
        ticket,
        order: ticket,
        position_id: 10,
        time_msc: parse_mt5_time(at).expect("fixture"),
        symbol: "XAUUSD".into(),
        kind: if entry == DealEntry::In { DealKind::Buy } else { DealKind::Sell },
        entry,
        volume: 0.1,
        price: if entry == DealEntry::In { 2650.0 } else { 2654.0 },
        commission: 0.0,
        swap: 0.0,
        fee: 0.0,
        profit,
        magic: 0,
        comment: String::new(),
        sl: 2648.0,
        tp: 0.0,
        risk: Some(20.0),
        result_r: None,
        gaps: Gaps::NONE,
        reason: None,
    };
    let batch = DealBatch {
        account: AccountInfo {
            login: "52012345".into(),
            server: "S".into(),
            name: "Nguyễn Văn A".into(),
            currency: "USD".into(),
            ..AccountInfo::default()
        },
        deals: vec![
            deal(1, DealEntry::In, "2026.12.17 09:00:00", 0.0),
            deal(2, DealEntry::Out, "2026.12.17 10:00:00", 40.0),
        ],
        positions: Vec::new(),
    };
    let account = journal.db.upsert_batch(&batch, "ea").expect("stored").account_id;
    TradeKey { account_id: account, position_id: 10, segment: 0 }.id()
}

#[test]
fn the_terminals_facts_stay_and_what_is_written_about_them_changes() {
    let mut journal = Journal::new();
    let id = synced(&mut journal);
    let refusal = journal.refused("update_trade", &json!({ "id": id, "stop_loss": 2645.0 }));
    assert!(refusal.contains("MT5 terminal"), "{refusal}");
    let reply = journal.done("update_trade", &json!({ "id": id, "mistakes": ["dời sl"], "rating": 2, "images": [2] }));
    assert_eq!(change(&reply).fields, [Field::Mistakes, Field::Grades, Field::Images]);
    assert_eq!(reply.content["stored"]["mistakes"], json!(["Dời SL"]));
    assert_eq!(reply.content["stored"]["from_mt5"], json!(true));
    undo(&mut journal.db, change(&reply)).expect("taken back");
    let key = TradeKey::parse(&id).expect("an id");
    assert!(journal.db.journal(&key).expect("reads").expect("kept").is_empty());
}

#[test]
fn a_name_the_trader_does_not_have_is_refused_with_the_ones_there_are() {
    let mut journal = Journal::new();
    let id = synced(&mut journal);
    let reply = journal.run("update_trade", &json!({ "id": id, "tags": ["Phiên Á"] }));
    assert!(reply.content["options"].as_array().expect("the tags").contains(&json!("Tin tức")), "{}", reply.content);
    let made = journal.done("update_trade", &json!({ "id": id, "tags": ["Phiên Á"], "create_options": true }));
    assert_eq!(made.content["stored"]["tags"], json!(["Phiên Á"]));
    let options = journal.done("list_options", &Value::Null);
    assert!(options.content["tags"].as_array().expect("the tags").contains(&json!("Phiên Á")));
}

#[test]
fn trades_are_deleted_once_the_trader_says_so() {
    let mut journal = Journal::new();
    let first = id(&journal.done("add_trade", &open_sell()));
    journal.done("add_trade", &won_sell());
    assert!(journal.refused("delete_trades", &json!({ "ids": ["9:9:9"] })).contains("no trade"));
    let reply = journal.done("delete_trades", &json!({ "ids": [first, first] }));
    let Effect::Confirm(deletion) = &reply.effect else { panic!("the trader is asked: {:?}", reply.effect) };
    assert_eq!(deletion.trades.len(), 1, "a trade named twice is one");
    assert_eq!(journal.done("find_trades", &json!({})).content["found"], json!(2), "nothing is gone yet");
    assert_eq!(delete(&mut journal.db, deletion).expect("deleted"), 1);
    assert_eq!(journal.done("find_trades", &json!({})).content["found"], json!(1));
    assert_eq!(journal.files().len(), 2, "the image both trades had stays with the one left");
}

#[test]
fn money_and_notes_are_left_out_until_they_are_shared() {
    let mut journal = Journal::new();
    let id = synced(&mut journal);
    let key = TradeKey::parse(&id).expect("an id");
    journal.done("update_trade", &json!({ "id": id, "append_notes": "Bí mật", "mistakes": ["Dời SL"] }));
    let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 17).expect("a date");
    let everything = |journal: &mut Journal| -> String {
        let mut said = vec![
            journal.done("find_trades", &json!({})).content,
            journal.done("get_trade", &json!({ "id": id })).content,
            journal.done("statistics", &json!({ "group_by": "mistake" })).content,
            period_facts(&journal.db, &journal.ctx, Period::Week, day).expect("reads").expect("a trade that week"),
            trade_facts(&journal.db, &journal.ctx, &key).expect("reads"),
        ];
        said.push(journal.done("list_options", &json!({})).content);
        said.iter().map(Value::to_string).collect()
    };
    let hidden = everything(&mut journal);
    assert!(!hidden.contains("40.0") && !hidden.contains("\"net\"") && !hidden.contains("currencies"), "{hidden}");
    assert!(!hidden.contains("\"lot\""), "nor how much was risked, which is money too: {hidden}");
    assert!(!hidden.contains("Bí mật") && hidden.contains("notes_hidden"), "{hidden}");
    assert!(!hidden.contains("52012345") && !hidden.contains("Nguyễn Văn A"), "nor whose account it is: {hidden}");
    assert!(hidden.contains("\"result_r\":2.0"), "R is always there: {hidden}");
    assert!(journal.refused("update_trade", &json!({ "id": id, "notes": "Mới" })).contains("append"));
    let emptied_first = json!({ "id": id, "clear": ["notes"], "notes": "Mới" });
    assert!(journal.refused("update_trade", &emptied_first).contains("append"), "the same in two steps");
    // Where to allow it is named as the app names it, for the model to repeat.
    let place = "Cài đặt → Trợ lý AI";
    assert!(journal.refused("read_day_note", &json!({ "day": "2026-12-17" })).contains(place));
    assert!(chat_instructions(&journal.ctx).contains(place));

    journal.ctx.share = Share { money: true, notes: true };
    assert!(!chat_instructions(&journal.ctx).contains(place), "nothing is left to allow");
    let shared = everything(&mut journal);
    assert!(shared.contains("\"net\":40.0") && shared.contains("\"lot\"") && shared.contains("Bí mật"), "{shared}");
    journal.done("update_trade", &json!({ "id": id, "notes": "Mới" }));
}

#[test]
fn a_days_note_is_written_added_to_and_taken_back() {
    let mut journal = Journal::new();
    let day = json!("2026-12-21");
    let first = journal.done("write_day_note", &json!({ "day": day, "plan": "Chỉ đánh XAU", "mood": "Bình tĩnh" }));
    let more = journal.done("write_day_note", &json!({ "day": day, "plan": "Tối đa 2 lệnh", "append": true }));
    journal.ctx.share.notes = true;
    let read = journal.done("read_day_note", &json!({ "day": day })).content;
    assert_eq!((&read["plan"], &read["mood"]), (&json!("Chỉ đánh XAU\nTối đa 2 lệnh"), &json!("Bình tĩnh")));
    assert!(undo(&mut journal.db, change(&first)).is_err(), "written to since");
    undo(&mut journal.db, change(&more)).expect("the last change");
    undo(&mut journal.db, change(&first)).expect("then the first");
    assert_eq!(journal.done("read_day_note", &json!({ "day": day })).content["plan"], json!(""));
}

#[test]
fn statistics_count_the_days_and_groups_asked_for() {
    let mut journal = Journal::new();
    journal.done("add_trade", &won_sell());
    for (day, r) in [("2026-12-14", -1.0), ("2026-12-15", -1.0), ("2026-12-22", 2.0)] {
        let args = json!({ "symbol": "EURUSD", "side": "buy", "status": "closed", "opened": day, "result_r": r });
        journal.done("add_trade", &args);
    }
    journal.done("add_trade", &open_sell());
    let all = journal.done("statistics", &json!({ "group_by": "symbol" })).content;
    assert_eq!(
        (&all["closed_trades"], &all["win_rate_pct"]),
        (&json!(4), &json!(50.0)),
        "an open trade is not counted"
    );
    assert_eq!((&all["total_r"], &all["max_drawdown_r"]), (&json!(2.54), &json!(2.0)));
    assert_eq!((&all["groups"][0]["name"], &all["groups"][0]["trades"]), (&json!("EURUSD"), &json!(3)));
    let week = journal.done("statistics", &json!({ "from": "2026-12-21", "to": "2026-12-22", "group_by": "day" }));
    assert_eq!(week.content["closed_trades"], json!(2));
    assert_eq!(week.content["groups"][0]["name"], json!("2026-12-21"));
    assert_eq!(journal.done("statistics", &json!({ "to": "2026-01-01" })).content, json!({ "closed_trades": 0 }));

    let lost = journal.done("find_trades", &json!({ "outcome": "loss", "limit": 1 })).content;
    assert_eq!((&lost["found"], &lost["shown"]), (&json!(2), &json!(1)));
    assert_eq!(lost["trades"][0]["opened"], json!("2026-12-15"), "newest first");

    let day = tradelens_core::time::naive(to_ms(tradelens_core::time::naive(now_utc_ms()))).date();
    let facts = period_facts(&journal.db, &journal.ctx, Period::Week, day).expect("reads").expect("trades");
    assert_eq!((&facts["from"], &facts["figures"]["closed_trades"]), (&json!("2026-12-21"), &json!(2)));
    assert_eq!(facts["period_before"]["total_r"], json!(-2.0));
    let empty = day - chrono::Duration::days(60);
    assert_eq!(period_facts(&journal.db, &journal.ctx, Period::Week, empty).expect("reads"), None);
}

#[test]
fn every_tool_takes_every_argument_it_is_described_with() {
    let mut journal = Journal::new();
    for tool in tools() {
        let properties = tool.parameters["properties"].as_object().expect("an object");
        let mut args = serde_json::Map::new();
        for name in properties.keys() {
            args.insert(name.clone(), Value::Null);
        }
        for name in tool.parameters["required"].as_array().expect("a list") {
            let name = name.as_str().expect("a name");
            let given = match properties[name]["type"].as_str() {
                Some("array") => json!([]),
                _ => json!("2026-12-21"),
            };
            args.insert(name.to_owned(), properties[name]["enum"].get(0).cloned().unwrap_or(given));
        }
        let reply = journal.run(tool.name, &Value::Object(args));
        let error = reply.content["error"].as_str().unwrap_or_default();
        assert!(!error.contains("not valid") && !error.contains("no tool"), "{}: {error}", tool.name);
    }
    assert!(journal.refused("open_order", &json!({})).contains("no tool named"));
}

#[test]
fn a_trade_closed_before_its_exit_is_known_keeps_its_entry() {
    let mut journal = Journal::new();
    let id = id(&journal.done("add_trade", &open_sell()));
    let closed = journal
        .done("update_trade", &json!({ "id": id, "status": "closed", "closed": "2026-12-21 17:05", "result_r": -0.4 }));
    assert_eq!(closed.content["stored"]["entry"], json!(151.564), "{}", closed.content);
    assert_eq!(closed.content["stored"].get("exit"), None);
    let key = TradeKey::parse(&id).expect("a key");
    let facts = |journal: &Journal| journal.db.manual_trade(&key).expect("reads").expect("still there");
    assert_eq!((facts(&journal).open_price, facts(&journal).close_price), (Some(151.564), None));

    let told = journal.done("update_trade", &json!({ "id": id, "exit": 151.57 }));
    assert_eq!(change(&told).fields, [Field::Exit]);
    assert_eq!((facts(&journal).open_price, facts(&journal).close_price), (Some(151.564), Some(151.57)));
    assert_eq!(facts(&journal).result_r, Some(-0.4), "the result the trader gave stays");
    // Something else changed afterwards leaves both prices as they are.
    journal.done("update_trade", &json!({ "id": id, "stop_loss": 151.6 }));
    assert_eq!((facts(&journal).open_price, facts(&journal).close_price), (Some(151.564), Some(151.57)));
}

#[test]
fn a_trade_entered_at_a_known_time_is_not_closed_by_its_day_alone() {
    let mut journal = Journal::new();
    let id = id(&journal.done("add_trade", &open_sell()));
    let ended = json!({ "id": id, "status": "closed", "closed": "2026-12-22", "exit_reason": "Chạm TP" });
    let why = journal.refused("update_trade", &ended);
    assert!(why.contains("16:20"), "{why}");
    let stored = journal.done("get_trade", &json!({ "id": id }));
    assert_eq!(stored.content["opened"], json!("2026-12-21 16:20"), "{}", stored.content);

    // The trader does not know when it ended: told so, the model gives both days.
    let by_day = json!({
        "id": id, "status": "closed", "opened": "2026-12-21", "closed": "2026-12-22", "exit_reason": "Chạm TP",
    });
    let reply = journal.done("update_trade", &by_day);
    assert_eq!(reply.content["stored"]["opened"], json!("2026-12-21"));
    assert!(reply.content["check"].to_string().contains("kept by its days"), "{}", reply.content);
}

#[test]
fn a_trade_opened_again_forgets_why_it_had_ended() {
    let mut journal = Journal::new();
    let id = id(&journal.done("add_trade", &open_sell()));
    let at = |time: &str, reason: Value| json!({ "id": id, "status": "closed", "closed": time, "exit": 151.595, "exit_reason": reason });
    let stopped = journal.done("update_trade", &at("2026-12-21 16:40", json!("Chạm SL")));
    assert_eq!(stopped.content["stored"]["exit_reason"], json!("Chạm SL"));
    let open = journal.done("update_trade", &json!({ "id": id, "status": "open", "review_later": true }));
    assert_eq!(open.content["stored"].get("exit_reason"), None, "{}", open.content);
    assert!(change(&open).fields.contains(&Field::ExitReason));
    let won = journal
        .done("update_trade", &json!({ "id": id, "status": "closed", "closed": "2026-12-21 17:30", "exit": 151.469 }));
    assert_eq!(won.content["stored"]["exit_reason"], json!("Chạm TP"));
    undo(&mut journal.db, change(&won)).expect("open again");
    undo(&mut journal.db, change(&open)).expect("stopped out again");
    let back = journal.done("get_trade", &json!({ "id": id }));
    assert_eq!(back.content["exit_reason"], json!("Chạm SL"), "what is taken back has its reason again");
}

fn deletion(reply: &Reply) -> &Deletion {
    match &reply.effect {
        Effect::Confirm(deletion) => deletion,
        other => panic!("the trader is not asked: {other:?}"),
    }
}

#[test]
fn a_question_answered_late_deletes_only_what_it_was_about() {
    let mut journal = Journal::new();
    let ids = json!({ "ids": [id(&journal.done("add_trade", &open_sell()))] });
    let (first, second) = (journal.done("delete_trades", &ids), journal.done("delete_trades", &ids));
    assert_eq!(delete(&mut journal.db, deletion(&first)).expect("deleted"), 1);
    // The next trade does not take the place of the deleted one.
    let gold = id(&journal.done("add_trade", &won_sell()));
    assert_ne!(json!([gold]), ids["ids"]);
    assert_eq!(delete(&mut journal.db, deletion(&second)).expect("nothing to delete"), 0);
    assert_eq!(journal.done("find_trades", &json!({})).content["found"], json!(1));

    // A trade edited since is not the one the trader saw in the question.
    let asked = journal.done("delete_trades", &json!({ "ids": [gold] }));
    journal.done("update_trade", &json!({ "id": gold, "stop_loss": 2664.0 }));
    assert!(delete(&mut journal.db, deletion(&asked)).is_err());
    assert_eq!(journal.done("find_trades", &json!({})).content["found"], json!(1));
}

#[test]
fn a_card_names_the_account_once_there_are_several() {
    let mut journal = Journal::new();
    let of = |reply: &Reply| match &change(reply).subject {
        Subject::Added(line) => line.account.clone(),
        other => panic!("not an added trade: {other:?}"),
    };
    assert_eq!(of(&journal.done("add_trade", &open_sell())), None, "one account needs no name");
    let info = AccountInfo { login: "777001".into(), server: "Demo".into(), name: "Demo".into(), ..Default::default() };
    let other = journal.db.upsert_account(&info).expect("an account");
    let mut gold = won_sell();
    gold["account_id"] = json!(other);
    assert_eq!(of(&journal.done("add_trade", &gold)).as_deref(), Some("Demo (777001)"));
}

/// A setup seen on a chart and not taken, whose target was reached afterwards.
fn missed_buy() -> Value {
    json!({
        "symbol": "xauusd", "side": "buy", "seen": "2026-12-21 14:05", "entry": 2650.0, "stop_loss": 2645.0,
        "take_profit": 2665.0, "outcome_price": 2665.0, "images": [1],
        "from_trade": null, "account_id": null, "setup": null, "reason": null, "notes": null,
    })
}

fn count(journal: &mut Journal, tool: &str) -> Value {
    journal.done(tool, &json!({})).content["found"].clone()
}

#[test]
fn a_missed_trade_goes_to_its_own_list_and_can_be_taken_back() {
    let mut journal = Journal::new();
    let mut args = missed_buy();
    args["reason"] = json!("sợ sau lệnh thua");
    let reply = journal.done("add_missed_trade", &args);
    let stored = &reply.content["stored"];
    assert_eq!(
        (&stored["symbol"], &stored["side"], &stored["seen"], &stored["images"]),
        (&json!("XAUUSD"), &json!("buy"), &json!("2026-12-21 14:05"), &json!(1))
    );
    assert_eq!((&stored["would_be_r"], &stored["reason"]), (&json!(3.0), &json!("Sợ sau lệnh thua")));
    let Subject::MissedAdded(line) = &change(&reply).subject else { panic!("a missed trade") };
    assert_eq!((line.symbol.as_str(), line.images, line.would_be_r), ("XAUUSD", 1, Some(3.0)));
    assert_eq!(count(&mut journal, "find_trades"), json!(0), "it is no trade");
    assert_eq!(journal.db.accounts().expect("reads").len(), 0, "and makes no account");

    let found = journal.done("find_missed_trades", &json!({ "symbol": "xau", "reason": "Sợ sau lệnh thua" })).content;
    assert_eq!((&found["found"], &found["missed_trades"][0]["id"]), (&json!(1), &stored["id"]));
    assert_eq!(found["r_of_the_ones_that_would_have_won"], json!(3.0));
    assert_eq!(journal.done("find_missed_trades", &json!({ "to": "2026-12-20" })).content["found"], json!(0));

    undo(&mut journal.db, change(&reply)).expect("taken back");
    assert_eq!(count(&mut journal, "find_missed_trades"), json!(0));
    assert_eq!(journal.files().len(), 0, "the image goes with it");
    assert!(undo(&mut journal.db, change(&reply)).is_err(), "it is taken back once");
}

#[test]
fn a_missed_trade_needs_only_its_symbol_and_side() {
    let mut journal = Journal::new();
    let reply = journal.done("add_missed_trade", &json!({ "symbol": "eur/usd", "side": "sell" }));
    assert_eq!(reply.content["stored"]["seen"], json!("2026-12-22 10:00"), "seen now");
    assert!(reply.content["check"][0].as_str().expect("a remark").contains("seen now"));
    let by_day = journal.done("add_missed_trade", &json!({ "symbol": "US30", "side": "buy", "seen": "2026-12-20" }));
    assert_eq!(by_day.content["stored"]["seen"], json!("2026-12-20 00:00"));
    assert!(journal.refused("add_missed_trade", &json!({ "side": "buy" })).contains("`symbol` is missing"));
    assert!(journal.refused("add_missed_trade", &json!({ "symbol": "US30" })).contains("`side` is missing"));
}

#[test]
fn a_missed_trade_that_cannot_be_or_is_there_already_is_refused() {
    let mut journal = Journal::new();
    let with = |name: &str, value: Value| {
        let mut args = missed_buy();
        args[name] = value;
        args
    };
    assert!(journal.refused("add_missed_trade", &with("side", json!("sell"))).contains("look at the side"));
    assert!(journal.refused("add_missed_trade", &with("stop_loss", json!(2651.0))).contains("look at the side"));
    assert!(journal.refused("add_missed_trade", &with("entry", json!(0))).contains("more than 0"));
    let future = journal.refused("add_missed_trade", &with("seen", json!("2026-12-22 10:01")));
    assert!(future.contains("later than now"), "{future}");
    assert_eq!(journal.files().len(), 0, "nothing is kept of what was refused");

    let reason = journal.run("add_missed_trade", &with("reason", json!("Mất mạng")));
    assert!(reason.content["options"].as_array().expect("the reasons").contains(&json!("Không ở máy")));
    let setup = journal.run("add_missed_trade", &with("setup", json!("Breakout")));
    assert!(setup.is_error() && setup.content["options"].is_array(), "{}", setup.content);

    let mut first = with("reason", json!("Mất mạng"));
    first["create_options"] = json!(true);
    let first = journal.done("add_missed_trade", &first);
    let again = journal.run("add_missed_trade", &with("entry", json!(2650.01)));
    assert_eq!(again.content["existing"]["id"], first.content["stored"]["id"], "{}", again.content);
    journal.done("add_missed_trade", &with("allow_duplicate", json!(true)));
}

#[test]
fn a_missed_trade_is_edited_and_the_edit_taken_back() {
    let mut journal = Journal::new();
    let id = id(&journal.done("add_missed_trade", &missed_buy()));
    let edit = json!({
        "id": id, "seen": "2026-12-20", "outcome_price": 2645.0, "reason": "Không ở máy", "append_notes": "Đi ngủ",
    });
    let reply = journal.done("update_missed_trade", &edit);
    let stored = &reply.content["stored"];
    assert_eq!((&stored["seen"], &stored["would_be_r"]), (&json!("2026-12-20 14:05"), &json!(-1.0)));
    assert_eq!(change(&reply).fields, [Field::Seen, Field::Outcome, Field::MissedReason, Field::Notes]);
    assert_eq!((stored.get("notes"), &stored["notes_hidden"]), (None, &json!(true)), "notes are not shared");
    let over = journal.refused("update_missed_trade", &json!({ "id": id, "clear": ["notes"], "notes": "Khác" }));
    assert!(over.contains("append"), "{over}");
    let same = journal.done("update_missed_trade", &json!({ "id": id, "outcome_price": 2645.0 }));
    assert_eq!(same.effect, Effect::None, "{}", same.content);

    let cleared = journal.done("update_missed_trade", &json!({ "id": id, "clear": ["images", "take_profit"] }));
    assert_eq!(change(&cleared).fields, [Field::TakeProfit, Field::Images]);
    assert!(undo(&mut journal.db, change(&reply)).is_err(), "it has changed since that one");
    undo(&mut journal.db, change(&cleared)).expect("the last change");
    undo(&mut journal.db, change(&reply)).expect("then the one before");
    journal.ctx.share.notes = true;
    let back = &journal.done("find_missed_trades", &json!({})).content["missed_trades"][0];
    assert_eq!((&back["seen"], &back["images"]), (&json!("2026-12-21 14:05"), &json!(1)));
    assert_eq!((back.get("notes"), back.get("reason")), (None, None));
}

#[test]
fn a_trade_filed_in_the_wrong_list_is_moved_with_its_note_and_images() {
    let mut journal = Journal::new();
    // On a server two hours ahead of UTC: a missed trade is kept on the trader's own clock.
    let info =
        AccountInfo { login: "7".into(), server: "S".into(), server_offset_min: Some(120), ..AccountInfo::default() };
    journal.db.upsert_account(&info).expect("account");
    let mut wrong = won_sell();
    wrong["notes"] = json!("Bí mật");
    wrong["tags"] = json!(["Tin tức"]);
    let trade = id(&journal.done("add_trade", &wrong));

    let moved = journal.done(
        "add_missed_trade",
        &json!({ "from_trade": trade, "reason": "Đang họp", "create_options": true, "notes": "Không kịp vào" }),
    );
    let stored = &moved.content["stored"];
    assert_eq!((&stored["symbol"], &stored["seen"]), (&json!("XAUUSD"), &json!("2026-12-21 12:23")));
    assert_eq!((&stored["would_be_r"], &stored["images"]), (&json!(2.54), &json!(2)));
    assert!(!moved.content.to_string().contains("Bí mật"), "the note comes along without being told");
    assert!(moved.content["check"].to_string().contains("tags"), "what is left behind is said: {}", moved.content);
    let asked = journal.done("delete_trades", &json!({ "ids": [trade] }));
    assert_eq!(delete(&mut journal.db, deletion(&asked)).expect("deleted"), 1);
    assert_eq!((count(&mut journal, "find_trades"), journal.files().len()), (json!(0), 2), "the images stay");
    let error = undo(&mut journal.db, change(&moved)).expect_err("it is the only copy left").to_string();
    assert!(error.contains("bản duy nhất"), "{error}");

    // And back: it was taken after all.
    let missed = id(&moved);
    let back = json!({
        "from_missed": missed, "symbol": "XAUUSD", "side": "sell", "status": "open", "opened": "2026-12-21 12:23",
    });
    let taken = journal.done("add_trade", &back);
    assert!(taken.content["check"].to_string().contains("reason"), "what is left behind is said: {}", taken.content);
    let stored = &taken.content["stored"];
    assert_eq!((&stored["entry"], &stored["stop_loss"]), (&json!(2662.517), &json!(2665.648)));
    assert_eq!((&stored["images"], &stored["notes_hidden"]), (&json!(2), &json!(true)));
    undo(&mut journal.db, change(&taken)).expect("the missed trade is still there");
    assert_eq!(journal.files().len(), 2, "with its images");
    let taken = journal.done("add_trade", &back);
    let asked = journal.done("delete_trades", &json!({ "ids": [missed] }));
    assert_eq!(delete(&mut journal.db, deletion(&asked)).expect("deleted"), 1);
    assert!(undo(&mut journal.db, change(&taken)).is_err(), "now this one is the only copy");
    journal.ctx.share.notes = true;
    let kept = journal.done("get_trade", &json!({ "id": id(&taken) })).content;
    assert_eq!(kept["notes"], json!("Bí mật\nKhông kịp vào"));
}

#[test]
fn trades_and_missed_trades_are_deleted_by_one_yes_or_not_at_all() {
    let mut journal = Journal::new();
    let trade = id(&journal.done("add_trade", &open_sell()));
    let missed = id(&journal.done("add_missed_trade", &missed_buy()));
    let ids = json!({ "ids": [missed, trade, missed] });
    assert!(journal.refused("delete_trades", &json!({ "ids": ["missed:99"] })).contains("no missed trade"));
    let asked = journal.done("delete_trades", &ids);
    assert_eq!((deletion(&asked).count(), deletion(&asked).missed.len()), (2, 1), "one named twice is one");
    journal.done("update_missed_trade", &json!({ "id": missed, "stop_loss": 2644.0 }));
    assert!(delete(&mut journal.db, deletion(&asked)).is_err(), "it is not the one the trader saw");
    assert_eq!(count(&mut journal, "find_trades"), json!(1), "nothing went");

    let asked = journal.done("delete_trades", &ids);
    assert_eq!(delete(&mut journal.db, deletion(&asked)).expect("deleted"), 2);
    assert_eq!((count(&mut journal, "find_trades"), count(&mut journal, "find_missed_trades")), (json!(0), json!(0)));
    assert_eq!(journal.files().len(), 0);
}
