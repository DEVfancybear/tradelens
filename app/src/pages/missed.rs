//! Lệnh bỏ lỡ (missed trades): the setup was right but the trader did not enter, and the R missed.
//! Design: `docs/design/screens/missed-trades.html`: figures, the latest missed trades, the
//! totals by reason, and the form that records one (or edits the one picked in the list).

use std::rc::Rc;

use chrono::{Local, NaiveDateTime};
use nsh_base::theme;
use nsh_core::prelude::*;
use tradelens_core::{
    Side,
    attachments::Attachment,
    catalog::{CatalogItem, CatalogKind, CustomValues},
    missed::{self, MissedSummary, MissedTrade},
    time::{naive, to_ms},
};

use super::{catalog_tags::catalog_tags, leaving};
use crate::i18n::plural;
use crate::{
    format, nav,
    store::{Reading, query, store, writer},
    ui::{
        chips::{Tone, chip, pnl_text},
        controls::{
            Choice, Variant, action, action_icon, action_icon_when, confirm_then, icon_action, root_owner, segmented,
            select_field, text_field_ref, textarea,
        },
        date_picker::{DatePick, date_pick, date_trigger},
        forms::{NumberRange, number_field},
        gallery::gallery,
        icons::Icon,
        list_item::{Column, mini_table},
        parts::{card, empty_state, error_line, page_with, stat_tile_button},
    },
};

/// The missed trades a figure tile stands for, which pressing it lists in the table.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Behind {
    /// Every missed trade, not only the latest [`LISTED`].
    All,
    /// The misses the rules did not block that would have won: what "R bỏ lỡ" adds up.
    WouldHaveWon,
    /// The misses the rules blocked: "Bỏ lỡ đúng".
    Blocked,
    /// The misses the rules did not block with this reason key (empty: none recorded).
    Reason(String),
}

impl Behind {
    fn holds(&self, missed: &MissedTrade) -> bool {
        let blocked = missed.reason.as_deref() == Some(BLOCKED_REASON);
        match self {
            Self::All => true,
            Self::WouldHaveWon => !blocked && missed.would_be_r().is_some_and(|r| r > 0.0),
            Self::Blocked => blocked,
            Self::Reason(key) => !blocked && missed.reason.as_deref().unwrap_or_default() == key,
        }
    }
}

/// What the table lists after a tile was pressed, with what the chip over it says.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Narrowed {
    behind: Behind,
    title: String,
}

/// The reason whose trades the discipline rules blocked: a miss that was right, not lost chances.
const BLOCKED_REASON: &str = "limit_reached";

/// How many of the latest missed trades the table lists.
const LISTED: usize = 25;

/// Widths of the latest missed trades' columns, in points: the time (the narrowest it gets, room for
/// `22/05 04:15` as a button), the symbol, the side, the setup, the reason, the R if entered, the pictures.
const COLUMN_WIDTHS: [f32; 7] = [100.0, 80.0, 56.0, 96.0, 96.0, 80.0, 56.0];

/// The narrowest the column of the two tables gets, in points: the latest missed trades' seven
/// columns (`COLUMN_WIDTHS`, 12 apart, 8 in from each side) inside the card's 20 of padding. At 1440
/// px the form still sits beside the tables, as in the design.
const TABLES_MIN_WIDTH: f32 = 692.0;

/// The `seen_at` format typed in the form.
const SEEN_FORMAT: &str = "%d/%m/%Y %H:%M";

/// The missed trade the form edits (`None`: a new one). The search sets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Picked(Option<i64>);

/// Shows the missed trade `id` in the form the next time the page is on screen (or at once).
pub(super) fn select(id: i64) {
    global::<Picked>().set(Picked(Some(id)));
}

const SIDES: [Side; 2] = [Side::Long, Side::Short];

/// How long the form stays marked as new after "Ghi lệnh bỏ lỡ".
const FRESH_FOR: std::time::Duration = std::time::Duration::from_millis(1500);

