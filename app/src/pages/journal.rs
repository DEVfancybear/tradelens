//! Nhật ký ngày (daily journal): the plan before the session and the review after it, with the day's trades and
//! the rules they broke beside them. Design: `docs/design/screens/daily-journal.html`.

use std::{collections::HashMap, time::Duration};

use chrono::{Datelike, Days, NaiveDate, Weekday};
use nsh_base::theme;
use nsh_core::prelude::*;
use tradelens_core::{
    ChecklistItem, DayNote, Db, DbError, Side, TradeKey,
    catalog::{CatalogKind, CustomValues, FieldDef, FieldScope, FieldValue},
    form::{BuiltinField, FormLayout},
    metrics::{self, Sample, Unit},
    rules::{self, Violation},
    time::format_day,
};

use super::{
    account_picker::account_picker,
    account_trades::{self, AccountTrades},
    leaving,
};
use crate::i18n::plural;
use crate::{
    format::{self, MoneyColumn, Position, Sign},
    insight,
    nav::{self, Onward},
    store::{AccountFilter, Reading, Writer, query, query_with, store, writer},
    ui::{
        chips::{Tone, chip, figure_text, pnl_text},
        controls::{Choice, Variant, action, action_when, icon_action, select_value, textarea},
        date_picker::{DatePick, date_pick, date_trigger},
        icons::Icon,
        parts::{card, empty_state, error_line, page_with, save_status},
        properties::{PropertyEdits, PropertyList, property_list},
        selectable_card::selectable_card,
        theme::loss,
    },
};

/// How often unsaved edits are written (the page saves by itself, the button only hurries it).
const AUTOSAVE: Duration = Duration::from_secs(2);

/// One trade of the day as the summary lists it.
#[derive(Debug, Clone, PartialEq)]
struct DayTrade {
    key: TradeKey,
    /// When it opened, on the trader's clock.
    time: String,
    symbol: String,
    side: Side,
    closed: bool,
    net: f64,
    /// The money is known (a trade imported in R has none).
    money: bool,
    r: Option<f64>,
    currency: String,
    /// The rule it broke, when it broke one.
    violation: Option<String>,
}

/// One day of the week strip.
#[derive(Debug, Clone, PartialEq)]
struct WeekDay {
    day: NaiveDate,
    net: Option<f64>,
    /// The unit `net` is in: R for a day whose trades have no money.
    unit: Unit,
    written: bool,
}

/// What the page reads for one day.
#[derive(Debug, Clone, PartialEq)]
struct DayData {
    /// The account the note belongs to; 0 is all accounts.
    account: i64,
    day: NaiveDate,
    note: DayNote,
    values: CustomValues,
    layout: FormLayout,
    defs: Vec<FieldDef>,
    /// The options of the mood, archived ones left out.
    moods: Vec<(String, String)>,
    trades: Vec<DayTrade>,
    /// The rules broken that no single trade broke.
    day_violations: Vec<String>,
    /// The checklist items and how many of the day's trades confirmed each.
    checklist: Vec<(ChecklistItem, usize)>,
    week: Vec<WeekDay>,
    currency: String,
}

impl DayData {
    /// What the closed trades of the day made: money, or R when none of them has money; `None` for a
    /// day with no closed trade, which has no result (not a result of zero).
    fn closed_result(&self) -> Option<(f64, Unit)> {
        let closed: Vec<&DayTrade> = self.trades.iter().filter(|t| t.closed).collect();
        if closed.is_empty() {
            None
        } else if closed.iter().all(|t| !t.money) {
            Some((closed.iter().filter_map(|t| t.r).sum(), Unit::R))
        } else {
            Some((closed.iter().filter(|t| t.money).map(|t| t.net).sum(), Unit::Money))
        }
    }

    /// Whether the day's list has a money column: some trade of the day has money.
    fn has_money_column(&self) -> bool {
        self.trades.iter().any(|t| t.money)
    }
}

impl DayTrade {
    /// Whether the trade won: by its money, or by its R when it has no money.
    fn won(&self) -> bool {
        self.closed && if self.money { self.net > 0.0 } else { self.r.is_some_and(|r| r > 0.0) }
    }
}

