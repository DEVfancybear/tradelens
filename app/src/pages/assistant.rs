//! Trợ lý AI: the conversation in which the trader sends a picture of a chart or asks about the
//! journal, and the assistant writes it down or answers. What it stored shows as a card with "Hoàn
//! tác"; what it wants to delete waits for the trader's yes on a card.
//! Design: `docs/design/README.md` ("Trợ lý AI").

use std::path::PathBuf;

use nsh_base::theme;
use nsh_core::{LiveRegion, prelude::*};
use tradelens_cloud::ai::Service;
use tradelens_core::{
    Side,
    assistant::{Change, Deletion, Field, MissedLine, Subject, TradeLine},
    model::TradeKey,
};

use super::{
    assistant_settings::{PLAN_USAGE_URL, service_label},
    missed,
};
use crate::{
    assistant::{
        Assistant, Missing, assistant,
        talk::{ChangeState, DeleteState, Doing, Entry, Forgot, Unfit, What},
    },
    format,
    i18n::plural,
    nav::{self, Route},
    ui::{
        chips::{Tone, chip, figure_text},
        controls::{
            Variant, action, action_icon, action_when, icon_action, icon_action_when, link, message_box, remove_mark,
        },
        files::{Accept, Pick, image_slot, pasted_images, paths_of_uris, pick_files, sift},
        icons::Icon,
        motion,
        parts::{MORE_BEYOND, empty_state, error_line, error_note, page_fill},
        prose::{prose, prose_so_far},
    },
};

/// The widest a line of the conversation gets.
const COLUMN: f32 = 760.0;
/// The size of a picture in the conversation and in the message being written.
const SHOT: (f32, f32) = (150.0, 96.0);
const SMALL_SHOT: (f32, f32) = (84.0, 60.0);
/// How many trades a deletion names; the rest are counted.
const NAMED: usize = 8;
/// How near its end the conversation must be to follow what is being written.
const NEAR_END: f32 = 80.0;

pub(crate) fn assistant_page() -> impl IntoElement {
    let assistant = assistant();
    let talk = assistant.talk;
    let missing = computed(move || assistant.missing());
    let known = computed(move || assistant.config.with(Option::is_some) && assistant.keys.with(Option::is_some));
    let can_restart = move || !talk.is_busy() && talk.entries.with(|all| !all.is_empty());
    page_fill(
        t!("assistant.title"),
        t!("assistant.summary"),
        action_when(t!("assistant.new"), Variant::Secondary, can_restart, move || assistant.start_over()),
        dynamic(move || {
            if !known.get() {
                return None;
            }
            let missing = missing.get();
            Some(untracked(|| match missing {
                None => conversation(assistant).into_element(),
                Some(missing) => not_ready(missing).into_element(),
            }))
        }),
    )
}

/// What is missing before the assistant can be asked something, in two lines: what, and how to add it.
pub(super) fn missing_text(missing: Missing) -> (String, String) {
    match missing {
        Missing::TurnedOn => (t!("assistant.off"), t!("assistant.off.hint")),
        Missing::Access(Service::ChatGpt) => (t!("assistant.signed_out"), t!("assistant.signed_out.hint")),
        Missing::Access(service) => {
            (t!("assistant.no_key", service = service_label(service)), t!("assistant.no_key.hint"))
        }
    }
}

/// The assistant is off, or has no access: where to change that.
fn not_ready(missing: Missing) -> impl IntoElement {
    let (what, how) = missing_text(missing);
    view().flex_1().items_center().justify_center().gap_3().child(empty_state(what, how)).child(action(
        t!("assistant.open_settings"),
        Variant::Primary,
        || nav::go(Route::Settings),
    ))
}

