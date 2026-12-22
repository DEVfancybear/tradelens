//! Tổng kết & xem lại (Review): the week/month review questions, the review queue, the note templates.
//! Design: `docs/design/screens/review.html`.

use std::collections::{BTreeSet, HashMap};

use chrono::{Duration, NaiveDate};
use nsh_base::theme;
use nsh_core::prelude::*;
use tradelens_core::{
    TradeKey,
    report::Privacy,
    review::{self, Period, PeriodReview, QueueReason, ReviewTemplate},
};

use super::{
    account_picker::account_picker,
    assistant_text::text_card,
    leaving,
    share::{self, PRIVACY_CHOICES, ShareTarget, privacy_label},
};
use crate::i18n::plural;
use crate::{
    assistant::compose::About,
    format::{self, Sign},
    insight, month_report,
    nav::{self, Onward, Route},
    snapshot::Snapshot,
    store::{Reading, query, query_with, store, writer},
    trade_list::{Filter, Focus},
    ui::{
        chips::{Tone, chip, chip_width, pnl_text},
        controls::{
            Variant, action, action_icon, action_icon_when, add_field, cell_button, icon_action, rating, segmented,
            textarea,
        },
        date_picker::{DatePick, date_pick, date_trigger},
        icons::Icon,
        lines::{filled, line_list},
        list_item::{Column, mini_table},
        parts::{card, empty_state, error_line, page_with, save_status, stat_tile_button},
        queue::queue_row,
    },
};

const PERIODS: [Period; 2] = [Period::Week, Period::Month];

/// The narrowest the period's date trigger gets, in points: room for the longest week title
/// (`Tuần 52 · 29/12–04/01`, `Week 52 · …`) with its calendar glyph, so a month takes as much room.
const PERIOD_TRIGGER_WIDTH: f32 = 184.0;

/// A period to show: the search sets it; the page applies it and clears it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Jump(Option<(Period, NaiveDate)>);

/// Shows the review of the `period` starting `start` the next time the page is on screen (or at once).
pub(super) fn jump(period: Period, start: NaiveDate) {
    global::<Jump>().set(Jump(Some((period, start))));
}

fn period_label(period: Period) -> String {
    match period {
        Period::Week => t!("review.period.week"),
        Period::Month => t!("review.period.month"),
    }
}

fn template_name(period: Period) -> String {
    match period {
        Period::Week => t!("review.template.week"),
        Period::Month => t!("review.template.month"),
    }
}

/// A day of the period before the one holding `day`.
fn before(period: Period, day: NaiveDate) -> NaiveDate {
    period.bounds(day).0 - Duration::days(1)
}

/// A day of the period after the one holding `day`.
fn after(period: Period, day: NaiveDate) -> NaiveDate {
    period.bounds(day).1 + Duration::days(1)
}

pub(crate) fn review() -> impl IntoElement {
    let period = signal(Period::Week);
    let store = store();
    let anchor = signal(insight::today_now(&store.snapshot_now()));
    // While the period shown holds today, it moves with today: the first snapshot (with the
    // server's offset) may arrive after the page, and midnight passes.
    let known_today = signal(anchor.get_untracked());
    effect(move || {
        let now = insight::today_now(&store.snapshot());
        let was = known_today.get_untracked();
        if now != was {
            known_today.set(now);
            if anchor.get_untracked() == was {
                anchor.set(now);
            }
        }
    });
    let requested = global::<Jump>();
    effect(move || {
        let Some((wanted, start)) = requested.get().0 else { return };
        batch(|| {
            period.set(wanted);
            anchor.set(start);
        });
        untracked(|| requested.set(Jump(None)));
    });
    // The AI's summary on its way into the review's answers.
    let summary = signal(None::<String>);
    page_with(
        t!("review.title"),
        t!("review.summary"),
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(account_picker())
            .child(segmented(
                t!("review.period"),
                &PERIODS,
                period_label,
                move || period.get(),
                move |next| period.set(next),
            ))
            .child(period_nav(period, anchor))
            .child(share_button(period, anchor)),
        view().gap_6().child(figures_row(period, anchor)).child(
            view()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap_6()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(520.0))
                        .gap_6()
                        .child(questions_card(period, anchor, summary))
                        .child(highlights_card(period, anchor)),
                )
                .child(
                    view()
                        .w(px(400.0))
                        .gap_6()
                        .child(queue_card())
                        .child(report_card(period, anchor))
                        .child(ai_card(period, anchor, summary))
                        .child(templates_card()),
                ),
        ),
    )
}

/// The arrows and the name of the period shown.
fn period_nav(period: Signal<Period>, anchor: Signal<NaiveDate>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .child(icon_action(Icon::ChevronLeft, t!("review.previous"), Variant::Ghost, move || {
            anchor.set(before(period.get_untracked(), anchor.get_untracked()));
        }))
        // Any day of the week or month picks it: the period holding that day is shown.
        .child(date_pick(
            DatePick::day(
                t!("review.pick"),
                move || Some(anchor.get()),
                || chrono::Local::now().date_naive(),
                move |day| anchor.set(day),
            ),
            // As wide for a month as for a week: the controls before it in the header stay where they
            // are, so pressing Tuần then Tháng quickly hits the same buttons and nothing jumps.
            date_trigger(move || period.get().title(period.get().bounds(anchor.get()).0))
                .min_w(px(PERIOD_TRIGGER_WIDTH)),
        ))
        .child(icon_action(Icon::ChevronRight, t!("review.next"), Variant::Ghost, move || {
            anchor.set(after(period.get_untracked(), anchor.get_untracked()));
        }))
}