pub(crate) fn missed() -> impl IntoElement {
    let list = query(|db, account| db.missed_trades(0, i64::MAX).map(|all| visible(all, account)));
    let reasons = query(|db, _| db.catalog(CatalogKind::MissedReason));
    // `Never`: pressing "Ghi lệnh bỏ lỡ" starts a clean form even when one was already blank.
    let editing = signal_with(None::<MissedTrade>, SignalEquals::Never);
    // The symbol field of the form shown, which "Ghi lệnh bỏ lỡ" gives the keyboard to.
    let symbol_field = element_ref();
    // On for a moment after "Ghi lệnh bỏ lỡ": the form shows it is a new one (a blank form built
    // again looks the same, and the trader read the press as doing nothing).
    let fresh = signal(false);
    // How many times "Ghi lệnh bỏ lỡ" was pressed: only the last press's timer ends the mark, so a
    // second press within `FRESH_FOR` keeps it for its full time.
    let presses = signal(0_u32);
    // The tile last pressed: the table lists only the missed trades behind it.
    let narrowed = signal(None::<Narrowed>);
    // In a narrow window the form sits under the tables, out of sight: its first field is brought into
    // sight. The field, not the whole form: the form is taller than the window, and revealing it
    // scrolled the page away from the tiles even when the form already showed.
    let reveal_form = move || symbol_field.reveal(RevealOptions::default().vertical(ScrollAlignment::Nearest));
    // The page's owner: the scroll a row's press starts outlives the row, which a re-read can rebuild
    // (lesson 1.2).
    let owner = Owner::current();
    // Opens a missed trade in the form and scrolls the form into sight once it is drawn: the trader
    // read a press on a row whose form opened below the window as doing nothing.
    let pick = move |trade: MissedTrade| {
        // The form on screen may hold something typed: it is asked about first.
        nav::leave(move || {
            editing.set(Some(trade));
            owner.run(|| {
                spawn(async move {
                    next_frame().await;
                    reveal_form();
                });
            });
        });
    };
    let picked = global::<Picked>();
    effect(move || {
        let Some(id) = picked.get().0 else { return };
        let Some(all) = list.value() else { return };
        if let Some(found) = all.iter().find(|m| m.id == id) {
            pick(found.clone());
        }
        untracked(|| picked.set(Picked(None)));
    });
    page_with(
        t!("missed.title"),
        t!("missed.summary"),
        action_icon(Icon::Plus, t!("missed.record"), Variant::Primary, move || {
            nav::leave(move || {
                editing.set(None);
                // A tile's filter would hide the trade about to be recorded.
                narrowed.set(None);
                fresh.set(true);
                let press = presses.get_untracked().wrapping_add(1);
                presses.set(press);
                // The blank form is drawn in the next frame: its field takes the focus then, so the trader
                // can type at once; the form stays marked as new for a moment.
                owner.run(|| {
                    spawn(async move {
                        next_frame().await;
                        reveal_form();
                        symbol_field.focus();
                        timer(FRESH_FOR).await;
                        if presses.get_untracked() == press {
                            fresh.set(false);
                        }
                    });
                });
            });
        }),
        view()
            .gap_6()
            .child(stats_row(list, reasons, narrowed))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_start()
                    .gap_6()
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(TABLES_MIN_WIDTH))
                            .gap_6()
                            .child(latest_card(list, reasons, pick, narrowed))
                            .child(reasons_card(list, reasons)),
                    )
                    .child(view().w(px(400.0)).child(dynamic(move || {
                        let draft = editing.get();
                        untracked(|| form(draft, editing, reasons, symbol_field, fresh, narrowed).into_element())
                    }))),
            )
            .child(dynamic(move || list.error().map(error_line))),
    )
}

// --- what the lists show ------------------------------------------------------------------

/// The missed trades of the chosen account (all of them for no account), newest first. A trade
/// with no account belongs to every view.
fn visible(all: Vec<MissedTrade>, account: Option<i64>) -> Vec<MissedTrade> {
    all.into_iter().filter(|m| account.is_none_or(|a| m.account_id.is_none_or(|own| own == a))).collect()
}