fn conversation(assistant: Assistant) -> impl IntoElement {
    let talk = assistant.talk;
    let list = element_ref();
    // Whether the end of the conversation is to stay in sight, and where it was scrolled to.
    let (follows, scrolled) = (stored(true), stored(0.0_f32));
    let is_empty = computed(move || talk.entries.with(Vec::is_empty));
    // What is new shows: a new message always, the text being written as long as the trader has not
    // scrolled up to read something else.
    effect(move || {
        let _ = talk.entries.with(Vec::len);
        follows.replace(true);
    });
    let is_writing = computed(move || talk.live.with(|live| !live.trim().is_empty()));
    // Called once what is new has its place: earlier, the end would still be the old one. The text being
    // written goes up a line at a time: it glides.
    let keep_end = move || {
        if follows.get() {
            list.scroll_to_end(is_writing.get_untracked() && motion::is_on());
        }
    };
    let column = || view().w_full().max_w(px(COLUMN)).self_center();
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .on_file_drop(move |event: &FileDropEvent| add(assistant, paths_of_uris(&event.uris)))
        .child(
            scroll()
                .element_ref(&list)
                .flex_1()
                .fading_edge_length(|| MORE_BEYOND)
                .on_layout(move |_: &Bounds<Points>| keep_end())
                .on_scroll(move |event: &ScrollEvent| {
                    let at = event.offset.y.0;
                    let left = event.content_size.height.0 - event.size.height.0 - at;
                    // Only the trader scrolls up: more to read below is no reason to stop following.
                    let went_up = at < scrolled.replace(at);
                    if left < NEAR_END {
                        follows.replace(true);
                    } else if went_up {
                        follows.replace(false);
                    }
                })
                .child(
                    column()
                        .gap_4()
                        .pb_2()
                        .on_layout(move |_: &Bounds<Points>| keep_end())
                        .child(dynamic(move || is_empty.get().then(|| untracked(|| suggestions(assistant)))))
                        .child(each(
                            move || talk.entries.get(),
                            |entry: &Entry| entry.id,
                            move |entry, _| {
                                dynamic(move || {
                                    let entry = entry.get();
                                    untracked(|| entry_view(assistant, entry))
                                })
                            },
                        ))
                        .child(when(move || is_writing.get(), move || prose_so_far(move || talk.live.get())))
                        .child(dynamic(move || {
                            let line = match talk.doing.get() {
                                Doing::Nothing => return None,
                                Doing::Thinking => t!("assistant.thinking"),
                                Doing::Working => t!("assistant.working"),
                            };
                            Some(muted(line).accessibility_live_region(|| LiveRegion::Polite))
                        })),
                ),
        )
        .child(column().child(composer(assistant)))
}

fn muted(line: impl IntoReactive<SharedString>) -> Text {
    text(line).text_xs().text_color(move || theme().muted_foreground)
}

/// Takes the pictures among `paths` into the message; the rest are said to be unfit.
fn add(assistant: Assistant, paths: Vec<PathBuf>) {
    let (images, refused) = sift(paths, Accept::IMAGES, Pick::Many);
    if images.is_empty() {
        if refused.is_some() {
            assistant.talk.unfit.set(Some(Unfit::Unreadable));
        }
    } else {
        assistant.attach(images);
    }
}

fn pick(assistant: Assistant) {
    spawn(async move {
        if let Ok(paths) = pick_files(Accept::IMAGES, Pick::Many).await {
            add(assistant, paths);
        }
    });
}

fn paste(assistant: Assistant) {
    spawn(async move {
        let images = pasted_images().await;
        if !images.is_empty() {
            assistant.attach(images);
        }
    });
}

/// What an empty conversation offers.
fn suggestions(assistant: Assistant) -> impl IntoElement {
    let ask =
        move |question: String| action(question.clone(), Variant::Secondary, move || assistant.say(question.clone()));
    view()
        .items_center()
        .gap_3()
        .pt_10()
        .child(empty_state(t!("assistant.empty"), t!("assistant.empty.hint")))
        .child(action_icon(Icon::Image, t!("assistant.suggest.image"), Variant::Secondary, move || pick(assistant)))
        .child(ask(t!("assistant.suggest.week")))
        .child(ask(t!("assistant.suggest.setup")))
        .child(ask(t!("assistant.suggest.mistake")))
}