/// "Chia sẻ": the share dialog on the period shown.
fn share_button(period: Signal<Period>, anchor: Signal<NaiveDate>) -> impl IntoElement {
    action_icon(Icon::Share, t!("review.share"), Variant::Secondary, move || {
        let shown = period.get_untracked();
        share::open(ShareTarget::Period(shown, shown.bounds(anchor.get_untracked()).0));
    })
}

/// The month's PDF report: how much money it shows, and the button that saves it. Only on the month tab.
fn report_card(period: Signal<Period>, anchor: Signal<NaiveDate>) -> impl IntoElement {
    let store = store();
    let month = move || Period::Month.bounds(anchor.get()).0;
    let extras = query_with(month, |db, account, start| month_report::load_extras(db, account, *start));
    let privacy = signal(Privacy::ShowMoney);
    let failure = signal(None::<String>);
    let note = signal(None::<String>);
    let export = move || {
        let Some(extras) = extras.value() else {
            return failure.set(Some(extras.error().unwrap_or_else(|| t!("review.report.reading"))));
        };
        let start = Period::Month.bounds(anchor.get_untracked()).0;
        let report = month_report::build(&store.snapshot_now(), store.accounts.get_untracked().id(), start, &extras);
        share::export_pdf(report, privacy.get_untracked(), move |result| match result {
            Ok(line) => batch(|| {
                failure.set(None);
                note.set(Some(line));
            }),
            Err(line) => failure.set(Some(line)),
        });
    };
    dynamic(move || {
        (period.get() == Period::Month).then(|| {
            untracked(|| {
                card(
                    t!("review.report.title"),
                    view()
                        .gap_3()
                        .child(text(t!("review.report.about")).text_sm().text_color(move || theme().muted_foreground))
                        .child(segmented(
                            t!("review.report.privacy"),
                            &PRIVACY_CHOICES,
                            privacy_label,
                            move || privacy.get(),
                            move |next| privacy.set(next),
                        ))
                        .child(dynamic(move || failure.get().map(error_line)))
                        .child(dynamic(move || {
                            note.get().map(|line| text(line).text_sm().text_color(move || theme().muted_foreground))
                        }))
                        .child(view().flex_row().child(action_icon(
                            Icon::Download,
                            t!("review.report.export"),
                            Variant::Secondary,
                            export,
                        ))),
                )
                .into_element()
            })
        })
    })
}

// --- the period's figures ----------------------------------------------------------------------

/// A closed trade as the review reads it.
#[derive(Debug, Clone, PartialEq)]
struct Closed {
    key: TradeKey,
    /// `XAUUSD Buy · 18/11`.
    title: String,
    setup: String,
    /// The day it closed, on the trader's clock.
    day: NaiveDate,
    net: f64,
    /// The money is known (a trade imported in R has none).
    money: bool,
    r: Option<f64>,
    mistakes: bool,
    journalled: bool,
    followed_plan: Option<bool>,
}

impl Closed {
    /// What decides whether the trade won or lost: its money, or its R when it has no money.
    fn score(&self) -> f64 {
        if self.money { self.net } else { self.r.unwrap_or(0.0) }
    }
}

fn closed_trades(snapshot: &Snapshot) -> Vec<Closed> {
    snapshot
        .rows
        .iter()
        .filter_map(|row| {
            let closed = row.closed()?;
            let journal = snapshot.journals.get(row.key());
            Some(Closed {
                key: row.key().clone(),
                title: format!("{} {} · {}", row.trade.symbol, row.trade.side.label(), closed.format("%d/%m")),
                setup: if row.setup.is_empty() { t!("review.no_playbook") } else { row.setup.clone() },
                day: closed.date(),
                net: row.trade.net(),
                money: row.trade.money_known(),
                r: row.r,
                mistakes: journal.is_some_and(|j| !j.mistakes.is_empty()),
                journalled: row.journaled,
                followed_plan: journal.and_then(|j| j.followed_plan),
            })
        })
        .collect()
}

/// The trades that closed in the period starting at `start`.
fn within(trades: &[Closed], period: Period, start: NaiveDate) -> Vec<&Closed> {
    let (first, last) = period.bounds(start);
    trades.iter().filter(|t| t.day >= first && t.day <= last).collect()
}

/// What the tiles show of a period.
#[derive(Debug, Clone, PartialEq, Default)]
struct Figures {
    trades: usize,
    wins: usize,
    net: f64,
    total_r: f64,
    r_trades: usize,
    journalled: usize,
    /// What the trades marked with a mistake lost, in money and in R, and how many they are.
    mistake_net: f64,
    mistake_r: f64,
    mistake_trades: usize,
    /// How many of the trades have money.
    money_trades: usize,
}

impl Figures {
    /// The period has trades and none of them has money: its results are in R.
    fn in_r(&self) -> bool {
        self.trades > 0 && self.money_trades == 0
    }
}

/// What the tiles count. Each count asks the same question as the tile's [`Behind`], so a tile never
/// says one number and opens another.
fn figures(trades: &[&Closed]) -> Figures {
    let mut f = Figures { trades: trades.len(), ..Figures::default() };
    for t in trades {
        f.net += t.net;
        f.wins += usize::from(Behind::Wins.holds(t));
        f.money_trades += usize::from(t.money);
        f.journalled += usize::from(Behind::Journaled.holds(t));
        if let Some(r) = t.r {
            f.total_r += r;
            f.r_trades += 1;
        }
        if Behind::CostlyMistakes.holds(t) {
            f.mistake_net += if t.money { t.net } else { 0.0 };
            f.mistake_r += t.r.unwrap_or(0.0);
            f.mistake_trades += 1;
        }
    }
    f
}