/// The Monday-to-Sunday week `day` is in.
fn week_of(day: NaiveDate) -> Vec<NaiveDate> {
    let monday = day.week(Weekday::Mon).first_day();
    (0..7).filter_map(|n| monday.checked_add_days(Days::new(n))).collect()
}

/// The day as the header says it: `Thứ 6, 20/11/2026` (`Friday, 20/11/2026`).
fn day_title(day: NaiveDate) -> String {
    format!("{}, {}", format::weekday_name(day.weekday()), format_day(day))
}

/// Adds the trades of `own` that fall on `day` to `sink` (with their opening time, to order by), each
/// marked with the rule it broke when `violations` holds one for it.
fn trades_of_day(own: &AccountTrades, day: NaiveDate, violations: &[Violation], sink: &mut Vec<(i64, DayTrade)>) {
    for trade in &own.trades {
        let at = trade.close_time.unwrap_or(trade.open_time);
        if own.clock.day(at) != day {
            continue;
        }
        sink.push((
            trade.open_time,
            DayTrade {
                key: trade.key.clone(),
                time: if trade.time_known() {
                    own.clock.local(trade.open_time).format("%H:%M").to_string()
                } else {
                    "—".to_owned()
                },
                symbol: trade.symbol.clone(),
                side: trade.side,
                closed: trade.is_closed(),
                net: trade.net(),
                money: trade.money_known(),
                r: None,
                currency: own.account.currency.clone(),
                violation: violations.iter().find(|v| v.trade.as_ref() == Some(&trade.key)).map(|v| v.kind.label()),
            },
        ));
    }
}

/// Reads the day `day` for the chosen account (`None`: all accounts).
fn load(db: &Db, account: Option<i64>, day: NaiveDate) -> Result<DayData, DbError> {
    let note_account = account.unwrap_or(0);
    let owned = account_trades::load(db, account)?;
    let journals: HashMap<TradeKey, tradelens_core::JournalEntry> = db.journals(account)?.into_iter().collect();

    let mut listed: Vec<(i64, DayTrade)> = Vec::new();
    let mut day_violations: Vec<String> = Vec::new();
    let mut per_day: HashMap<NaiveDate, metrics::DayStat> = HashMap::new();
    for own in &owned {
        let rules = db.rules(own.account.id)?;
        let samples = own.samples();
        let curve = own.curve();
        let found: Vec<Violation> =
            rules::evaluate(&rules, &samples, |ms| rules::balance_before(&curve, ms), own.clock)
                .into_iter()
                .filter(|v| v.day == day)
                .collect();
        day_violations.extend(found.iter().filter(|v| v.trade.is_none()).map(|v| v.kind.label()));
        trades_of_day(own, day, &found, &mut listed);
        // The week strip adds up the same way the calendar does, with each trade's R: the plain
        // samples above carry none, so a day of trades kept in R would show 0.0R.
        let rated: Vec<Sample<'_>> = own
            .trades
            .iter()
            .filter(|t| t.is_closed())
            .map(|trade| Sample { trade, r: trade.r_multiple(journals.get(&trade.key).and_then(|j| j.planned_risk)) })
            .collect();
        for (date, stat) in metrics::daily(&rated, own.clock) {
            let total = per_day.entry(date).or_default();
            total.net += stat.net;
            total.r += stat.r;
            total.r_trades += stat.r_trades;
            total.trades += stat.trades;
            total.wins += stat.wins;
            total.money_trades += stat.money_trades;
        }
    }
    listed.sort_by_key(|(opened, _)| *opened);
    let mut trades: Vec<DayTrade> = listed.into_iter().map(|(_, t)| t).collect();
    for trade in &mut trades {
        let planned = journals.get(&trade.key).and_then(|j| j.planned_risk);
        trade.r = owned
            .iter()
            .flat_map(|o| o.trades.iter())
            .find(|t| t.key == trade.key)
            .filter(|t| t.is_closed())
            .and_then(|t| t.r_multiple(planned));
    }

    let items = match account {
        Some(id) => db.checklist(Some(id))?,
        None => db.checklist(None)?,
    };
    let checklist = items
        .into_iter()
        .map(|item| {
            let confirmed =
                trades.iter().filter(|t| journals.get(&t.key).is_some_and(|j| j.checklist.contains(&item.id))).count();
            (item, confirmed)
        })
        .collect();

    let mut week = Vec::new();
    for date in week_of(day) {
        let written = db.day_note(note_account, date)? != DayNote::default();
        let stat = per_day.get(&date);
        week.push(WeekDay {
            day: date,
            net: stat.map(metrics::DayStat::result),
            unit: stat.map_or(Unit::Money, metrics::DayStat::unit),
            written,
        });
    }

    let currencies: std::collections::BTreeSet<&str> = owned.iter().map(|o| o.account.currency.as_str()).collect();
    let currency = if currencies.len() == 1 {
        currencies.into_iter().next().unwrap_or_default().to_owned()
    } else {
        String::new()
    };
    let moods = db
        .catalog(CatalogKind::Emotion)?
        .into_iter()
        .filter(|item| !item.archived)
        .map(|item| (item.key, item.label))
        .collect();

    Ok(DayData {
        account: note_account,
        day,
        note: db.day_note(note_account, day)?,
        values: db.day_values(note_account, day)?,
        layout: db.form_layout(FieldScope::Day)?,
        defs: db.field_defs(FieldScope::Day)?,
        moods,
        trades,
        day_violations,
        checklist,
        week,
        currency,
    })
}