fn entry_view(assistant: Assistant, entry: Entry) -> AnyElement {
    let id = entry.id;
    match entry.what {
        What::Asked { text, shots } => asked(text, shots).into_element(),
        What::Said(said) => prose(&said).into_element(),
        What::Changed { change, state } => change_card(assistant, id, &change, state).into_element(),
        What::Deleting { deletion, state } => delete_card(assistant, id, &deletion, &state).into_element(),
        What::Failed(failure) => {
            ask_again(assistant, error_line(failure.to_string()).flex_1().min_w(px(0.0))).into_element()
        }
        What::Stopped => ask_again(assistant, muted(t!("assistant.you_stopped"))).into_element(),
        What::Forgot(why) => {
            let line = match why {
                Forgot::LessShared => t!("assistant.forgot.less_shared"),
                Forgot::OtherService => t!("assistant.forgot.other_service"),
            };
            view().py_1().border_t_1().border_color(move || theme().border).child(muted(line)).into_element()
        }
    }
}

/// How a question ended without an answer, with the button that asks it again.
fn ask_again(assistant: Assistant, ended: impl IntoElement) -> impl IntoElement {
    view().flex_row().items_center().gap_3().child(ended).child(action(
        t!("assistant.again"),
        Variant::Secondary,
        move || assistant.try_again(),
    ))
}

fn asked(line: String, shots: Vec<PathBuf>) -> impl IntoElement {
    view()
        .self_end()
        .max_w(px(COLUMN * 0.8))
        .gap_2()
        .p_3()
        .rounded(move || theme().radius)
        .bg(move || theme().secondary)
        .when(!shots.is_empty(), |v| {
            v.child(view().flex_row().flex_wrap().gap_2().children(shots.into_iter().map(|path| shot(path, SHOT))))
        })
        .when(!line.is_empty(), |v| {
            v.child(text(line).text_sm().selectable(true).text_color(move || theme().secondary_foreground))
        })
}

fn shot(path: PathBuf, (width, height): (f32, f32)) -> View {
    image_slot(t!("assistant.image"), move || Some(path.clone()), height).w(px(width))
}

/// The frame of a card in the conversation.
fn note() -> View {
    view()
        .gap_3()
        .p_4()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
}

fn bold(line: String) -> Text {
    text(line).text_sm().font_weight(FontWeight::SEMIBOLD).text_color(move || theme().card_foreground)
}

/// What the assistant stored, and the way back.
fn change_card(assistant: Assistant, id: u64, change: &Change, state: ChangeState) -> impl IntoElement {
    let undo = (state != ChangeState::Undone).then(|| {
        let idle = state != ChangeState::Busy;
        action_when(t!("assistant.undo"), Variant::Ghost, move || idle, move || assistant.undo(id))
    });
    let is_undone = state == ChangeState::Undone;
    let state_line = match state {
        ChangeState::Undone => Some(muted(t!("assistant.undone"))),
        ChangeState::Failed(error) => Some(error_note(error)),
        ChangeState::Stored | ChangeState::Busy => None,
    };
    let buttons = |open: AnyElement| view().flex_row().items_center().gap_2().child(open).children(undo);
    match &change.subject {
        // An added trade that was taken back is not there to open.
        Subject::Added(trade) => note()
            .child(head(t!("assistant.added"), trade.into()))
            .child(levels(trade.into()))
            .children(state_line)
            .when(!is_undone, |v| v.child(buttons(open_trade(trade.key.clone()).into_element()))),
        Subject::Edited(trade) => note()
            .child(head(t!("assistant.edited"), trade.into()))
            .child(changed_fields(change))
            .child(levels(trade.into()))
            .children(state_line)
            .child(buttons(open_trade(trade.key.clone()).into_element())),
        Subject::MissedAdded(missed) => note()
            .child(head(t!("assistant.missed_added"), missed.into()))
            .child(levels(missed.into()))
            .children(state_line)
            .when(!is_undone, |v| v.child(buttons(open_missed(missed.id).into_element()))),
        Subject::MissedEdited(missed) => note()
            .child(head(t!("assistant.missed_edited"), missed.into()))
            .child(changed_fields(change))
            .child(levels(missed.into()))
            .children(state_line)
            .child(buttons(open_missed(missed.id).into_element())),
        Subject::DayNote { account_id, day } => {
            let (day, account) = (*day, Some(*account_id).filter(|id| *id != 0));
            note().child(bold(t!("assistant.day_note", day = day.format("%d/%m/%Y")))).children(state_line).child(
                buttons(
                    action(t!("assistant.open_day"), Variant::Secondary, move || nav::show_journal_day(day, account))
                        .into_element(),
                ),
            )
        }
    }
}