/// Which trade a row of "Lệnh nổi bật" is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Highlight {
    Best,
    Worst,
    /// Followed the plan and lost anyway: the loss to leave alone.
    RightAndLost,
}

impl Highlight {
    fn label(self) -> String {
        match self {
            Self::Best => t!("review.highlight.best"),
            Self::Worst => t!("review.highlight.worst"),
            Self::RightAndLost => t!("review.highlight.right_and_lost"),
        }
    }

    fn tone(self) -> Tone {
        match self {
            Self::Best => Tone::Profit,
            Self::Worst => Tone::Loss,
            Self::RightAndLost => Tone::Neutral,
        }
    }
}

fn highlights<'t>(trades: &[&'t Closed]) -> Vec<(Highlight, &'t Closed)> {
    let by_net = |a: &&&Closed, b: &&&Closed| a.score().total_cmp(&b.score());
    let mut rows = Vec::new();
    let best = trades.iter().max_by(by_net).filter(|t| t.score() > 0.0);
    let worst = trades.iter().min_by(by_net).filter(|t| t.score() < 0.0);
    if let Some(t) = best {
        rows.push((Highlight::Best, *t));
    }
    if let Some(t) = worst {
        rows.push((Highlight::Worst, *t));
    }
    let right = trades
        .iter()
        .filter(|t| t.followed_plan == Some(true) && t.score() < 0.0 && worst.is_none_or(|w| w.key != t.key))
        .min_by(by_net);
    if let Some(t) = right {
        rows.push((Highlight::RightAndLost, *t));
    }
    rows
}

/// Green above zero, red below, neutral at zero.
fn tone_of(value: f64) -> Tone {
    if value > 0.0 {
        Tone::Profit
    } else if value < 0.0 {
        Tone::Loss
    } else {
        Tone::Neutral
    }
}

/// `part` of `whole` as a percentage with no decimals; a dash when there is no whole.
fn share(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "—".to_owned();
    }
    let count = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    format!("{:.0}%", 100.0 * count(part) / count(whole))
}

/// The line under the R tile: what each measured trade made on average.
fn r_note(total: f64, measured: usize) -> String {
    if measured == 0 {
        return t!("review.r_note.none");
    }
    let average = total / f64::from(u32::try_from(measured).unwrap_or(u32::MAX));
    t!("review.r_note.expectancy", r = format::r_average(Some(average)))
}

/// The trades of the period a tile stands for, which pressing it opens on the trades page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Behind {
    /// Every trade closed in the period: the net result.
    Closed,
    /// The period's trades that have an R.
    WithR,
    Wins,
    Journaled,
    /// The losing trades marked with a mistake: what "Chi phí lỗi" adds up.
    CostlyMistakes,
}

impl Behind {
    fn holds(self, trade: &Closed) -> bool {
        match self {
            Self::Closed => true,
            Self::WithR => trade.r.is_some(),
            Self::Wins => trade.score() > 0.0,
            Self::Journaled => trade.journalled,
            Self::CostlyMistakes => trade.mistakes && trade.score() < 0.0,
        }
    }

    /// How many trades stand behind the tile, from the figures it shows.
    fn count(self, figures: &Figures) -> usize {
        match self {
            Self::Closed => figures.trades,
            Self::WithR => figures.r_trades,
            Self::Wins => figures.wins,
            Self::Journaled => figures.journalled,
            Self::CostlyMistakes => figures.mistake_trades,
        }
    }

    /// What the trades page says it shows, with the period's title.
    fn title(self, period: &str) -> String {
        match self {
            Self::Closed => t!("review.behind.closed", period = period),
            Self::WithR => t!("review.behind.with_r", period = period),
            Self::Wins => t!("review.behind.wins", period = period),
            Self::Journaled => t!("review.behind.journaled", period = period),
            Self::CostlyMistakes => t!("review.behind.mistakes", period = period),
        }
    }
}

/// The trades page's filter that shows the trades of `period` starting `start` behind a tile.
fn filter_behind(snapshot: &Snapshot, period: Period, start: NaiveDate, behind: Behind) -> Filter {
    let closed = closed_trades(snapshot);
    let keys: BTreeSet<TradeKey> =
        within(&closed, period, start).into_iter().filter(|t| behind.holds(t)).map(|t| t.key.clone()).collect();
    Filter { focus: Some(Focus { title: behind.title(&period.title(start)), keys }), ..Filter::default() }
}