/// The missed trades split into the ones that cost a chance and the ones the rules blocked.
fn split_blocked(list: &[MissedTrade]) -> (Vec<MissedTrade>, usize) {
    let (blocked, open): (Vec<&MissedTrade>, Vec<&MissedTrade>) =
        list.iter().partition(|m| m.reason.as_deref() == Some(BLOCKED_REASON));
    (open.into_iter().cloned().collect(), blocked.len())
}

/// The label of a reason key; a key the catalog lost reads as itself, none as "Chưa ghi lý do".
fn reason_label(catalog: &[CatalogItem], key: &str) -> String {
    if key.is_empty() {
        return t!("missed.no_reason");
    }
    catalog.iter().find(|item| item.key == key).map_or_else(|| key.to_owned(), |item| item.label.clone())
}

/// A time of the form: `21/11/2026 09:42`.
fn format_seen(ms: i64) -> String {
    naive(ms).format(SEEN_FORMAT).to_string()
}

/// A time typed in the form, as milliseconds (the wall clock read as UTC).
fn parse_seen(typed: &str) -> Option<i64> {
    NaiveDateTime::parse_from_str(typed.trim(), SEEN_FORMAT).ok().map(to_ms)
}

/// `21/11 09:42` for the table.
fn short_seen(ms: i64) -> String {
    format::short_stamp(naive(ms))
}

fn stats_row(
    list: Reading<Vec<MissedTrade>>,
    reasons: Reading<Vec<CatalogItem>>,
    narrowed: Signal<Option<Narrowed>>,
) -> impl IntoElement {
    let summary = move || {
        let all = list.value().map_or_else(Vec::new, |l| l.to_vec());
        let (open, blocked) = split_blocked(&all);
        (missed::summarise(&open), blocked, all.len())
    };
    let catalog = move || reasons.value().map_or_else(Vec::new, |c| c.to_vec());
    // The top reason's key, which its tile lists; `None` while nothing was recorded.
    let top_key = move || summary().0.by_reason.first().map(|(key, ..)| key.clone());
    let pressable = move |behind: Behind| move || list.value().is_some_and(|all| all.iter().any(|m| behind.holds(m)));
    let narrow = move |behind: Behind, title: String| narrowed.set(Some(Narrowed { behind, title }));
    view()
        .flex_row()
        .flex_wrap()
        .gap_3()
        .child(stat_tile_button(
            t!("missed.title"),
            t!("missed.title"),
            move || (summary().2.to_string(), Tone::Neutral),
            || t!("missed.tile.all_time"),
            pressable(Behind::All),
            move || narrow(Behind::All, t!("missed.behind.all")),
        ))
        .child(stat_tile_button(
            t!("missed.tile.r_missed"),
            t!("missed.tile.r_missed"),
            move || {
                let r = summary().0.r_missed;
                (format::r_text(Some(r)), if r > 0.0 { Tone::Profit } else { Tone::Neutral })
            },
            move || {
                let (s, ..) = summary();
                t!("missed.tile.avoided", r = format!("{:.1}", s.r_avoided))
            },
            pressable(Behind::WouldHaveWon),
            move || narrow(Behind::WouldHaveWon, t!("missed.behind.would_have_won")),
        ))
        .child(stat_tile_button(
            t!("missed.tile.correct"),
            t!("missed.tile.correct"),
            move || (summary().1.to_string(), Tone::Neutral),
            || t!("missed.tile.blocked"),
            pressable(Behind::Blocked),
            move || narrow(Behind::Blocked, t!("missed.behind.blocked")),
        ))
        .child(stat_tile_button(
            t!("missed.tile.top_reason"),
            t!("missed.tile.top_reason"),
            move || (top_reason(&summary().0, &catalog()).0, Tone::Neutral),
            move || {
                let (s, _, all) = summary();
                plural!(all, "missed.tile.times", n = top_reason(&s, &catalog()).1, all = all)
            },
            move || top_key().is_some(),
            move || {
                if let Some(key) = untracked(top_key) {
                    let title = t!("missed.behind.reason", reason = reason_label(&untracked(catalog), &key));
                    narrow(Behind::Reason(key), title);
                }
            },
        ))
}

