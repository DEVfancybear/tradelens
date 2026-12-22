//! Layout parts the pages share: the page frame, cards, stat tiles, property rows, empty
//! states and placeholders.

use nsh_base::theme;
use nsh_core::{FadingEdge, LiveRegion, prelude::*};

use super::{
    chips::Tone,
    icons::{Icon, icon},
    motion,
    theme::warning,
};

/// The fade at the ends of a scrolling area that has more beyond them, so that a row cut by the edge does
/// not read as the last one.
pub(crate) const MORE_BEYOND: FadingEdge = FadingEdge { start: Points(20.0), end: Points(20.0) };

/// The page's header: title, summary and the actions at the right.
fn header(
    title: impl Into<SharedString>,
    summary: impl IntoReactive<SharedString>,
    actions: impl IntoElement,
) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_4()
        .px_8()
        .pt_6()
        .pb_4()
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            view()
                .gap_1()
                .min_w(px(0.0))
                .child(text(title.into()).text_2xl().number_of_lines(1).font_weight(FontWeight::SEMIBOLD))
                .child(text(summary).text_sm().number_of_lines(1).text_color(move || theme().muted_foreground)),
        )
        .child(view().flex_row().flex_wrap().items_center().gap_3().child(actions))
}

/// A page: its title and summary over a scrolling body.
pub(crate) fn page(
    title: impl Into<SharedString>,
    summary: impl IntoReactive<SharedString>,
    body: impl IntoElement,
) -> impl IntoElement {
    page_with(title, summary, view(), body)
}

/// A page with actions beside its title and a summary that may change.
pub(crate) fn page_with(
    title: impl Into<SharedString>,
    summary: impl IntoReactive<SharedString>,
    actions: impl IntoElement,
    body: impl IntoElement,
) -> impl IntoElement {
    view()
        .flex_1()
        .bind_motion(&motion::page())
        .child(header(title, summary, actions))
        .child(scroll().flex_1().child(view().px_8().py_6().gap_6().child(body)))
}

/// A page whose body fills what is left under the header and scrolls itself (a long table).
pub(crate) fn page_fill(
    title: impl Into<SharedString>,
    summary: impl IntoReactive<SharedString>,
    actions: impl IntoElement,
    body: impl IntoElement,
) -> impl IntoElement {
    view()
        .flex_1()
        .bind_motion(&motion::page())
        .child(header(title, summary, actions))
        .child(view().flex_1().min_h(px(0.0)).px_8().pt_5().pb_6().gap_4().child(body))
}

/// A card with a title.
pub(crate) fn card(title: impl Into<SharedString>, body: impl IntoElement) -> impl IntoElement {
    card_frame().child(card_title(title)).child(body)
}

/// A card about something that is on or off as a whole: `control` turns it from beside the title, and
/// `hint` says what off means.
pub(crate) fn card_with_control(
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    control: impl IntoElement,
    body: impl IntoElement,
) -> impl IntoElement {
    let said = view()
        .flex_1()
        .min_w(px(0.0))
        .gap_1()
        .child(card_title(title))
        .child(text(hint.into()).text_xs().text_color(move || theme().muted_foreground));
    card_frame().child(view().flex_row().items_center().gap_4().child(said).child(control)).child(body)
}

fn card_frame() -> View {
    view()
        .p_5()
        .gap_3()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
}

fn card_title(title: impl Into<SharedString>) -> Text {
    text(title.into())
        .text_sm()
        .number_of_lines(1)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().card_foreground)
}

/// A headline number: its label over its value and a note. The value's colour follows its tone.
pub(crate) fn stat_tile(
    label: impl IntoReactive<SharedString>,
    value: impl Fn() -> (String, Tone) + Clone + 'static,
    note: impl Fn() -> String + 'static,
) -> impl IntoElement {
    view()
        .flex_1()
        .min_w(px(136.0))
        .p_4()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(tile_lines(label, value, note))
}

/// [`stat_tile`] that opens the trades behind its figure when pressed: a hand cursor and a fill on
/// hover say so. `name` is what screen readers call it; the label may follow the data (a figure in
/// money for one set of trades and in R for another). While `pressable` says no (nothing stands
/// behind the figure), it reads as a plain tile: no hand, no fill, no press.
pub(crate) fn stat_tile_button(
    name: impl Into<SharedString>,
    label: impl IntoReactive<SharedString>,
    value: impl Fn() -> (String, Tone) + Clone + 'static,
    note: impl Fn() -> String + 'static,
    pressable: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    nsh_base::button()
        .cursor_pointer()
        .on_press(on_press)
        .disabled(move || !pressable())
        .accessibility_label(name.into())
        .flex_1()
        .min_w(px(136.0))
        .p_4()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(|s| s.bg(move || theme().accent))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.cursor(nsh_core::Cursor::Default).bg(move || theme().card))
        .child(tile_lines(label, value, note))
}