fn figures_row(period: Signal<Period>, anchor: Signal<NaiveDate>) -> impl IntoElement {
    let store = store();
    let now = computed(move || {
        let (first, _) = period.get().bounds(anchor.get());
        let snapshot = store.snapshot();
        figures(&within(&closed_trades(&snapshot), period.get(), first))
    });
    let money = move |value: f64| format::money(value, Sign::Always, &store.snapshot().currency);
    let pressable = move |behind: Behind| move || now.with(|f| behind.count(f) > 0);
    let open = move |behind: Behind| {
        move || {
            let period = period.get_untracked();
            let (first, _) = period.bounds(anchor.get_untracked());
            store.trade_filter.set(filter_behind(&store.snapshot_now(), period, first, behind));
            nav::leave(|| nav::go(Route::Trades));
        }
    };
    view()
        .flex_row()
        .flex_wrap()
        .gap_3()
        .child(stat_tile_button(
            "Net",
            "Net",
            move || {
                // No trade of the period has money: the R tile has its result, and an amount of zero would lie.
                if now.with(Figures::in_r) {
                    return ("—".to_owned(), Tone::Neutral);
                }
                let net = now.with(|f| f.net);
                (money(net), tone_of(net))
            },
            move || {
                now.with(|f| {
                    if f.in_r() {
                        t!("review.tile.in_r", n = f.trades)
                    } else if f.money_trades < f.trades {
                        t!("review.tile.mixed", money = f.money_trades, r_only = f.trades - f.money_trades)
                    } else {
                        format::trade_count(f.trades)
                    }
                })
            },
            pressable(Behind::Closed),
            open(Behind::Closed),
        ))
        .child(stat_tile_button(
            "R",
            "R",
            move || {
                let (r, n) = now.with(|f| (f.total_r, f.r_trades));
                (format::r_text((n > 0).then_some(r)), tone_of(r))
            },
            move || now.with(|f| r_note(f.total_r, f.r_trades)),
            pressable(Behind::WithR),
            open(Behind::WithR),
        ))
        .child(stat_tile_button(
            t!("review.tile.win"),
            t!("review.tile.win"),
            move || (now.with(|f| share(f.wins, f.trades)), Tone::Neutral),
            move || now.with(|f| format!("{} / {}", f.wins, f.trades)),
            pressable(Behind::Wins),
            open(Behind::Wins),
        ))
        .child(stat_tile_button(
            t!("review.tile.journaled"),
            t!("review.tile.journaled"),
            move || (now.with(|f| share(f.journalled, f.trades)), Tone::Neutral),
            move || now.with(|f| plural!(f.trades, "review.tile.journaled_of", done = f.journalled, all = f.trades)),
            pressable(Behind::Journaled),
            open(Behind::Journaled),
        ))
        .child(stat_tile_button(
            t!("review.tile.mistake_cost"),
            t!("review.tile.mistake_cost"),
            move || {
                if now.with(Figures::in_r) {
                    let cost = now.with(|f| f.mistake_r);
                    return (format::r_text(Some(cost)), if cost < 0.0 { Tone::Loss } else { Tone::Neutral });
                }
                let cost = now.with(|f| f.mistake_net);
                (money(cost), if cost < 0.0 { Tone::Loss } else { Tone::Neutral })
            },
            move || {
                now.with(|f| {
                    if f.in_r() {
                        t!("review.tile.with_mistake", n = f.mistake_trades)
                    } else {
                        format!("{} · {}", format::r_text(Some(f.mistake_r)), format::trade_count(f.mistake_trades))
                    }
                })
            },
            pressable(Behind::CostlyMistakes),
            open(Behind::CostlyMistakes),
        ))
}

// --- the review form --------------------------------------------------------------------------

/// The stored review of the period, or a blank one made from the template, once both are read for it.
fn source_of(
    period: Period,
    start: NaiveDate,
    read: Option<&(Period, NaiveDate, Option<PeriodReview>)>,
    template: Option<&ReviewTemplate>,
    account: Option<i64>,
) -> Option<PeriodReview> {
    let (read_period, read_start, stored) = read?;
    if (*read_period, *read_start) != (period, start) {
        // The read is for the period shown before: wait for the next.
        return None;
    }
    Some(match stored {
        Some(stored) => stored.clone(),
        None => PeriodReview::blank(template.filter(|t| t.period == period)?, start, account),
    })
}

fn questions_card(
    period: Signal<Period>,
    anchor: Signal<NaiveDate>,
    summary: Signal<Option<String>>,
) -> impl IntoElement {
    let store = store();
    let loaded = query_with(
        move || {
            let p = period.get();
            (p, p.bounds(anchor.get()).0)
        },
        |db, account, &(p, start)| db.review(account, p, start).map(|r| (p, start, r)),
    );
    let template = query_with(move || period.get(), |db, _, &p| db.review_template(p));
    let source = computed(move || {
        let p = period.get();
        let start = p.bounds(anchor.get()).0;
        source_of(p, start, loaded.value().as_deref(), template.value().as_deref(), store.accounts.get().id())
    });
    // The review on screen: the one asked for once it is read, until then the one shown before. A
    // switch of period thus never collapses the form to a loading line while the next review is read.
    let shown = signal(None::<PeriodReview>);
    effect(move || {
        if let Some(next) = source.get() {
            untracked(|| shown.set(Some(next)));
        }
    });
    let ready = computed(move || shown.with(Option::is_some));
    // The period asked for is not read yet: the form still holds the one before, and is not saved.
    let waiting = computed(move || source.with(Option::is_none));
    view()
        .p_5()
        .gap_4()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(text(t!("review.questions")).text_sm().font_weight(FontWeight::SEMIBOLD))
        .child(dynamic(move || {
            if ready.get() {
                // Made once, then it follows the review shown: another period, or what is stored of it.
                untracked(|| match shown.get_untracked() {
                    Some(first) => answers_form(first, shown, waiting, summary).into_element(),
                    None => view().into_element(),
                })
            } else {
                untracked(|| {
                    text(move || loaded.error().unwrap_or_else(|| t!("common.loading")))
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                        .into_element()
                })
            }
        }))
        // A read of another period (its review or its template) that fails is said under the form it
        // would have replaced.
        .child(dynamic(
            move || if ready.get() { loaded.error().or_else(|| template.error()).map(error_line) } else { None },
        ))
}