/// What the trader has typed for the day.
#[derive(Debug, Clone, PartialEq, Default)]
struct Edits {
    note: DayNote,
    values: CustomValues,
}

impl Edits {
    fn of(data: &DayData) -> Self {
        Self { note: data.note.clone(), values: data.values.clone() }
    }
}

/// The signals of the form, one per field so that typing in one never redraws another.
#[derive(Clone, Copy)]
struct Fields {
    plan: Signal<String>,
    review: Signal<String>,
    mood: Signal<String>,
    values: Signal<CustomValues>,
    layout: Signal<FormLayout>,
    defs: Signal<Vec<FieldDef>>,
}

impl Fields {
    fn new() -> Self {
        Self {
            plan: signal(String::new()),
            review: signal(String::new()),
            mood: signal(String::new()),
            values: signal(CustomValues::new()),
            layout: signal(FormLayout::default_for(FieldScope::Day)),
            defs: signal(Vec::new()),
        }
    }

    /// The edits as they are now (nothing subscribes).
    fn edits(&self) -> Edits {
        Edits {
            note: DayNote {
                plan: self.plan.get_untracked(),
                review: self.review.get_untracked(),
                mood: self.mood.get_untracked(),
            },
            values: self.values.get_untracked(),
        }
    }

    /// Shows what was read.
    fn adopt(&self, data: &DayData) {
        batch(|| {
            self.plan.set(data.note.plan.clone());
            self.review.set(data.note.review.clone());
            self.mood.set(data.note.mood.clone());
            self.values.set(data.values.clone());
        });
    }
}

/// The key the day's edits are kept under: the account (0 for all) and the day.
type Context = (i64, NaiveDate);

/// The form's state and how it is kept: what is typed, what was last read or saved, and the
/// day it belongs to. A `Copy` handle of signals.
#[derive(Clone, Copy)]
struct Session {
    fields: Fields,
    write: Writer,
    /// What was last read or saved, to know whether the form holds unsaved edits.
    saved: Signal<Edits>,
    /// The account and day the form shows.
    context: Signal<Option<Context>>,
    dirty: Memo<bool>,
    status: Signal<String>,
    busy: Signal<bool>,
    /// The last write did not go through.
    failed: Signal<bool>,
}

impl Session {
    fn new(write: Writer) -> Self {
        let fields = Fields::new();
        let saved = signal(Edits::default());
        let dirty = computed(move || {
            Edits {
                note: DayNote { plan: fields.plan.get(), review: fields.review.get(), mood: fields.mood.get() },
                values: fields.values.get(),
            } != saved.get()
        });
        Self {
            fields,
            write,
            saved,
            context: signal(None),
            dirty,
            status: signal(String::new()),
            busy: signal(false),
            failed: signal(false),
        }
    }