/// The smallest share of its size a one-line figure shrinks to in a narrow box (a stat tile, a
/// calendar day, a table column): about the size of the label at its smallest, still read at a
/// glance. A figure that does not fit and does not shrink is cut after its sign (`+$399,703.50`
/// showed as `+`).
pub(crate) const FIGURE_MIN_SCALE: f32 = 0.5;

/// The label, the value and the note of a stat tile, one over the other.
fn tile_lines(
    label: impl IntoReactive<SharedString>,
    value: impl Fn() -> (String, Tone) + Clone + 'static,
    note: impl Fn() -> String + 'static,
) -> impl IntoElement {
    let shown = value.clone();
    view()
        .gap_1()
        .child(text(label).text_xs().number_of_lines(1).text_color(move || theme().muted_foreground))
        .child(
            text(move || shown().0)
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .font_family(super::theme::mono)
                .tabular_nums()
                .number_of_lines(1)
                // A figure wider than a narrow tile gets a smaller font, never a line cut after
                // its sign (`-$19,954.51` showed as `-`).
                .shrink_to_fit(FIGURE_MIN_SCALE)
                .text_color(move || match value().1 {
                    Tone::Profit => super::theme::profit(),
                    Tone::Loss => super::theme::loss(),
                    Tone::Neutral | Tone::Primary => theme().foreground,
                }),
        )
        .child(text(note).text_xs().number_of_lines(1).text_color(move || theme().muted_foreground))
}

/// A row of a property list: the property's name, then its control.
pub(crate) fn property_row(label: impl IntoReactive<SharedString>, control: impl IntoElement) -> impl IntoElement {
    view()
        .flex_row()
        .items_start()
        .gap_3()
        .min_h(px(34.0))
        .child(text(label).w(px(124.0)).pt_2().text_sm().text_color(move || theme().muted_foreground))
        .child(view().flex_1().min_w(px(0.0)).child(control))
}

/// Nothing to show yet: one line saying why and what to do about it.
pub(crate) fn empty_state(
    title: impl IntoReactive<SharedString>,
    hint: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .items_center()
        .justify_center()
        .gap_1()
        .py_10()
        // Its own ink, as the hint has: left to inherit, the title of the trades table's empty
        // slot (shown again after a filter) came out black on the dark theme.
        .child(text(title).text_sm().font_weight(FontWeight::MEDIUM).text_color(move || theme().foreground))
        .child(text(hint).text_sm().text_color(move || theme().muted_foreground))
}

/// A line of warning on a tinted ground: a rule about to be, or already, broken.
pub(crate) fn warning_banner(message: impl IntoReactive<SharedString>) -> impl IntoElement {
    view()
        .role(AccessibilityRole::Alert)
        .flex_row()
        .items_center()
        .gap_2()
        .p_3()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || warning().opacity(0.4))
        .bg(move || warning().opacity(0.12))
        .child(icon(Icon::Warning, 16.0).text_color(warning))
        .child(text(message).flex_1().text_xs().text_color(warning))
}

/// A line saying a save failed or a field is wrong, in the colour of loss. Screen readers read it
/// out at once when it shows (an assertive live region).
pub(crate) fn error_line(line: impl IntoReactive<SharedString>) -> Text {
    text(line).text_sm().text_color(super::theme::loss).accessibility_live_region(|| LiveRegion::Assertive)
}

/// [`error_line`] in the small size that sits under a control.
pub(crate) fn error_note(line: impl IntoReactive<SharedString>) -> Text {
    text(line).text_xs().text_color(super::theme::loss).accessibility_live_region(|| LiveRegion::Assertive)
}

/// A line telling the trader something to heed that is not a failure (a trade was saved and the form
/// is ready for the next one). Screen readers read it out when they are idle (a polite live region).
pub(crate) fn warning_line(line: impl IntoReactive<SharedString>) -> Text {
    text(line).text_sm().text_color(warning).accessibility_live_region(|| LiveRegion::Polite)
}

/// What a save is doing or has done ("Đang lưu…", "Đã lưu"), muted. The text changes in place, which
/// screen readers announce when they are idle (a polite live region); the caller sets the size.
pub(crate) fn save_status(status: impl IntoReactive<SharedString>) -> Text {
    text(status).text_color(move || theme().muted_foreground).accessibility_live_region(|| LiveRegion::Polite)
}