/// One box per question, made again only when the questions change (another period, a question
/// added), never while one is typed in.
fn answer_rows(answers: Signal<Vec<(String, String)>>, waiting: Memo<bool>) -> impl IntoElement {
    let prompts = computed(move || answers.with(|a| a.iter().map(|(prompt, _)| prompt.clone()).collect::<Vec<_>>()));
    dynamic(move || {
        let prompts = prompts.get();
        untracked(|| {
            view().gap_4().children(prompts.into_iter().enumerate().map(move |(index, prompt)| {
                view().gap_1().child(text(prompt.clone()).text_xs().text_color(move || theme().muted_foreground)).child(
                    textarea(
                        prompt,
                        "",
                        2,
                        move || answers.with(|a| a.get(index).map_or_default(|(_, answer)| answer.clone())),
                        move |typed| {
                            // A box keeps the keyboard while the next period is read: what it takes then
                            // would be lost, so it takes nothing.
                            if waiting.get_untracked() {
                                return;
                            }
                            answers.update(|a| {
                                if let Some(slot) = a.get_mut(index) {
                                    typed.clone_into(&mut slot.1);
                                }
                            });
                        },
                    ),
                )
            }))
        })
    })
}

/// Which review a form holds: its period and account. What is stored of it may change; it stays the same review.
fn identity(review: &PeriodReview) -> (Period, NaiveDate, Option<i64>) {
    (review.period, review.start, review.account_id)
}

/// The questions of the review shown, the discipline grade and the button that stores them. Made
/// once: another period, or a change in what is stored, is laid into the same boxes. A `summary` that
/// arrives is an answer of its own, for the trader to edit and save.
fn answers_form(
    first: PeriodReview,
    latest: Signal<Option<PeriodReview>>,
    waiting: Memo<bool>,
    summary: Signal<Option<String>>,
) -> impl IntoElement {
    let write = writer();
    let answers = signal(first.answers.clone());
    let grade = signal(first.rating);
    let saved = signal(first.clone());
    // The stored review the edits are laid over (its id, once it has one).
    let base = signal(first);
    let busy = signal(false);
    let failure = signal(None::<String>);
    let current = move || PeriodReview { answers: answers.get(), rating: grade.get(), ..base.get() };
    let dirty = computed(move || current() != saved.get());
    effect(move || {
        let Some(next) = latest.get() else { return };
        untracked(|| {
            let other = identity(&next) != base.with(identity);
            // Another review (another period or account) replaces the form's content. A change in what
            // is stored of this one (its own save read back, another window, a sync) is shown unless the
            // trader has edits that are not saved, which are theirs.
            if other || !dirty.get_untracked() {
                batch(|| {
                    if other {
                        failure.set(None);
                    }
                    answers.set(next.answers.clone());
                    grade.set(next.rating);
                    saved.set(next.clone());
                    base.set(next);
                });
            }
        });
    });
    take_summary(answers, waiting, summary);
    let save_then = move |then: Onward| {
        let review = current();
        busy.set(true);
        failure.set(None);
        let stored = review.clone();
        write.run(
            move |db| db.save_review(&review),
            move |result| {
                busy.set(false);
                // The form may show another period by now: what was saved is not what it holds.
                if base.with_untracked(identity) != identity(&stored) {
                    return;
                }
                match result {
                    Ok(_) => {
                        saved.set(stored);
                        then();
                    }
                    Err(message) => failure.set(Some(message)),
                }
            },
        );
    };
    let save = move || save_then(Box::new(|| {}));
    // Another page asked for: the answers are saved first, as the page of a trade does with its journal.
    leaving::save_first(
        move || dirty.get_untracked(),
        move || failure.with_untracked(Option::is_some),
        move |onward| {
            if !busy.get_untracked() {
                save_then(onward);
            }
        },
    );
    let inputs = answer_inputs(answers, grade, waiting);
    view().gap_4().child(inputs).child(dynamic(move || failure.get().map(error_line))).child(
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                save_status(move || {
                    if busy.get() {
                        t!("common.saving")
                    } else if dirty.get() {
                        t!("review.unsaved")
                    } else {
                        t!("review.saved")
                    }
                })
                .text_xs(),
            )
            .child(action_icon_when(
                Icon::Check,
                t!("review.save"),
                Variant::Primary,
                move || dirty.get() && !busy.get() && !waiting.get(),
                save,
            )),
    )
}

/// The questions with their answers, the field that adds one, and the discipline grade.
///
/// While the period asked for is read, the boxes hold the one before: what is typed there would be
/// replaced unsaved once the read lands, so they take nothing until then.
fn answer_inputs(answers: Signal<Vec<(String, String)>>, grade: Signal<u8>, waiting: Memo<bool>) -> impl IntoElement {
    view()
        .gap_4()
        .pointer_events(move || if waiting.get() { PointerEvents::None } else { PointerEvents::Auto })
        .style_when(move || waiting.get(), |s| s.opacity(0.6))
        .child(answer_rows(answers, waiting))
        .child(add_field(t!("review.add_question"), t!("review.add_question_placeholder"), move |typed| {
            let prompt = typed.trim().to_owned();
            if !prompt.is_empty() && !waiting.get_untracked() {
                answers.update(|a| a.push((prompt, String::new())));
            }
        }))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(text(t!("review.grade_caption")).text_xs().text_color(move || theme().muted_foreground))
                .child(rating(
                    t!("review.grade"),
                    move || grade.get(),
                    move |next| {
                        if !waiting.get_untracked() {
                            grade.set(next);
                        }
                    },
                )),
        )
}

/// Lays a `summary` that arrives into the answers, unless they are about to be another period's.
fn take_summary(answers: Signal<Vec<(String, String)>>, waiting: Memo<bool>, summary: Signal<Option<String>>) {
    effect(move || {
        let Some(text) = summary.get() else { return };
        untracked(|| {
            batch(|| {
                summary.set(None);
                if !waiting.get_untracked() {
                    answers.update(|all| insert_answer(all, t!("review.ai.answer"), &text));
                }
            });
        });
    });
}