/// The most frequent reason's label and count; a dash when nothing was recorded.
fn top_reason(summary: &MissedSummary, catalog: &[CatalogItem]) -> (String, usize) {
    summary.by_reason.first().map_or_else(|| ("—".to_owned(), 0), |(key, n, _)| (reason_label(catalog, key), *n))
}

/// The missed trades a tile opened: said, and dropped with its ✕.
fn narrowed_chip(narrowed: Signal<Option<Narrowed>>) -> impl IntoElement {
    dynamic(move || {
        let title = narrowed.with(|n| n.as_ref().map(|n| n.title.clone()));
        untracked(|| {
            title.map(|title| {
                view()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(chip(t!("trades.focus.showing", title = title), Tone::Neutral))
                    .child(icon_action(Icon::Close, t!("missed.behind.clear"), Variant::Ghost, move || {
                        narrowed.set(None);
                    }))
            })
        })
    })
}

fn latest_card(
    list: Reading<Vec<MissedTrade>>,
    reasons: Reading<Vec<CatalogItem>>,
    pick: impl Fn(MissedTrade) + Copy + 'static,
    narrowed: Signal<Option<Narrowed>>,
) -> impl IntoElement {
    let store = store();
    // The latest LISTED missed trades, or every one behind the tile pressed.
    let shown = move || {
        let all = list.value().map_or_else(Vec::new, |l| l.to_vec());
        narrowed.with(|n| match n {
            Some(n) => all.into_iter().filter(|m| n.behind.holds(m)).collect(),
            None => all.into_iter().take(LISTED).collect::<Vec<_>>(),
        })
    };
    // What the table shows, as a memo: the list, the catalog and the snapshot announce every re-read
    // of the database, and building the table again for nothing lost presses on its rows (lesson 2).
    let table = computed(move || {
        let catalog = reasons.value().map_or_else(Vec::new, |c| c.to_vec());
        let playbooks: Vec<(i64, String)> = store.snapshot().playbooks.iter().map(|p| (p.id, p.name.clone())).collect();
        (shown(), catalog, playbooks)
    });
    view()
        .p_5()
        .gap_4()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            text(move || {
                let total = list.value().map_or(0, |l| l.len());
                if narrowed.with(Option::is_some) {
                    // A tile's filter: how many of them the table lists.
                    plural!(total, "missed.narrowed_count", n = table.with(|(rows, ..)| rows.len()), total = total)
                } else {
                    t!("missed.latest", shown = total.min(LISTED), total = total)
                }
            })
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD),
        )
        .child(narrowed_chip(narrowed))
        .child(dynamic(move || {
            let (all, catalog, playbooks) = table.get();
            untracked(|| {
                if all.is_empty() {
                    return empty_state(t!("missed.empty"), t!("missed.empty_hint")).into_element();
                }
                let [time, symbol, side, setup, reason, if_entered, images] = COLUMN_WIDTHS;
                mini_table(
                    vec![
                        Column::start(t!("missed.column.time")).width(time),
                        Column::start("Symbol").width(symbol),
                        Column::start(t!("missed.column.side")).width(side),
                        Column::start("Setup").width(setup),
                        Column::start(t!("missed.column.reason")).width(reason),
                        Column::end(t!("missed.column.if_entered")).width(if_entered),
                        Column::end(t!("missed.column.images")).width(images),
                    ],
                    all.iter()
                        .map(|m| {
                            let setup = m
                                .playbook_id
                                .and_then(|id| playbooks.iter().find(|(own, _)| *own == id))
                                .map_or_else(|| t!("missed.no_playbook"), |(_, name)| name.clone());
                            let reason = m.reason.as_deref().map(|key| reason_label(&catalog, key));
                            let r = format::r_text(m.would_be_r());
                            let blocked = m.reason.as_deref() == Some(BLOCKED_REASON);
                            let row = m.clone();
                            vec![
                                action(short_seen(m.seen_at), Variant::Ghost, move || pick(row.clone())).into_element(),
                                text(m.symbol.clone()).text_sm().into_element(),
                                chip(m.side.label(), if m.side == Side::Long { Tone::Profit } else { Tone::Loss })
                                    .into_element(),
                                // Shrinks to an ellipsis in its column (NSH items do not shrink by default).
                                text(setup).text_sm().number_of_lines(1).flex_shrink(1.0).min_w(px(0.0)).into_element(),
                                reason.map_or_else(
                                    || text("—").text_sm().into_element(),
                                    |label| {
                                        chip(label, if blocked { Tone::Primary } else { Tone::Neutral }).into_element()
                                    },
                                ),
                                pnl_text(move || r.clone()).into_element(),
                                text(match m.screenshots.len() {
                                    0 => "—".to_owned(),
                                    1 => t!("missed.images_one"),
                                    n => t!("missed.images_many", n = n),
                                })
                                .text_sm()
                                .into_element(),
                            ]
                        })
                        .collect(),
                )
                .into_element()
            })
        }))
        .child(text(t!("missed.note")).text_xs().text_color(move || theme().muted_foreground))
}