    /// Writes `edits` as the note and the values of `at`, then runs `then`; a write that fails says so and
    /// runs nothing.
    fn persist(self, at: Context, edits: Edits, then: Onward) {
        self.busy.set(true);
        let (account, date) = at;
        let written = edits.clone();
        self.write.run(
            move |db: &mut Db| {
                db.save_day_note(account, date, &edits.note)?;
                db.save_day_values(account, date, &edits.values)
            },
            move |result| {
                self.busy.set(false);
                match result {
                    Ok(()) => {
                        if self.context.get_untracked() == Some(at) {
                            self.saved.set(written);
                        }
                        self.failed.set(false);
                        self.status.set(t!("journal.autosaved", time = chrono::Local::now().format("%H:%M")));
                        then();
                    }
                    Err(error) => {
                        self.failed.set(true);
                        self.status.set(error);
                    }
                }
            },
        );
    }

    /// Writes the edits when there are some and no write is under way.
    fn save_now(self) {
        let Some(at) = self.context.get_untracked() else { return };
        if !self.busy.get_untracked() && self.dirty.get_untracked() {
            self.persist(at, self.fields.edits(), Box::new(|| {}));
        }
    }

    /// Saves what the timer has not yet when another page is asked for, then lets it show. After a write that
    /// failed, asks first.
    fn save_before_leaving(self) {
        leaving::save_first(
            move || self.dirty.get_untracked() && self.context.get_untracked().is_some(),
            move || self.failed.get_untracked(),
            move |onward| {
                if let Some(at) = self.context.get_untracked() {
                    self.persist(at, self.fields.edits(), onward);
                }
            },
        );
    }

    /// Shows what `data` reads. It replaces the form unless the form holds edits for the same
    /// day; edits for another day or account are written first. A memo, so that a read that
    /// is under way (and still holds the old data) never undoes an edit just made.
    fn follow(self, data: Reading<DayData>) {
        let latest = computed(move || data.value());
        effect(move || {
            let Some(read) = latest.get() else { return };
            untracked(|| {
                batch(|| {
                    self.fields.layout.set(read.layout.clone());
                    self.fields.defs.set(read.defs.clone());
                });
                let key = (read.account, read.day);
                let current = self.context.get_untracked();
                let holds_edits = self.dirty.get_untracked();
                if current == Some(key) && holds_edits {
                    return;
                }
                if let Some(old) = current.filter(|old| *old != key && holds_edits) {
                    self.persist(old, self.fields.edits(), Box::new(|| {}));
                }
                batch(|| {
                    self.fields.adopt(&read);
                    self.saved.set(Edits::of(&read));
                    self.context.set(Some(key));
                });
            });
        });
    }
}