/// Adds `text` as the answer to `prompt`, after what is already written there.
fn insert_answer(answers: &mut Vec<(String, String)>, prompt: String, text: &str) {
    match answers.iter_mut().find(|(asked, _)| *asked == prompt) {
        Some((_, answer)) if answer.trim().is_empty() => text.clone_into(answer),
        Some((_, answer)) => {
            answer.push_str("\n\n");
            answer.push_str(text);
        }
        None => answers.push((prompt, text.to_owned())),
    }
}

// --- the standout trades ------------------------------------------------------------------------

/// A row of "Lệnh nổi bật" as it is shown.
#[derive(Debug, Clone, PartialEq)]
struct HighlightRow {
    kind: Highlight,
    key: TradeKey,
    title: String,
    setup: String,
    r: String,
    net: String,
}

/// The figures of "Lệnh nổi bật", in points: an R of two digits and a net of five. With them, a main column of
/// the default window has room for the longest label and a trade beside it.
const HIGHLIGHT_R: f32 = 56.0;
const HIGHLIGHT_NET: f32 = 88.0;

fn highlights_card(period: Signal<Period>, anchor: Signal<NaiveDate>) -> impl IntoElement {
    let store = store();
    // A memo: a re-read, or another period with the same standout trades, builds nothing again.
    let rows = computed(move || {
        let p = period.get();
        let start = p.bounds(anchor.get()).0;
        let snapshot = store.snapshot();
        let trades = closed_trades(&snapshot);
        let inside = within(&trades, p, start);
        highlights(&inside)
            .into_iter()
            .map(|(kind, t)| HighlightRow {
                kind,
                key: t.key.clone(),
                title: t.title.clone(),
                setup: t.setup.clone(),
                r: format::r_text(t.r),
                net: if t.money { format::money(t.net, Sign::Always, &snapshot.currency) } else { "—".to_owned() },
            })
            .collect::<Vec<_>>()
    });
    card(
        t!("review.highlights"),
        dynamic(move || {
            let picked = rows.get();
            untracked(|| {
                if picked.is_empty() {
                    return empty_state(t!("review.highlights_empty"), t!("review.highlights_empty_hint"))
                        .into_element();
                }
                let labels = picked.iter().map(|row| chip_width(&row.kind.label())).fold(0.0, f32::max);
                mini_table(
                    vec![
                        Column::start("").width(labels),
                        Column::start(t!("review.column.trade")).grows(),
                        Column::end("R").width(HIGHLIGHT_R),
                        Column::end("Net").width(HIGHLIGHT_NET),
                    ],
                    picked
                        .into_iter()
                        .map(|HighlightRow { kind, key, title, setup, r, net }| {
                            let muted = move || theme().muted_foreground;
                            vec![
                                chip(kind.label(), kind.tone()).into_element(),
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .py(px(6.0))
                                    .child(cell_button(title, move || {
                                        let key = key.clone();
                                        nav::leave(move || nav::show_trade(key));
                                    }))
                                    .child(text(setup).text_xs().number_of_lines(1).text_color(muted))
                                    .into_element(),
                                pnl_text(move || r.clone()).into_element(),
                                pnl_text(move || net.clone()).into_element(),
                            ]
                        })
                        .collect(),
                )
                .into_element()
            })
        }),
    )
}

// --- the queue ------------------------------------------------------------------------------------

/// How many trades the queue's detail line names.
const NAMED: usize = 3;

/// The trades of the queue that wait for one reason, as its card shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct QueueGroup {
    reason: QueueReason,
    count: usize,
    /// The first [`NAMED`] of them: `EURUSD 22/12`.
    names: Vec<String>,
    /// The one the group's button opens.
    first: TradeKey,
}

/// The number of trades in the queue of the snapshot, and the queue grouped by why, in the order a
/// trader works through it.
fn queue_groups(snapshot: &Snapshot) -> (usize, Vec<QueueGroup>) {
    let queue = review::queue(snapshot.rows.iter().map(|row| (&row.trade, snapshot.journals.get(row.key()), row.r)));
    let titles: HashMap<&TradeKey, String> = snapshot
        .rows
        .iter()
        .map(|row| (row.key(), format!("{} {}", row.trade.symbol, row.opened().format("%d/%m"))))
        .collect();
    let groups = [QueueReason::NotJournalled, QueueReason::Flagged, QueueReason::LostMoreThanRisk]
        .into_iter()
        .filter_map(|reason| {
            let keys: Vec<&TradeKey> =
                queue.iter().filter(|(_, reasons)| reasons.contains(&reason)).map(|(key, _)| key).collect();
            let first = (*keys.first()?).clone();
            let names = keys.iter().take(NAMED).filter_map(|key| titles.get(*key).cloned()).collect();
            Some(QueueGroup { reason, count: keys.len(), names, first })
        })
        .collect();
    (queue.len(), groups)
}

fn queue_title(reason: QueueReason, count: usize) -> String {
    match reason {
        QueueReason::NotJournalled => plural!(count, "review.queue.not_journalled", count = count),
        QueueReason::Flagged => plural!(count, "review.queue.flagged", count = count),
        QueueReason::LostMoreThanRisk => plural!(count, "review.queue.lost_more", count = count),
    }
}

fn queue_action(reason: QueueReason) -> String {
    match reason {
        QueueReason::NotJournalled => t!("review.queue.journal_now"),
        QueueReason::Flagged => t!("review.queue.open"),
        QueueReason::LostMoreThanRisk => t!("review.queue.tag_mistake"),
    }
}

