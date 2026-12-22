//! Page layouts the screens share.

use nsh_base::theme;
use nsh_core::prelude::*;

/// The widths a main and a side column start from, and the narrowest they get before the side one drops below
/// the main one. With the gap they fit the 980 points a page has in the window the app opens with.
#[derive(Debug, Clone, Copy)]
struct Start {
    main: f32,
    side: f32,
}

/// Short cards beside the main ones.
const BESIDE_CARDS: Start = Start { main: 520.0, side: 300.0 };
/// A table beside them: its name and five figures need all the width a side column may have to stand on one line.
const BESIDE_TABLE: Start = Start { main: 510.0, side: SIDE_MAX };
const SIDE_MAX: f32 = 440.0;

/// A card whose title has something at its right (a switch, a link) on the same line.
pub(crate) fn titled_card(
    title: impl IntoReactive<SharedString>,
    trailing: impl IntoElement,
    body: impl IntoElement,
) -> impl IntoElement {
    view()
        .p_5()
        .gap_3()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    text(title).text_sm().font_weight(FontWeight::SEMIBOLD).text_color(move || theme().card_foreground),
                )
                .child(trailing),
        )
        .child(body)
}

/// A main column and a side column, side by side; the side one wraps under the main one when
/// the window is narrow. The columns stack their children with the page's card spacing.
pub(crate) fn columns(main: impl IntoElement, side: impl IntoElement) -> impl IntoElement {
    columns_from(BESIDE_CARDS, main, side)
}

/// [`columns`] whose side one is wide enough for the table of a breakdown.
pub(crate) fn columns_beside_table(main: impl IntoElement, side: impl IntoElement) -> impl IntoElement {
    columns_from(BESIDE_TABLE, main, side)
}

/// The columns start from widths of their own and share out what is left. Widths that came from their texts
/// would put the side cards under the main ones in the language whose texts are longer.
fn columns_from(start: Start, main: impl IntoElement, side: impl IntoElement) -> impl IntoElement {
    let column = |grow: f32, width: f32| view().flex_grow(grow).basis(px(width)).min_w(px(width)).gap_6();
    view()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap_6()
        .child(column(3.0, start.main).child(main))
        .child(column(1.0, start.side).max_w(px(SIDE_MAX)).child(side))
}