pub(crate) fn journal() -> impl IntoElement {
    let (store, write) = (store(), writer());
    // Today on the clock the trader chose, as the snapshot knows it.
    let today = move || store.snapshot_now().zone.today(chrono::Utc::now().timestamp_millis());
    let day = signal(today());
    // The page opens on today, and keeps to today while the trader has not moved off it: the
    // first snapshot (with the server's offset) may arrive after the page, and midnight passes.
    let on_today = signal(true);
    effect(move || {
        let _ = store.snapshot();
        if on_today.get_untracked() {
            let now = today();
            if day.get_untracked() != now {
                day.set(now);
            }
        }
    });
    let data = query_with(move || day.get(), |db, account, day| load(db, account, *day));
    let session = Session::new(write);
    session.follow(data);
    set_interval(AUTOSAVE, move || session.save_now());
    session.save_before_leaving();
    let (fields, dirty, status, busy) = (session.fields, session.dirty, session.status, session.busy);
    // The form is only offered once the day has been read: text typed before would be replaced by
    // what was read, and a press of "Ngày trước" would have nothing to save it under.
    let loaded = computed(move || session.context.get().is_some());
    // Whether the day has a note stored: an empty day says "Lưu nhật ký" (greyed), not "Đã lưu".
    let stored = computed(move || session.saved.with(|saved| *saved != Edits::default()));
    let save_now = move || session.save_now();

    let go = move |to: NaiveDate| {
        if dirty.get_untracked() {
            save_now();
        }
        on_today.set(to == today());
        day.set(to);
    };
    // A day the search or the calendar asked for: show it (with its account), then forget it.
    effect(move || {
        let Some((wanted, account)) = nav::requested_journal_day() else { return };
        untracked(|| {
            batch(|| {
                store.accounts.set(account.map_or(AccountFilter::All, AccountFilter::One));
                go(wanted);
            });
            nav::take_journal_day();
        });
    });
    let step = move |days: i64| {
        let from = day.get_untracked();
        let to = if days < 0 {
            from.checked_sub_days(Days::new(days.unsigned_abs()))
        } else {
            from.checked_add_days(Days::new(days.unsigned_abs()))
        };
        if let Some(to) = to {
            go(to);
        }
    };

    // The days the calendar marks: those with trades, and those with a note of the account in view.
    let trade_days = computed(move || {
        insight::daily_results(&store.snapshot()).keys().copied().collect::<std::collections::BTreeSet<NaiveDate>>()
    });
    let noted_days = query(|db, account| db.days_with_notes(account.unwrap_or(0)));

    let actions = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_3()
        .child(icon_action(Icon::ChevronLeft, t!("journal.previous"), Variant::Secondary, move || step(-1)))
        .child(date_pick(
            DatePick::day(t!("journal.pick"), move || Some(day.get()), today, go).marking(move |date| {
                // A day is marked when it has trades or a note.
                trade_days.with(|days| days.contains(&date)) || noted_days.value().is_some_and(|d| d.contains(&date))
            }),
            date_trigger(move || day_title(day.get())),
        ))
        .child(icon_action(Icon::ChevronRight, t!("journal.next"), Variant::Secondary, move || step(1)))
        .child(action(t!("common.today"), Variant::Secondary, move || go(today())))
        .child(account_picker())
        .child(save_status(move || status.get()).text_xs())
        .child(action_when(
            // Typing saves by itself: the button only saves at once, and says so when nothing waits.
            move || {
                SharedString::from(if dirty.get() || !stored.get() { t!("journal.save") } else { t!("journal.saved") })
            },
            Variant::Primary,
            move || dirty.get() && !busy.get(),
            save_now,
        ));

    page_with(
        t!("journal.title"),
        t!("journal.summary"),
        actions,
        view().gap_6().child(dynamic(move || data.error().map(error_line))).child(week_strip(data, day, go)).child(
            view()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap_6()
                .child(view().flex_1().min_w(px(520.0)).gap_6().child(form_card(data, write, fields, loaded)))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(320.0))
                        .max_w(px(420.0))
                        .gap_6()
                        .child(trades_card(data))
                        .child(checklist_card(data)),
                ),
        ),
    )
}