fn queue_card() -> impl IntoElement {
    let store = store();
    // A memo: a read that changes nothing here must not make the buttons again under a press.
    let queue = computed(move || queue_groups(&store.snapshot()));
    view()
        .p_5()
        .gap_2()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(dynamic(move || {
            let (total, groups) = queue.get();
            untracked(|| {
                view()
                    .gap_2()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                text(t!("review.queue.title", total = total))
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .when(total > 0, |row| row.child(chip(total.to_string(), Tone::Primary))),
                    )
                    .when(groups.is_empty(), |v| {
                        v.child(text(t!("review.queue.empty")).text_sm().text_color(move || theme().muted_foreground))
                    })
                    .children(groups.into_iter().map(|QueueGroup { reason, count, names, first }| {
                        let more = count.saturating_sub(NAMED);
                        let detail = if more > 0 {
                            t!("review.queue.and_more", names = names.join(", "), more = more)
                        } else {
                            names.join(", ")
                        };
                        queue_row(queue_title(reason, count), detail, queue_action(reason), move || {
                            let key = first.clone();
                            nav::leave(move || nav::show_trade(key));
                        })
                    }))
                    .into_element()
            })
        }))
}

// --- the AI summary and the templates ----------------------------------------------------------------

/// The AI's summary of the period shown, put into the review's answers on request.
fn ai_card(period: Signal<Period>, anchor: Signal<NaiveDate>, summary: Signal<Option<String>>) -> impl IntoElement {
    let store = store();
    let about = computed(move || {
        let period = period.get();
        About::Period { period, start: period.bounds(anchor.get()).0, account: store.accounts.get().id() }
    });
    text_card(
        t!("review.ai.title"),
        t!("review.ai.about"),
        about,
        t!("review.ai.create"),
        t!("review.ai.insert"),
        move |text| {
            summary.set(Some(text));
        },
    )
}

fn templates_card() -> impl IntoElement {
    let week = query(|db, _| db.review_template(Period::Week));
    let month = query(|db, _| db.review_template(Period::Month));
    let editing = signal(None::<Period>);
    // Whether each template has been read: a memo, so that a re-read does not rebuild the editor.
    let (week_read, month_read) = (computed(move || week.value().is_some()), computed(move || month.value().is_some()));
    card(
        t!("review.templates"),
        view()
            .gap_2()
            .child(template_row(Period::Week, week, editing))
            .child(template_row(Period::Month, month, editing))
            .child(dynamic(move || {
                let period = editing.get()?;
                let (source, read) = if period == Period::Week { (week, week_read) } else { (month, month_read) };
                // A pencil pressed before the template is read opens the editor as soon as it is: the
                // press leaves `editing` set, and setting it again would change nothing.
                if !read.get() {
                    return None;
                }
                // Only that builds the editor: a re-read of the template while its questions are being
                // typed must not throw the typing away.
                untracked(|| {
                    let template = source.value().map(|t| ReviewTemplate::clone(&t))?;
                    Some(template_editor(template, editing).into_element())
                })
            })),
    )
}

/// A row of the templates list: its name, how many questions it asks, and the pencil.
fn template_row(
    period: Period,
    template: Reading<ReviewTemplate>,
    editing: Signal<Option<Period>>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .py_2()
        .border_b_1()
        .border_color(move || theme().border)
        .child(text(template_name(period)).text_sm())
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(move || {
                        template.value().map_or_else(String::new, |t| {
                            let default = *t == ReviewTemplate::default_for(period);
                            if default {
                                plural!(t.prompts.len(), "review.template.count_default", n = t.prompts.len())
                            } else {
                                plural!(t.prompts.len(), "review.template.count", n = t.prompts.len())
                            }
                        })
                    })
                    .text_xs()
                    .text_color(move || theme().muted_foreground),
                )
                .child(icon_action(
                    Icon::Edit,
                    t!("review.template.edit", name = template_name(period)),
                    Variant::Ghost,
                    move || {
                        editing.set(Some(period));
                    },
                )),
        )
}