/// "Theo lý do": how often each reason came up and the R it left on the table.
fn reasons_card(list: Reading<Vec<MissedTrade>>, reasons: Reading<Vec<CatalogItem>>) -> impl IntoElement {
    card(
        t!("missed.by_reason"),
        dynamic(move || {
            let all = list.value().map_or_else(Vec::new, |l| l.to_vec());
            let catalog = reasons.value().map_or_else(Vec::new, |c| c.to_vec());
            untracked(|| {
                let summary = missed::summarise(&all);
                if summary.by_reason.is_empty() {
                    return text(t!("missed.no_data"))
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                        .into_element();
                }
                mini_table(
                    vec![
                        Column::start(t!("missed.reason")),
                        Column::end(t!("missed.column.times")),
                        Column::end(t!("missed.tile.r_missed")),
                    ],
                    summary
                        .by_reason
                        .iter()
                        .map(|(key, count, r)| {
                            let r = format::r_text(Some(*r));
                            vec![
                                text(reason_label(&catalog, key)).text_sm().into_element(),
                                text(count.to_string()).text_sm().into_element(),
                                pnl_text(move || r.clone()).into_element(),
                            ]
                        })
                        .collect(),
                )
                .into_element()
            })
        }),
    )
}

// --- the form -------------------------------------------------------------------------------

/// A label over a control.
fn labelled(label: impl Into<SharedString>, control: impl IntoElement) -> impl IntoElement {
    view().gap_1().child(text(label.into()).text_xs().text_color(move || theme().muted_foreground)).child(control)
}

/// A missed trade with nothing filled in, seen now.
fn blank() -> MissedTrade {
    MissedTrade {
        id: 0,
        account_id: None,
        symbol: String::new(),
        side: Side::Long,
        seen_at: to_ms(Local::now().naive_local()),
        playbook_id: None,
        setup_grade: None,
        reason: None,
        entry: None,
        stop_loss: None,
        take_profit: None,
        outcome_price: None,
        notes: String::new(),
        screenshots: Vec::new(),
        custom: CustomValues::new(),
    }
}

/// What the form edits, one signal per field: typing in one redraws no other.
#[derive(Clone, Copy)]
struct Fields {
    symbol: Signal<String>,
    side: Signal<Side>,
    seen: Signal<String>,
    entry: Signal<Option<f64>>,
    stop: Signal<Option<f64>>,
    target: Signal<Option<f64>>,
    outcome: Signal<Option<f64>>,
    playbook: Signal<Option<i64>>,
    reason: Signal<Option<String>>,
    notes: Signal<String>,
    shots: Signal<Vec<Attachment>>,
}

/// What the fields hold as typed, to know whether they were touched.
#[derive(Debug, Clone, PartialEq)]
struct Typed {
    texts: [String; 3],
    side: Side,
    prices: [Option<f64>; 4],
    playbook: Option<i64>,
    reason: Option<String>,
    shots: Vec<Attachment>,
}