/// The week the chosen day is in, one card per day.
fn week_strip(
    data: Reading<DayData>,
    day: Signal<NaiveDate>,
    go: impl Fn(NaiveDate) + Copy + 'static,
) -> impl IntoElement {
    let weekdays = computed(move || week_of(day.get()));
    view().flex_row().gap_3().child(dynamic(move || {
        let dates = weekdays.get();
        untracked(|| {
            dates
                .into_iter()
                .map(|date| {
                    let figure = move || data.value().and_then(|d| d.week.iter().find(|w| w.day == date).cloned());
                    let net = move || {
                        let unit = figure().map_or(Unit::Money, |w| w.unit);
                        figure().and_then(|w| w.net).map_or_else(
                            || "—".to_owned(),
                            |n| match unit {
                                Unit::R => format::r_text(Some(n)),
                                Unit::Money => {
                                    let currency = data.value().map_or_default(|d| d.currency.clone());
                                    format::money(n, Sign::Always, &currency)
                                }
                            },
                        )
                    };
                    let body = view()
                        .items_center()
                        .gap_1()
                        .child(
                            text(format::weekday_short(date.weekday()))
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(text(date.day().to_string()).text_xl().font_weight(FontWeight::SEMIBOLD))
                        .child(pnl_text(net).text_xs())
                        .child(
                            text(move || {
                                if figure().is_some_and(|w| w.written) {
                                    t!("journal.written")
                                } else {
                                    t!("journal.not_written")
                                }
                            })
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                        );
                    view().flex_1().min_w(px(0.0)).child(selectable_card(
                        t!("journal.day_card", day = format_day(date)),
                        move || day.get() == date,
                        move || go(date),
                        body,
                    ))
                })
                .collect::<Vec<_>>()
        })
    }))
}

/// The form of the day: the built-in plan, review and mood, and the trader's own properties,
/// arranged the way the trader set the form up.
fn form_card(data: Reading<DayData>, write: Writer, fields: Fields, loaded: Memo<bool>) -> impl IntoElement {
    // Edits come from popovers and rows that leave the screen with them (a property deleted, hidden,
    // renamed): their writes are tasks of the page, which outlives them (lesson 1.2).
    let owner = Owner::current();
    let on_layout = move |layout: FormLayout| {
        fields.layout.set(layout.clone());
        owner.run(|| write.run(move |db: &mut Db| db.save_form_layout(&layout), |_| {}));
    };
    let on_value = move |key: &str, value: Option<FieldValue>| {
        let key = key.to_owned();
        fields.values.update(|all| match value {
            Some(v) => {
                all.insert(key, v);
            }
            None => {
                all.remove(&key);
            }
        });
    };
    let on_def = move |def: FieldDef| {
        let mut def = def;
        // A property added a moment ago has no id until its first save has come back.
        if def.id == 0
            && let Some(known) = fields.defs.get_untracked().iter().find(|d| d.key == def.key)
        {
            def.id = known.id;
        }
        fields.defs.update(|all| match all.iter_mut().find(|d| d.key == def.key) {
            Some(slot) => *slot = def.clone(),
            None => all.push(def.clone()),
        });
        let key = def.key.clone();
        owner.run(|| {
            write.run(
                move |db: &mut Db| db.save_field_def(&def),
                move |result| {
                    if let Ok(id) = result {
                        fields.defs.update(|all| {
                            if let Some(slot) = all.iter_mut().find(|d| d.key == key && d.id == 0) {
                                slot.id = id;
                            }
                        });
                    }
                },
            );
        });
    };
    let moods = move || data.value().map_or_default(|d| d.moods.clone());
    let list = move || {
        PropertyList::new(
            move || fields.layout.get(),
            move || fields.defs.get(),
            move || fields.values.get(),
            PropertyEdits::new(on_layout, on_value, on_def),
        )
        .builtin(move |field| match field {
            BuiltinField::DayPlan => Some(
                textarea(
                    t!("journal.plan"),
                    t!("journal.plan_placeholder"),
                    6,
                    move || fields.plan.get(),
                    move |t| fields.plan.set(t.to_owned()),
                )
                .into_element(),
            ),
            BuiltinField::DayReview => Some(
                textarea(
                    t!("journal.review"),
                    t!("journal.review_placeholder"),
                    6,
                    move || fields.review.get(),
                    move |t| fields.review.set(t.to_owned()),
                )
                .into_element(),
            ),
            BuiltinField::DayMood => Some(mood_select(fields.mood, moods).into_element()),
            _ => None,
        })
    };
    card(
        t!("journal.form"),
        dynamic(move || {
            if loaded.get() {
                untracked(|| property_list(list()).into_element())
            } else {
                untracked(|| {
                    text(t!("common.loading")).text_sm().text_color(move || theme().muted_foreground).into_element()
                })
            }
        }),
    )
}

/// The mood of the day: none, or one of the emotion options.
fn mood_select(mood: Signal<String>, moods: impl Fn() -> Vec<(String, String)> + 'static) -> impl IntoElement {
    select_value(
        t!("journal.mood"),
        move || {
            let mut choices = vec![Choice::new("", t!("journal.not_chosen"))];
            let known = moods();
            let current = mood.get_untracked();
            // A mood whose option was removed since stays readable.
            if !current.is_empty() && known.iter().all(|(key, _)| *key != current) {
                choices.push(Choice::new(current.clone(), current));
            }
            choices.extend(known.into_iter().map(|(key, label)| Choice::new(key, label)));
            choices
        },
        move || SharedString::from(mood.get()),
        move |v| mood.set(v.to_string()),
    )
}

/// The day's trades with their result and the rules they broke.
fn trades_card(data: Reading<DayData>) -> impl IntoElement {
    let currency = move || data.value().map_or_default(|d| d.currency.clone());
    let net = move || data.value().and_then(|d| d.closed_result());
    let count = move || data.value().map_or(0, |d| d.trades.len());
    card(
        t!("journal.trades"),
        view()
            .gap_3()
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_end()
                    .gap_3()
                    .child(
                        pnl_text(move || match net() {
                            None => "—".to_owned(),
                            Some((r, Unit::R)) => format::r_text(Some(r)),
                            Some((money, Unit::Money)) => format::money(money, Sign::Always, &currency()),
                        })
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        text(move || {
                            let wins = data.value().map_or(0, |d| d.trades.iter().filter(|t| t.won()).count());
                            plural!(count(), "journal.trades_won", n = count(), wins = wins)
                        })
                        .text_sm()
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(dynamic(move || {
                let Some(read) = data.value() else {
                    return text(t!("common.loading"))
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                        .into_element();
                };
                untracked(|| {
                    if read.trades.is_empty() {
                        return empty_state(t!("journal.no_trades"), t!("journal.no_trades_hint")).into_element();
                    }
                    let column = MoneyColumn::from(read.has_money_column());
                    view()
                        .children(read.trades.iter().map(move |trade| trade_row(trade, column)))
                        .children(
                            read.day_violations.iter().map(|line| {
                                text(t!("journal.violation", line = line)).pt_2().text_xs().text_color(loss)
                            }),
                        )
                        .into_element()
                })
            })),
    )
}

/// One trade of the day: its time, symbol, side, and its R and (when the day has money) its money.
fn trade_row(trade: &DayTrade, column: MoneyColumn) -> impl IntoElement + use<> {
    let key = trade.key.clone();
    let money = trade.money.then(|| format::money(trade.net, Sign::Always, &trade.currency));
    let (r, money) = format::result_cells(Position::from(trade.closed), money, trade.r, column);
    view()
        .py_2()
        .gap_1()
        .border_t_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    figure_text({
                        let time = trade.time.clone();
                        move || time.clone()
                    })
                    .text_xs()
                    .text_color(move || theme().muted_foreground),
                )
                .child(action(trade.symbol.clone(), Variant::Ghost, move || {
                    let key = key.clone();
                    nav::leave(move || nav::show_trade(key));
                }))
                .child(chip(trade.side.label(), if trade.side == Side::Long { Tone::Profit } else { Tone::Loss }))
                .child(view().flex_1())
                // With a money column the R is the secondary figure; alone it is the result.
                .child(if money.is_some() {
                    pnl_text(move || r.clone()).text_xs()
                } else {
                    pnl_text(move || r.clone()).text_sm().font_weight(FontWeight::SEMIBOLD)
                })
                .children(
                    money.map(|money| pnl_text(move || money.clone()).text_sm().font_weight(FontWeight::SEMIBOLD)),
                ),
        )
        .child(
            trade.violation.clone().map(|line| text(t!("journal.violation", line = line)).text_xs().text_color(loss)),
        )
}

