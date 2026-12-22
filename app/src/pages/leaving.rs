//! Leaving a page with something typed in it: what stands between the trader and losing it.
//!
//! A page that can save by itself does so before it is left ([`save_first`]). A form that is only saved on
//! purpose (a trade typed by hand, a playbook) cannot, for it may not even be complete: the trader is asked
//! ([`ask_when`]).

use nsh_core::prelude::*;

use crate::{
    nav::{self, Onward},
    ui::controls::{confirm_then, root_owner},
};

/// While the form being built is on screen, asks before it is left when `typed` says that something in it is
/// not saved. Its own Cancel does not ask: it says what it does. Call while building.
pub(super) fn ask_when(typed: impl Fn() -> bool + 'static) {
    let ask = question();
    nav::before_leaving(move |onward| if typed() { ask(onward) } else { onward() });
}

/// While the page being built is on screen, `save` stores what is `dirty` before the page is left, and goes on
/// once it is stored. After a save that `failed` (the page says why), asks instead: a journal that cannot be
/// written must not keep the trader on its page. Call while building.
pub(super) fn save_first(
    dirty: impl Fn() -> bool + 'static,
    failed: impl Fn() -> bool + 'static,
    save: impl Fn(Onward) + 'static,
) {
    let ask = question();
    nav::before_leaving(move |onward| {
        if !dirty() {
            onward();
        } else if failed() {
            ask(onward);
        } else {
            save(onward);
        }
    });
}

/// The question whether to leave without saving.
fn question() -> impl Fn(Onward) + 'static {
    // The root's task: the form may be built again, or gone, before the trader answers.
    let asker = root_owner();
    move |onward| {
        confirm_then(asker, t!("shell.leave.title"), t!("shell.leave.said"), t!("shell.leave.confirm"), onward);
    }
}