impl Fields {
    /// What the fields hold now (nothing subscribes).
    fn typed(&self) -> Typed {
        Typed {
            texts: [self.symbol, self.seen, self.notes].map(|field| field.get_untracked()),
            side: self.side.get_untracked(),
            prices: [self.entry, self.stop, self.target, self.outcome].map(|field| field.get_untracked()),
            playbook: self.playbook.get_untracked(),
            reason: self.reason.get_untracked(),
            shots: self.shots.get_untracked(),
        }
    }

    fn of(base: &MissedTrade) -> Self {
        Self {
            symbol: signal(base.symbol.clone()),
            side: signal(base.side),
            seen: signal(format_seen(base.seen_at)),
            entry: signal(base.entry),
            stop: signal(base.stop_loss),
            target: signal(base.take_profit),
            outcome: signal(base.outcome_price),
            playbook: signal(base.playbook_id),
            reason: signal(base.reason.clone()),
            notes: signal(base.notes.clone()),
            shots: signal(base.screenshots.clone()),
        }
    }

    /// The fields laid over `base`, kept for `account` when the trade has none; why not (in
    /// the app's language) when the symbol is empty or the time is not one.
    fn collect(&self, base: &MissedTrade, account: Option<i64>) -> Result<MissedTrade, String> {
        let symbol = self.symbol.get_untracked();
        if symbol.trim().is_empty() {
            return Err(t!("missed.error.symbol"));
        }
        let Some(seen_at) = parse_seen(&self.seen.get_untracked()) else {
            return Err(t!("missed.error.time"));
        };
        Ok(MissedTrade {
            symbol: symbol.trim().to_uppercase(),
            side: self.side.get_untracked(),
            seen_at,
            playbook_id: self.playbook.get_untracked(),
            reason: self.reason.get_untracked(),
            entry: self.entry.get_untracked(),
            stop_loss: self.stop.get_untracked(),
            take_profit: self.target.get_untracked(),
            outcome_price: self.outcome.get_untracked(),
            notes: self.notes.get_untracked().trim().to_owned(),
            screenshots: self.shots.get_untracked(),
            account_id: base.account_id.or(account),
            ..base.clone()
        })
    }
}

/// The form of a missed trade: blank for `None`, else the one being edited. `symbol_field` is pointed
/// at its symbol input.
fn form(
    draft: Option<MissedTrade>,
    editing: Signal<Option<MissedTrade>>,
    reasons: Reading<Vec<CatalogItem>>,
    symbol_field: ElementRef,
    fresh: Signal<bool>,
    narrowed: Signal<Option<Narrowed>>,
) -> impl IntoElement {
    let store = store();
    let write = writer();
    let base = Rc::new(draft.unwrap_or_else(blank));
    let id = base.id;
    let fields = Fields::of(&base);
    let untouched = fields.typed();
    leaving::ask_when(move || fields.typed() != untouched);
    let error = signal(None::<String>);
    let busy = signal(false);
    let save = move || {
        let trade = match fields.collect(&base, store.accounts.get_untracked().id()) {
            Ok(trade) => trade,
            Err(message) => return error.set(Some(message)),
        };
        error.set(None);
        busy.set(true);
        write.run(
            move |db| db.save_missed_trade(&trade),
            move |result| {
                busy.set(false);
                match result {
                    Ok(_) => {
                        editing.set(None);
                        // The trade just saved shows in the table even if a tile's filter would hide it.
                        narrowed.set(None);
                    }
                    Err(message) => error.set(Some(message)),
                }
            },
        );
    };
    // The question is the root's task: this form is built again when the data is read again.
    let asker = root_owner();
    let remove = move || {
        confirm_then(
            asker,
            t!("missed.delete.title"),
            t!("missed.delete.said"),
            t!("missed.delete.confirm"),
            move || {
                write.run(
                    move |db| db.delete_missed_trade(id),
                    move |result| match result {
                        Ok(()) => editing.set(None),
                        Err(message) => error.set(Some(message)),
                    },
                );
            },
        );
    };
    view()
        .p_5()
        .gap_4()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || if fresh.get() { theme().primary } else { theme().border })
        .bg(move || theme().card)
        .child(form_title(id, fresh))
        .child(trade_fields(fields, symbol_field))
        .child(reason_field(fields.reason, reasons))
        .child(labelled(
            t!("missed.notes"),
            textarea(
                t!("missed.notes"),
                t!("missed.notes_placeholder"),
                3,
                move || fields.notes.get(),
                move |typed| {
                    fields.notes.set(typed.to_owned());
                },
            ),
        ))
        .child(gallery(
            t!("missed.shots"),
            move || fields.shots.get(),
            move |list: Vec<Attachment>| fields.shots.set(list),
        ))
        .child(dynamic(move || error.get().map(error_line)))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    view().flex_row().when(id != 0, |v| v.child(action(t!("common.delete"), Variant::Ghost, remove))),
                )
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .child(action(t!("common.cancel"), Variant::Ghost, move || editing.set(None)))
                        .child(action_icon_when(
                            Icon::Check,
                            t!("common.save"),
                            Variant::Primary,
                            move || !busy.get(),
                            save,
                        )),
                ),
        )
}