/// The checklist before an entry, with how many of the day's trades confirmed each item.
fn checklist_card(data: Reading<DayData>) -> impl IntoElement {
    card(
        t!("journal.checklist"),
        view().gap_2().child(dynamic(move || {
            let Some(read) = data.value() else {
                return text(t!("common.loading"))
                    .text_sm()
                    .text_color(move || theme().muted_foreground)
                    .into_element();
            };
            untracked(|| {
                if read.checklist.is_empty() {
                    return text(t!("journal.checklist_empty"))
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                        .into_element();
                }
                let total = read.trades.len();
                view()
                    .gap_2()
                    .children(read.checklist.iter().map(|(item, confirmed)| {
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(text(item.text.clone()).text_sm().flex_1().min_w(px(0.0)))
                            .child(
                                figure_text({
                                    let line = if total == 0 {
                                        "—".to_owned()
                                    } else {
                                        plural!(total, "journal.checklist_count", confirmed = confirmed, total = total)
                                    };
                                    move || line.clone()
                                })
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                            )
                    }))
                    .into_element()
            })
        })),
    )
}

#[cfg(test)]
mod tests {
    use tradelens_core::{DealBatch, DealEntry, DealKind, Rules, model::AccountInfo, time::parse_mt5_time};

    use super::*;

    fn date(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("fixture days parse")
    }

    #[test]
    fn the_week_runs_monday_to_sunday() {
        let week = week_of(date("2026-11-20"));
        assert_eq!(week.first().copied(), Some(date("2026-11-16")));
        assert_eq!(week.last().copied(), Some(date("2026-11-22")));
        assert_eq!(week.len(), 7);
        crate::i18n::with_text(crate::i18n::Lang::Vi, || {
            assert_eq!(format::weekday_short(date("2026-11-20").weekday()), "T6");
            assert_eq!(format::weekday_short(date("2026-11-22").weekday()), "CN");
            assert_eq!(day_title(date("2026-11-20")), "Thứ 6, 20/11/2026");
        });
        crate::i18n::with_text(crate::i18n::Lang::En, || {
            assert_eq!(day_title(date("2026-11-20")), "Friday, 20/11/2026");
        });
    }