fn changed_fields(change: &Change) -> Text {
    muted(t!("assistant.edited.fields", fields = field_names(&change.fields)))
}

fn open_missed(id: i64) -> impl IntoElement {
    action(t!("assistant.open_missed"), Variant::Secondary, move || {
        missed::select(id);
        nav::go(Route::Missed);
    })
}

fn open_trade(key: TradeKey) -> impl IntoElement {
    action(t!("assistant.open_trade"), Variant::Secondary, move || nav::show_trade(key.clone()))
}

/// What tells a trade or a missed trade apart from the others.
struct Named {
    symbol: String,
    side: Side,
    /// The trade is still open, or why the missed one was not taken.
    mark: Option<(String, Tone)>,
    when: String,
    account: Option<String>,
}

impl From<&TradeLine> for Named {
    fn from(trade: &TradeLine) -> Self {
        let when = if trade.time_known { format::short_stamp(trade.opened) } else { format::short_day(trade.opened) };
        Self {
            symbol: trade.symbol.clone(),
            side: trade.side,
            mark: trade.open.then(|| (t!("assistant.still_open"), Tone::Primary)),
            when,
            account: trade.account.clone(),
        }
    }
}

impl From<&MissedLine> for Named {
    fn from(missed: &MissedLine) -> Self {
        Self {
            symbol: missed.symbol.clone(),
            side: missed.side,
            mark: missed.reason.clone().map(|reason| (reason, Tone::Neutral)),
            when: format::short_stamp(missed.seen),
            account: missed.account.clone(),
        }
    }
}

/// What a card is about: what was done, and to which trade.
fn head(title: String, named: Named) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(bold(title))
        .child(bold(named.symbol))
        .child(side_chip(named.side))
        .children(named.mark.map(|(label, tone)| chip(label, tone)))
        .child(muted(named.when))
        .children(named.account.map(muted))
}

fn side_chip(side: Side) -> impl IntoElement {
    match side {
        Side::Long => chip("Buy", Tone::Profit),
        Side::Short => chip("Sell", Tone::Loss),
    }
}

/// The figures of a trade or a missed trade.
struct Figures {
    /// Each price with its label; one that is not known shows as a dash.
    prices: Vec<(String, Option<f64>)>,
    /// The R it made, or would have made, with its label.
    r: Option<(String, f64)>,
    images: usize,
}

/// The labelled prices every trade has.
fn planned(entry: Option<f64>, stop_loss: Option<f64>, take_profit: Option<f64>) -> Vec<(String, Option<f64>)> {
    vec![
        (t!("assistant.field.entry"), entry),
        (t!("assistant.field.stop_loss"), stop_loss),
        (t!("assistant.field.take_profit"), take_profit),
    ]
}

impl From<&TradeLine> for Figures {
    fn from(trade: &TradeLine) -> Self {
        let mut prices = planned(trade.entry, trade.stop_loss, trade.take_profit);
        if !trade.open {
            prices.push((t!("assistant.field.exit"), trade.exit));
        }
        Self { prices, r: trade.result_r.map(|r| (t!("assistant.field.result_r"), r)), images: trade.images }
    }
}

impl From<&MissedLine> for Figures {
    fn from(missed: &MissedLine) -> Self {
        let mut prices = planned(missed.entry, missed.stop_loss, missed.take_profit);
        prices.push((t!("missed.later_price"), missed.outcome));
        Self { prices, r: missed.would_be_r.map(|r| (t!("missed.column.if_entered"), r)), images: missed.images }
    }
}