/// The form's title, and the mark that says it was just made blank.
fn form_title(id: i64, fresh: Signal<bool>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            text(if id == 0 { t!("missed.record") } else { t!("missed.edit") })
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || if fresh.get() { t!("missed.fresh") } else { String::new() })
                .text_xs()
                .text_color(move || theme().primary),
        )
}

/// Symbol, side, time, the prices and the playbook.
fn trade_fields(fields: Fields, symbol_field: ElementRef) -> impl IntoElement {
    let store = store();
    let Fields { symbol, side, seen, entry, stop, target, outcome, playbook, .. } = fields;
    let symbol_input = text_field_ref(
        "Symbol",
        "XAUUSD",
        move || symbol.get(),
        move |typed| symbol.set(typed.to_owned()),
        &symbol_field,
    );
    view()
        .gap_4()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .child(view().flex_1().min_w(px(140.0)).child(labelled("Symbol", symbol_input)))
                .child(labelled(
                    t!("missed.column.side"),
                    segmented(
                        t!("missed.column.side"),
                        &SIDES,
                        Side::label,
                        move || side.get(),
                        move |next| side.set(next),
                    ),
                )),
        )
        .child(labelled(t!("missed.column.time"), {
            let chosen = move || parse_seen(&seen.get()).map(tradelens_core::time::naive);
            date_pick(
                DatePick::moment(
                    t!("missed.column.time"),
                    chosen,
                    || chrono::Local::now().date_naive(),
                    move |at| {
                        seen.set(at.format("%d/%m/%Y %H:%M").to_string());
                    },
                ),
                date_trigger(move || {
                    chosen().map_or_else(|| t!("missed.pick_time"), |at| at.format("%d/%m/%Y %H:%M").to_string())
                }),
            )
        }))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .child(labelled("Entry", price_field("Entry", entry)))
                .child(labelled("SL", price_field("SL", stop)))
                .child(labelled("TP", price_field("TP", target)))
                .child(labelled(t!("missed.later_price"), price_field(t!("missed.later_price"), outcome))),
        )
        .child(labelled(
            "Playbook",
            select_field(
                "Playbook",
                move || {
                    let mut choices = vec![Choice::new("", t!("missed.no_playbook"))];
                    choices.extend(
                        store
                            .snapshot()
                            .playbooks
                            .iter()
                            .filter(|p| !p.archived)
                            .map(|p| Choice::new(p.id.to_string(), p.name.clone())),
                    );
                    choices
                },
                move || SharedString::from(playbook.get().map_or_else(String::new, |id| id.to_string())),
                move |value| playbook.set(value.parse().ok()),
            ),
        ))
}

