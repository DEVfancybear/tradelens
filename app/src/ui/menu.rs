//! The menu a right click opens: a short list of what can be done with what is under the pointer.
//!
//! It is a layer of the window's root, as [`super::modal`] is: [`host`] is mounted once in the shell,
//! and [`open`] shows a menu at a point of the window. `nsh_base::context_menu()` cannot serve a
//! `data_table`: the table hears the right click itself (it knows the row), so nothing around it does.
//!
//! A press outside closes the menu and goes on to what it lands on, so a right click on another row
//! opens that row's menu at once instead of only closing this one.

use std::rc::Rc;

use nsh_base::{MenuEvent, menu, menu_item, menu_separator, theme};
use nsh_core::prelude::*;

use super::{
    icons::{Icon, icon},
    motion,
};

/// The width of a menu: its longest row and a shortcut beside it.
const WIDTH: f32 = 208.0;

/// The size of an item's icon.
const ITEM_ICON: f32 = 15.0;

/// One line of a menu.
#[derive(Clone)]
pub(crate) struct MenuAction {
    glyph: Icon,
    label: SharedString,
    destructive: bool,
    run: Rc<dyn Fn()>,
}

impl MenuAction {
    /// A line that reads `label` after `glyph` and runs `run` when it is chosen.
    pub(crate) fn new(glyph: Icon, label: impl Into<SharedString>, run: impl Fn() + 'static) -> Self {
        Self { glyph, label: label.into(), destructive: false, run: Rc::new(run) }
    }

    /// The line in the ink of an action that deletes, set apart from the ones before it.
    pub(crate) fn destructive(self) -> Self {
        Self { destructive: true, ..self }
    }
}

/// A menu on screen: where it was asked for, what it is about and its lines.
#[derive(Clone)]
struct Shown {
    /// Which opening this is: a menu asked for again, even at the same point, is another one.
    turn: u64,
    at: Point<Points>,
    actions: Rc<[MenuAction]>,
    /// Told once the menu is gone, however it went.
    on_close: Rc<dyn Fn()>,
}

impl PartialEq for Shown {
    fn eq(&self, other: &Self) -> bool {
        self.turn == other.turn
    }
}

/// The menu on screen, if any, and how many have been opened.
#[derive(Clone, Default)]
struct Current {
    turns: u64,
    shown: Option<Shown>,
}

/// Shows `actions` at `at` (a point of the window), in place of the menu on screen. `on_close` runs once
/// it is gone; nothing shows when there is nothing to choose.
pub(crate) fn open(at: Point<Points>, actions: Vec<MenuAction>, on_close: impl Fn() + 'static) {
    if actions.is_empty() {
        return;
    }
    close();
    global::<Current>().update(|current| {
        current.turns += 1;
        current.shown = Some(Shown { turn: current.turns, at, actions: actions.into(), on_close: Rc::new(on_close) });
    });
}

/// Takes the menu off the screen, if there is one.
pub(crate) fn close() {
    let current = global::<Current>();
    let Some(shown) = current.with_untracked(|current| current.shown.clone()) else { return };
    current.update(|current| current.shown = None);
    (shown.on_close)();
}

/// Whether a menu is on screen now (not tracked).
pub(crate) fn is_open() -> bool {
    global::<Current>().with_untracked(|current| current.shown.is_some())
}

/// The layer the menu shows in, mounted once in the shell.
pub(crate) fn host() -> impl IntoElement {
    let current = global::<Current>();
    let shown = computed(move || current.with(|current| current.shown.clone()));
    dynamic(move || shown.get().map(|shown| untracked(|| layer(&shown))))
}

/// The menu itself, hung on a point: an anchor of no size that takes no pointer.
fn layer(shown: &Shown) -> impl IntoElement + use<> {
    let turn = shown.turn;
    let anchor = view().size(px(1.0)).pointer_events(PointerEvents::None).accessibility_elements_hidden(true);
    let mut lines: Vec<AnyElement> = Vec::with_capacity(shown.actions.len() + 1);
    for (at, action) in shown.actions.iter().enumerate() {
        if action.destructive && at > 0 {
            lines.push(menu_separator().h(px(1.0)).my_1().bg(move || theme().border).into_element());
        }
        lines.push(line(action).into_element());
    }
    view().absolute().left(shown.at.x).top(shown.at.y).size(px(1.0)).child(
        menu()
            .open(true)
            // The press goes on to what it lands on; the menu hears of it as a cancel, and closes.
            .close_on_press_outside(false)
            .on_open_change(move |event: &MenuEvent| {
                let gone = matches!(event, MenuEvent::Cancel | MenuEvent::OpenChange(false, _));
                let current = global::<Current>();
                let mine = current.with_untracked(|c| c.shown.as_ref().is_some_and(|shown| shown.turn == turn));
                if gone && mine {
                    close();
                }
            })
            .popup_style(|s| {
                s.w(px(WIDTH))
                    .p_1()
                    .rounded(move || theme().radius)
                    .border_1()
                    .border_color(move || theme().border)
                    .bg(move || theme().popover)
                    .shadow_md()
            })
            .trigger(anchor)
            .children(lines),
    )
}

fn line(action: &MenuAction) -> impl IntoElement + use<> {
    let destructive = action.destructive;
    let ink = move || if destructive { theme().destructive } else { theme().popover_foreground };
    let glyph_ink = move || if destructive { theme().destructive } else { theme().muted_foreground };
    let run = Rc::clone(&action.run);
    menu_item()
        .destructive(destructive)
        .accessibility_label(action.label.clone())
        .on_select(move || run())
        .cursor_pointer()
        .flex_row()
        .items_center()
        .gap_2()
        .px_2()
        .h(px(32.0))
        .rounded(px(6.0))
        .transition_colors()
        .duration(motion::feedback)
        .hover(|s| s.bg(move || theme().accent))
        .focus(|s| s.bg(move || theme().accent))
        .child(icon(action.glyph, ITEM_ICON).text_color(glyph_ink))
        .child(text(action.label.clone()).text_sm().number_of_lines(1).text_color(ink))
}