/// The prices of a trade side by side, and its R.
fn levels(figures: Figures) -> impl IntoElement {
    let known = figures.prices.iter().filter_map(|(_, price)| *price);
    let digits = known.map(format::decimals).max().unwrap_or_default().max(2);
    let shown = |price: Option<f64>| price.map_or_else(|| "—".to_owned(), |price| format::price_to(price, digits));
    let figure = |label: String, value: String| {
        view().min_w(px(88.0)).gap_0p5().child(muted(label)).child(figure_text(move || value.clone()).text_sm())
    };
    view()
        .flex_row()
        .flex_wrap()
        .gap_4()
        .children(figures.prices.into_iter().map(|(label, price)| figure(label, shown(price))))
        .when_some(figures.r, |v, (label, r)| {
            let r = format::r_text(Some(r));
            v.child(
                view()
                    .min_w(px(88.0))
                    .gap_0p5()
                    .child(muted(label))
                    .child(crate::ui::chips::pnl_text(move || r.clone()).text_sm()),
            )
        })
        .when(figures.images > 0, |v| v.child(figure(t!("assistant.field.images"), figures.images.to_string())))
}

fn field_names(fields: &[Field]) -> String {
    fields.iter().map(|field| field_name(*field)).collect::<Vec<_>>().join(", ")
}

fn field_name(field: Field) -> String {
    match field {
        Field::Symbol => t!("assistant.field.symbol"),
        Field::Side => t!("assistant.field.side"),
        Field::Status => t!("assistant.field.status"),
        Field::Opened => t!("assistant.field.opened"),
        Field::Closed => t!("assistant.field.closed"),
        Field::Lot => t!("assistant.field.lot"),
        Field::Entry => t!("assistant.field.entry"),
        Field::Exit => t!("assistant.field.exit"),
        Field::StopLoss => t!("assistant.field.stop_loss"),
        Field::TakeProfit => t!("assistant.field.take_profit"),
        Field::Money => t!("assistant.field.money"),
        Field::ResultR => t!("assistant.field.result_r"),
        Field::Setup => t!("assistant.field.setup"),
        Field::Tags => t!("assistant.field.tags"),
        Field::Mistakes => t!("assistant.field.mistakes"),
        Field::Emotions => t!("assistant.field.emotions"),
        Field::Grades => t!("assistant.field.grades"),
        Field::ExitReason => t!("assistant.field.exit_reason"),
        Field::Market => t!("assistant.field.market"),
        Field::FollowedPlan => t!("assistant.field.followed_plan"),
        Field::ReviewLater => t!("assistant.field.review_later"),
        Field::Seen => t!("missed.column.time"),
        Field::Outcome => t!("missed.later_price"),
        Field::MissedReason => t!("missed.column.reason"),
        Field::Notes => t!("assistant.field.notes"),
        Field::Images => t!("assistant.field.images"),
    }
}

/// What a deletion is about, line by line; a missed trade is said to be one.
fn deletion_lines(deletion: &Deletion) -> impl Iterator<Item = (Named, Option<String>)> {
    let trades = deletion.trades.iter().map(|trade| (Named::from(trade), None));
    trades.chain(deletion.missed.iter().map(|missed| (Named::from(missed), Some(t!("assistant.missed_mark")))))
}

/// The question before a deletion.
fn delete_card(assistant: Assistant, id: u64, deletion: &Deletion, state: &DeleteState) -> impl IntoElement {
    let count = deletion.count();
    let more = count.saturating_sub(NAMED);
    let line = match state {
        DeleteState::Deleted(count) => Some(muted(plural!(*count, "assistant.deleted", n = count))),
        DeleteState::Kept => Some(muted(t!("assistant.kept"))),
        DeleteState::Failed(error) => Some(error_note(error.clone())),
        DeleteState::Asked | DeleteState::Busy => None,
    };
    let waits = matches!(state, DeleteState::Asked | DeleteState::Busy | DeleteState::Failed(_));
    let idle = *state != DeleteState::Busy;
    note()
        .child(bold(plural!(count, "assistant.delete.question", n = count)))
        .child(
            view()
                .gap_1()
                .children(deletion_lines(deletion).take(NAMED).map(|(named, kind)| {
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(text(named.symbol).text_sm().text_color(move || theme().foreground))
                        .child(side_chip(named.side))
                        .children(kind.map(|kind| chip(kind, Tone::Neutral)))
                        .child(muted(named.when))
                        .children(named.account.map(muted))
                }))
                .when(more > 0, |v| v.child(muted(plural!(more, "assistant.delete.more", n = more)))),
        )
        .children(line)
        .when(waits, |v| {
            v.child(muted(t!("assistant.delete.hint"))).child(
                view()
                    .flex_row()
                    .gap_2()
                    .child(action_when(
                        t!("common.delete"),
                        Variant::Destructive,
                        move || idle,
                        move || {
                            assistant.delete(id);
                        },
                    ))
                    .child(action_when(
                        t!("assistant.delete.keep"),
                        Variant::Secondary,
                        move || idle,
                        move || {
                            assistant.keep(id);
                        },
                    )),
            )
        })
}