/// The reason for not entering: one of the trader's reasons, or a new one typed here.
fn reason_field(reason: Signal<Option<String>>, reasons: Reading<Vec<CatalogItem>>) -> impl IntoElement {
    labelled(
        t!("missed.column.reason"),
        catalog_tags(
            CatalogKind::MissedReason,
            t!("missed.reason"),
            t!("missed.reason_placeholder"),
            move || reasons.value().map_or_default(|all| all.to_vec()),
            move || reason.get().into_iter().collect(),
            move |key, _, on| reason.set(on.then(|| key.to_owned())),
        ),
    )
}

/// A price: a number field with no unit.
fn price_field(label: impl Into<SharedString>, value: Signal<Option<f64>>) -> impl IntoElement {
    number_field(label, None, NumberRange::any().stepping(0.01), move || value.get(), move |next| value.set(next))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trade(reason: Option<&str>, account: Option<i64>, out: f64) -> MissedTrade {
        MissedTrade {
            id: 0,
            account_id: account,
            symbol: "XAUUSD".into(),
            side: Side::Long,
            seen_at: 0,
            playbook_id: None,
            setup_grade: None,
            reason: reason.map(str::to_owned),
            entry: Some(100.0),
            stop_loss: Some(99.0),
            take_profit: None,
            outcome_price: Some(out),
            notes: String::new(),
            screenshots: Vec::new(),
            custom: CustomValues::new(),
        }
    }

    #[test]
    fn the_form_time_round_trips() {
        let ms = parse_seen(" 21/11/2026 09:42 ").expect("a valid time");
        assert_eq!(format_seen(ms), "21/11/2026 09:42");
        assert_eq!(short_seen(ms), "21/11 09:42");
        assert_eq!(parse_seen("2026-11-21"), None);
        assert_eq!(parse_seen("31/02/2026 10:00"), None, "no such day");
    }

    #[test]
    fn trades_the_rules_blocked_do_not_count_as_lost_chances() {
        let list =
            [trade(Some("fear"), None, 103.0), trade(Some(BLOCKED_REASON), None, 105.0), trade(None, None, 98.0)];
        let (open, blocked) = split_blocked(&list);
        assert_eq!(blocked, 1);
        assert_eq!(open.len(), 2);
        let summary = missed::summarise(&open);
        assert!((summary.r_missed - 3.0).abs() < 1e-9, "{}", summary.r_missed);
        assert!((summary.r_avoided - 2.0).abs() < 1e-9);
    }

    #[test]
    fn an_account_sees_its_own_trades_and_the_ones_with_no_account() {
        let list = vec![trade(None, Some(1), 0.0), trade(None, Some(2), 0.0), trade(None, None, 0.0)];
        assert_eq!(visible(list.clone(), None).len(), 3);
        assert_eq!(visible(list, Some(2)).len(), 2);
    }

    #[test]
    fn reasons_read_by_label_and_the_most_frequent_comes_first() {
        crate::i18n::with_text(crate::i18n::Lang::Vi, reasons_read_by_label);
        crate::i18n::with_text(crate::i18n::Lang::En, || assert_eq!(reason_label(&[], ""), "No reason recorded"));
    }

    fn reasons_read_by_label() {
        let catalog = [CatalogItem {
            id: 1,
            kind: CatalogKind::MissedReason,
            key: "fear".into(),
            label: "Sợ sau lệnh thua".into(),
            color: None,
            position: 0,
            archived: false,
        }];
        assert_eq!(reason_label(&catalog, "fear"), "Sợ sau lệnh thua");
        assert_eq!(reason_label(&catalog, "gone"), "gone");
        assert_eq!(reason_label(&catalog, ""), "Chưa ghi lý do");
        let summary = missed::summarise(&[trade(Some("fear"), None, 103.0), trade(Some("fear"), None, 101.0)]);
        assert_eq!(top_reason(&summary, &catalog), ("Sợ sau lệnh thua".to_owned(), 2));
        assert_eq!(top_reason(&MissedSummary::default(), &catalog), ("—".to_owned(), 0));
    }
}