    fn deal(
        ticket: i64,
        position: i64,
        at: &str,
        kind: DealKind,
        entry: DealEntry,
        profit: f64,
    ) -> tradelens_core::Deal {
        tradelens_core::Deal {
            ticket,
            order: ticket,
            position_id: position,
            time_msc: parse_mt5_time(at).expect("fixture times parse"),
            symbol: "EURUSD".into(),
            kind,
            entry,
            volume: 0.1,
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

    #[test]
    fn a_day_reads_its_trades_note_checklist_and_week() {
        let mut db = Db::in_memory().expect("a memory database opens");
        let batch = DealBatch {
            account: AccountInfo {
                login: "1".into(),
                server: "S".into(),
                currency: "USD".into(),
                ..AccountInfo::default()
            },
            deals: vec![
                deal(1, 1, "2026.11.20 09:00:00", DealKind::Buy, DealEntry::In, 0.0),
                deal(2, 1, "2026.11.20 10:00:00", DealKind::Sell, DealEntry::Out, -60.0),
                deal(3, 2, "2026.11.20 11:00:00", DealKind::Buy, DealEntry::In, 0.0),
                deal(4, 2, "2026.11.20 12:00:00", DealKind::Sell, DealEntry::Out, 25.0),
                deal(5, 3, "2026.11.19 11:00:00", DealKind::Buy, DealEntry::In, 0.0),
                deal(6, 3, "2026.11.19 12:00:00", DealKind::Sell, DealEntry::Out, 10.0),
            ],
            positions: Vec::new(),
        };
        db.upsert_batch(&batch, "test").expect("stored");
        let account = db.accounts().expect("accounts").remove(0);
        db.save_rules(account.id, &Rules { max_daily_trades: Some(1), ..Rules::default() }).expect("rules");
        db.save_checklist(None, &[ChecklistItem { id: 0, text: "Có vùng cản rõ".into() }]).expect("checklist");
        let confirmed = db.checklist(None).expect("read").remove(0).id;
        let first = TradeKey { account_id: account.id, position_id: 1, segment: 0 };
        db.save_journal(&first, &tradelens_core::JournalEntry { checklist: vec![confirmed], ..Default::default() })
            .expect("journal");
        db.save_day_note(0, date("2026-11-20"), &DayNote { plan: "Chờ tin".into(), ..DayNote::default() })
            .expect("note");

        let read = load(&db, None, date("2026-11-20")).expect("loads");
        assert_eq!(read.account, 0);
        assert_eq!(read.note.plan, "Chờ tin");
        assert_eq!(read.trades.len(), 2);
        assert!((read.closed_result().expect("two closed trades").0 + 35.0).abs() < 1e-9);
        assert_eq!(read.currency, "USD");
        assert_eq!(read.checklist.len(), 1);
        assert_eq!(read.checklist[0].1, 1, "one of the two trades confirmed the item");
        assert_eq!(read.day_violations.len(), 1, "two trades against a limit of one");
        assert_eq!(read.week.len(), 7);
        let friday = read.week.iter().find(|w| w.day == date("2026-11-20")).expect("the day is in its week");
        assert!(friday.written);
        assert!((friday.net.expect("a result") + 35.0).abs() < 1e-9);
        let thursday = read.week.iter().find(|w| w.day == date("2026-11-19")).expect("thursday");
        assert!(!thursday.written);
        assert!((thursday.net.expect("a result") - 10.0).abs() < 1e-9);
        assert!(!read.moods.is_empty(), "the mood options come from the emotion catalog");
    }

    #[test]
    fn another_day_has_no_trades() {
        let db = Db::in_memory().expect("a memory database opens");
        let read = load(&db, None, date("2026-11-21")).expect("loads");
        assert!(read.trades.is_empty() && read.checklist.is_empty());
        assert_eq!(read.note, DayNote::default());
        assert_eq!(read.closed_result(), None, "a day with no closed trade has no result, not a result of zero");
    }
}