/// The questions of a template, edited as a list.
fn template_editor(template: ReviewTemplate, editing: Signal<Option<Period>>) -> impl IntoElement {
    let write = writer();
    let period = template.period;
    let prompts = signal(template.prompts);
    let failure = signal(None::<String>);
    let save = move || {
        let kept = filled(&prompts.get_untracked());
        if kept.is_empty() {
            return failure.set(Some(t!("review.template.need_one")));
        }
        write.run(
            move |db| db.save_review_template(&ReviewTemplate { period, prompts: kept }),
            move |result| match result {
                Ok(()) => editing.set(None),
                Err(message) => failure.set(Some(message)),
            },
        );
    };
    view()
        .gap_3()
        .pt_3()
        .child(
            text(t!("review.template.questions_of", name = template_name(period)))
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
        .child(line_list(
            t!("review.template.questions"),
            t!("review.add_question"),
            move || prompts.get(),
            move |next| prompts.set(next),
        ))
        .child(dynamic(move || failure.get().map(error_line)))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(action(t!("review.template.default"), Variant::Ghost, move || {
                    prompts.set(ReviewTemplate::default_for(period).prompts);
                }))
                .child(action(t!("common.cancel"), Variant::Ghost, move || editing.set(None)))
                .child(action_icon(Icon::Check, t!("review.template.save"), Variant::Secondary, save)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").expect("a test date")
    }

    fn closed(position: i64, on: &str, net: f64, r: Option<f64>) -> Closed {
        Closed {
            key: TradeKey { account_id: 1, position_id: position, segment: 0 },
            title: format!("T{position}"),
            setup: String::new(),
            day: day(on),
            net,
            money: true,
            r,
            mistakes: false,
            journalled: false,
            followed_plan: None,
        }
    }

    #[test]
    fn periods_step_to_their_neighbours() {
        assert_eq!(Period::Week.bounds(before(Period::Week, day("2026-11-18"))).0, day("2026-11-09"));
        assert_eq!(Period::Week.bounds(after(Period::Week, day("2026-11-18"))).0, day("2026-11-23"));
        assert_eq!(Period::Month.bounds(before(Period::Month, day("2026-01-15"))).0, day("2025-12-01"));
        assert_eq!(Period::Month.bounds(after(Period::Month, day("2026-12-15"))).0, day("2027-01-01"));
    }

    #[test]
    fn only_the_trades_closed_in_the_period_count() {
        let trades = [
            closed(1, "2026-11-15", 5.0, None),
            closed(2, "2026-11-16", -10.0, Some(-1.0)),
            closed(3, "2026-11-22", 30.0, Some(2.0)),
        ];
        let inside = within(&trades, Period::Week, day("2026-11-16"));
        assert_eq!(inside.len(), 2);
        let f = figures(&inside);
        assert_eq!((f.trades, f.wins), (2, 1));
        assert!((f.net - 20.0).abs() < 1e-9);
        assert!((f.total_r - 1.0).abs() < 1e-9);
        assert_eq!(f.r_trades, 2);
    }

    #[test]
    fn mistakes_cost_what_the_marked_losers_lost() {
        let mut a = closed(1, "2026-11-16", -50.0, Some(-1.0));
        a.mistakes = true;
        let mut b = closed(2, "2026-11-17", 40.0, Some(1.0));
        b.mistakes = true;
        let f = figures(&[&a, &b]);
        assert_eq!(f.mistake_trades, 1, "a winning trade with a mistake costs nothing");
        assert!((f.mistake_net + 50.0).abs() < 1e-9);
        assert!((f.mistake_r + 1.0).abs() < 1e-9);
    }

    #[test]
    fn highlights_pick_the_best_the_worst_and_the_loss_that_followed_the_plan() {
        let a = closed(1, "2026-11-16", 100.0, None);
        let b = closed(2, "2026-11-17", -80.0, None);
        let mut c = closed(3, "2026-11-18", -20.0, None);
        c.followed_plan = Some(true);
        let mut d = closed(4, "2026-11-19", -90.0, None);
        d.followed_plan = Some(true);
        let all = [&a, &b, &c, &d];
        let picked: Vec<(Highlight, i64)> = highlights(&all).into_iter().map(|(h, t)| (h, t.key.position_id)).collect();
        assert_eq!(picked, [(Highlight::Best, 1), (Highlight::Worst, 4), (Highlight::RightAndLost, 3)]);
        assert_eq!(highlights(&[]).len(), 0, "no trades, nothing to show");
        let flat = closed(5, "2026-11-16", 0.0, None);
        assert!(highlights(&[&flat]).is_empty(), "a flat trade is neither best nor worst");
    }

    #[test]
    fn a_review_form_waits_for_the_period_it_was_asked_for() {
        let template = ReviewTemplate::default_for(Period::Week);
        let start = day("2026-11-16");
        let read = (Period::Week, start, None);
        let source = source_of(Period::Week, start, Some(&read), Some(&template), Some(2)).expect("a blank review");
        assert_eq!(source.answers.len(), 4);
        assert_eq!(source.account_id, Some(2));
        assert!(
            source_of(Period::Week, day("2026-11-23"), Some(&read), Some(&template), None).is_none(),
            "an older read"
        );
        assert!(source_of(Period::Week, start, None, Some(&template), None).is_none(), "nothing read yet");
        assert!(source_of(Period::Month, start, Some(&read), Some(&template), None).is_none());
        let stored = PeriodReview { rating: 4, ..PeriodReview::blank(&template, start, None) };
        let read = (Period::Week, start, Some(stored.clone()));
        assert_eq!(
            source_of(Period::Week, start, Some(&read), None, None),
            Some(stored),
            "a stored review needs no template"
        );
    }

    #[test]
    fn tiles_read_shares_tones_and_averages() {
        assert_eq!(share(13, 21), "62%");
        assert_eq!(share(0, 0), "—");
        assert_eq!(tone_of(1.0), Tone::Profit);
        assert_eq!(tone_of(-0.5), Tone::Loss);
        assert_eq!(tone_of(0.0), Tone::Neutral);
        crate::i18n::with_text(crate::i18n::Lang::Vi, || {
            assert_eq!(r_note(3.0, 4), "kỳ vọng +0.75R / lệnh");
            assert_eq!(r_note(0.0, 0), "chưa có lệnh đo được R");
        });
    }

    #[test]
    fn the_queue_names_what_to_do() {
        crate::i18n::with_text(crate::i18n::Lang::Vi, || {
            assert_eq!(queue_title(QueueReason::NotJournalled, 3), "3 lệnh chưa ghi nhật ký");
            assert_eq!(queue_action(QueueReason::Flagged), "Mở");
        });
        crate::i18n::with_text(crate::i18n::Lang::En, || {
            assert_eq!(queue_title(QueueReason::Flagged, 2), "2 trades marked “Review later”");
            assert_eq!(queue_action(QueueReason::LostMoreThanRisk), "Tag mistake");
            assert_eq!(r_note(3.0, 4), "expectancy +0.75R / trade");
        });
    }
}
