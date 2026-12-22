//! Rows that are picked from a list and a small table of figures: the playbook's list and its
//! breakdown by grade, the missed trades and their breakdown by reason.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::motion;

/// A pickable card in a list: `content` inside a frame that is outlined while `selected`.
/// `label` is what screen readers say and what tests press.
pub(crate) fn list_item(
    label: impl Into<SharedString>,
    selected: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
    content: impl IntoElement,
) -> impl IntoElement {
    button()
        .cursor_pointer()
        .on_press(on_press)
        .accessibility_label(label.into())
        .p_3()
        .gap_1()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.scale(motion::PRESS_SCALE))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .style_when(selected, |s| s.bg(move || theme().accent).border_color(move || theme().primary))
        .child(content)
}

/// Which side of its column a table cell's text sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Start,
    End,
}

/// A column of a [`mini_table`]: its heading and where its cells sit. One column takes the room that is
/// left, the first unless another [`grows`](Self::grows); the others are of a fixed width.
#[derive(Debug, Clone)]
pub(crate) struct Column {
    pub(crate) title: SharedString,
    pub(crate) side: Side,
    /// The column that grows: the narrowest it gets; another: its width. `None`: no minimum for the one
    /// that grows, [`CELL_WIDTH`] for the others.
    width: Option<f32>,
    grows: bool,
}

impl Column {
    pub(crate) fn start(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), side: Side::Start, width: None, grows: false }
    }

    pub(crate) fn end(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), side: Side::End, width: None, grows: false }
    }

    /// The column with its own width in points; for the one that grows, the narrowest it gets. It needs one
    /// when it holds a press target: left to shrink to nothing, its content ran under the next cell, which
    /// took its presses.
    pub(crate) fn width(self, points: f32) -> Self {
        Self { width: Some(points), ..self }
    }

    /// The column that takes the room that is left, in place of the first.
    pub(crate) fn grows(self) -> Self {
        Self { grows: true, ..self }
    }
}

/// Width of a column that has none of its own and does not grow, in points.
const CELL_WIDTH: f32 = 96.0;

/// A small table of `rows` of cells under the `columns`' headings: for a handful of rows that
/// need no scrolling or sorting. A row with fewer cells than there are columns leaves the rest empty.
pub(crate) fn mini_table(mut columns: Vec<Column>, rows: Vec<Vec<AnyElement>>) -> impl IntoElement {
    if !columns.iter().any(|c| c.grows)
        && let Some(first) = columns.first_mut()
    {
        first.grows = true;
    }
    let head = view().flex_row().items_center().gap_3().px_2().pb_2().children(columns.iter().map(|column| {
        cell(Some(column), text(column.title.clone()).text_xs().text_color(move || theme().muted_foreground))
    }));
    view().child(head).children(rows.into_iter().map(move |row| {
        view()
            .flex_row()
            .items_center()
            .gap_3()
            .px_2()
            .min_h(px(40.0))
            .border_t_1()
            .border_color(move || theme().border)
            .children(row.into_iter().enumerate().map(|(at, content)| cell(columns.get(at), content)))
    }))
}

/// One cell of `column`: one column grows, the others have a width; its side places the content.
fn cell(column: Option<&Column>, content: impl IntoElement) -> View {
    let cell = view().flex_row().items_center().child(content);
    let width = column.and_then(|c| c.width);
    let cell = if column.is_some_and(|c| c.grows) {
        cell.flex_1().min_w(px(width.unwrap_or(0.0)))
    } else {
        // A cell never draws over its neighbour: what does not fit is cut (a chip shrinks to an
        // ellipsis). The one that grows is left uncut, so a button there keeps its focus ring.
        cell.overflow_hidden().w(px(width.unwrap_or(CELL_WIDTH)))
    };
    match column.map_or(Side::Start, |c| c.side) {
        Side::Start => cell.justify_start(),
        Side::End => cell.justify_end(),
    }
}