/// Where the message is written: its pictures, its text, and the button that sends or stops.
fn composer(assistant: Assistant) -> impl IntoElement {
    let talk = assistant.talk;
    // With the keyboard elsewhere on the page; in the text box its own paste says it.
    on_key_with("mod+v", KeyOptions { pass_through: true, ..KeyOptions::default() }, move |_| paste(assistant));
    let busy = computed(move || talk.is_busy());
    view()
        .gap_2()
        .child(
            view()
                .gap_2()
                .p_3()
                .rounded(move || theme().radius)
                .border_1()
                .border_color(move || theme().input)
                .bg(move || theme().card)
                .child(dynamic(move || {
                    let shots = talk.shots.get();
                    (!shots.is_empty()).then(|| {
                        untracked(|| {
                            view().flex_row().flex_wrap().gap_2().children(shots.into_iter().enumerate().map(
                                |(at, taken)| {
                                    let path = taken.path.clone();
                                    shot(taken.path, SMALL_SHOT).child(
                                        view()
                                            .absolute()
                                            .top_1()
                                            .right_1()
                                            .rounded(px(4.0))
                                            .bg(move || theme().card)
                                            .child(remove_mark(t!("assistant.remove_image", n = at + 1), move || {
                                                talk.remove_shot(&path);
                                            })),
                                    )
                                },
                            ))
                        })
                    })
                }))
                .child(
                    view()
                        .flex_row()
                        .items_end()
                        .gap_2()
                        .child(icon_action(Icon::Image, t!("assistant.attach"), Variant::Ghost, move || {
                            pick(assistant);
                        }))
                        .child(message_box(
                            t!("assistant.message"),
                            t!("assistant.message.placeholder"),
                            move || talk.draft.get(),
                            move |typed| talk.draft.set(typed.to_owned()),
                            move || assistant.send(),
                            move || paste(assistant),
                        ))
                        .child(dynamic(move || {
                            let busy = busy.get();
                            untracked(|| {
                                if busy {
                                    icon_action(Icon::Stop, t!("assistant.stop"), Variant::Secondary, move || {
                                        assistant.stop();
                                    })
                                    .into_element()
                                } else {
                                    icon_action_when(
                                        Icon::Send,
                                        t!("assistant.send"),
                                        Variant::Primary,
                                        move || talk.has_draft(),
                                        move || assistant.send(),
                                    )
                                    .into_element()
                                }
                            })
                        })),
                ),
        )
        .child(dynamic(move || {
            talk.unfit.get().map(|unfit| {
                error_note(match unfit {
                    Unfit::Unreadable => t!("assistant.unfit.unreadable"),
                    Unfit::TooMany => t!("assistant.unfit.too_many"),
                })
            })
        }))
        .child(footer(assistant))
}

/// Who answers and on whose bill, and that a reading of a picture is to be checked.
fn footer(assistant: Assistant) -> impl IntoElement {
    let who = computed(move || assistant.answering());
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(muted(move || match who.get() {
            Some((Service::ChatGpt, model)) => t!("assistant.footer.chatgpt", model = model),
            Some((Service::OpenAi, model)) => t!("assistant.footer.openai", model = model),
            Some((Service::Gemini, model)) => t!("assistant.footer.gemini", model = model),
            None => String::new(),
        }))
        .child(dynamic(move || {
            matches!(who.get(), Some((Service::ChatGpt, _)))
                .then(|| untracked(|| link(t!("assistant.chatgpt.usage"), || drop(open_url(PLAN_USAGE_URL)))))
        }))
        .child(muted(t!("assistant.check_figures")))
}
