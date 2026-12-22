//! The routes: one page shows at a time, chosen in the sidebar, by a shortcut or by going back.
//!
//! What the trader does to leave a page (the sidebar, a shortcut, the search, going back) goes through
//! [`leave`], so that a page with something typed in it saves it, or asks, first ([`before_leaving`]). A page
//! that has already seen to its edits goes on with [`go`], [`show_trade`] and the others directly.

use std::rc::Rc;

use nsh_core::prelude::*;
use tradelens_core::{TradeKey, catalog::FieldScope};

use crate::ui::icons::Icon;

mod history;

use history::{History, Place};

/// A screen of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum Route {
    #[default]
    Dashboard,
    Trades,
    Calendar,
    News,
    Analytics,
    Journal,
    Review,
    Missed,
    Assistant,
    Playbook,
    Accounts,
    DataSources,
    Cloud,
    Settings,
}

/// A group of routes in the sidebar.
pub(crate) struct Section {
    /// The key of its title in `locales/`.
    pub(crate) title: &'static str,
    pub(crate) routes: &'static [Route],
}

/// The routes of the trading group, in the sidebar's order: Ctrl+1 opens the first, Ctrl+2 the second…
pub(crate) const TRADING: &[Route] = &[
    Route::Dashboard,
    Route::Trades,
    Route::Calendar,
    Route::News,
    Route::Analytics,
    Route::Journal,
    Route::Review,
    Route::Missed,
    Route::Assistant,
];

pub(crate) const SECTIONS: &[Section] = &[
    Section { title: "shell.section.trading", routes: TRADING },
    Section { title: "shell.section.strategy", routes: &[Route::Playbook] },
    Section { title: "shell.section.manage", routes: &[Route::Accounts, Route::DataSources, Route::Cloud] },
    Section { title: "shell.section.system", routes: &[Route::Settings] },
];

impl Route {
    /// The route's name, as the sidebar shows it.
    pub(crate) fn label(self) -> String {
        match self {
            Self::Dashboard => t!("nav.dashboard"),
            Self::Trades => t!("nav.trades"),
            Self::Calendar => t!("nav.calendar"),
            Self::News => t!("nav.news"),
            Self::Analytics => t!("nav.analytics"),
            Self::Journal => t!("nav.journal"),
            Self::Review => t!("nav.review"),
            Self::Missed => t!("nav.missed"),
            Self::Assistant => t!("nav.assistant"),
            Self::Playbook => t!("nav.playbook"),
            Self::Accounts => t!("nav.accounts"),
            Self::DataSources => t!("nav.data_sources"),
            Self::Cloud => t!("nav.cloud"),
            Self::Settings => t!("nav.settings"),
        }
    }

    /// The sidebar's icon for the route.
    pub(crate) fn icon(self) -> Icon {
        match self {
            Self::Dashboard => Icon::Dashboard,
            Self::Trades => Icon::Trades,
            Self::Calendar => Icon::Calendar,
            Self::News => Icon::Bell,
            Self::Analytics => Icon::Analytics,
            Self::Journal => Icon::Journal,
            Self::Review => Icon::Review,
            Self::Missed => Icon::Missed,
            Self::Assistant => Icon::Assistant,
            Self::Playbook => Icon::Playbook,
            Self::Accounts => Icon::Accounts,
            Self::DataSources => Icon::DataSources,
            Self::Cloud => Icon::Cloud,
            Self::Settings => Icon::Settings,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Current(Route);

/// The route shown (tracked where it is read).
pub(crate) fn current() -> Route {
    global::<Current>().get().0
}

/// Shows a route; a trade's page open over the trades list closes.
pub(crate) fn go(route: Route) {
    visit(Place { route, trade: None });
}

/// What a press in the sidebar and its shortcut do: shows `route`, once the page on screen has seen to what
/// was typed in it. Nothing happens on the page that is already there.
pub(crate) fn open(route: Route) {
    if is_covered() || here() != (Place { route, trade: None }) {
        leave(move || go(route));
    }
}

/// The place on screen now (not tracked).
fn here() -> Place {
    Place { route: global::<Current>().get_untracked().0, trade: global::<OpenTrade>().get_untracked().0 }
}

/// Puts `place` on screen, with nothing open over it.
fn arrive(place: Place) {
    batch(|| {
        global::<OpenTrade>().set(OpenTrade(place.trade));
        global::<EditTrade>().set(EditTrade(None));
        global::<FormEditor>().set(FormEditor(None));
        global::<ManualEntry>().set(ManualEntry(false));
        global::<Current>().set(Current(place.route));
    });
}

/// Goes to `place`, one step ahead of the place on screen.
fn visit(place: Place) {
    let from = here();
    batch(|| {
        if from != place {
            global::<History>().update(|history| history.leave(from));
        }
        arrive(place);
    });
}

/// Goes back to the page before this one: what is open over the page (a form) closes first, as its Cancel
/// does. `exists` says which trades are still there; the page of one deleted meanwhile is passed over.
pub(crate) fn back(exists: impl Fn(&TradeKey) -> bool + 'static) {
    if is_covered() { leave(|| arrive(here())) } else { step(History::back, exists) }
}

/// Whether a form is open over the page or the trade on screen (not tracked).
fn is_covered() -> bool {
    global::<ManualEntry>().get_untracked().0
        || global::<EditTrade>().get_untracked().0.is_some()
        || global::<FormEditor>().get_untracked().0.is_some()
}

/// Goes forward again, after [`back`].
pub(crate) fn forward(exists: impl Fn(&TradeKey) -> bool + 'static) {
    step(History::forward, exists);
}

/// A step of the history: `History::back` or `History::forward`.
type Walk = fn(&mut History, Place, &dyn Fn(&Place) -> bool) -> Option<Place>;

fn step(walk: Walk, exists: impl Fn(&TradeKey) -> bool + 'static) {
    let history = global::<History>();
    let next = move || {
        let mut walked = history.get_untracked();
        walk(&mut walked, here(), &|place: &Place| place.trade.as_ref().is_none_or(&exists))
            .map(|place| (walked, place))
    };
    // With nowhere to go the page stays, and is not asked about what was typed in it.
    if next().is_none() {
        return;
    }
    leave(move || {
        if let Some((walked, place)) = next() {
            batch(|| {
                history.set(walked);
                arrive(place);
            });
        }
    });
}

/// Going on to where the trader wants to go.
pub(crate) type Onward = Box<dyn FnOnce()>;

/// What a page does before it is left: it saves or asks, then runs what it is given (or does not).
#[derive(Clone)]
struct Leaving(Rc<dyn Fn(Onward)>);

/// What the page on screen does before it is left, with the number of the registration it came with.
#[derive(Clone, Default)]
struct Guard {
    registered: u64,
    leaving: Option<(u64, Leaving)>,
}

/// While the current owner lives, [`leave`] hands what comes next to `leaving` instead of running it: a page
/// with something typed in it saves it, or asks, then goes on. Call while building.
pub(crate) fn before_leaving(leaving: impl Fn(Onward) + 'static) {
    let guard = global::<Guard>();
    let mine = guard.with_untracked(|guard| guard.registered) + 1;
    guard.set(Guard { registered: mine, leaving: Some((mine, Leaving(Rc::new(leaving)))) });
    // The page that takes its place may have registered before this one is disposed.
    cleanup(move || {
        guard.update(|guard| {
            if guard.leaving.as_ref().is_some_and(|(number, _)| *number == mine) {
                guard.leaving = None;
            }
        });
    });
}

/// Leaves the page on screen, once it has seen to what was typed in it, and runs `onward`.
pub(crate) fn leave(onward: impl FnOnce() + 'static) {
    let leaving = global::<Guard>().with_untracked(|guard| guard.leaving.as_ref().map(|(_, leaving)| leaving.clone()));
    match leaving {
        Some(Leaving(leaving)) => leaving(Box::new(onward)),
        None => onward(),
    }
}

/// The trade whose page is open over the trades list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct OpenTrade(Option<TradeKey>);

/// The trade whose page is open (tracked where it is read).
pub(crate) fn open_trade() -> Option<TradeKey> {
    global::<OpenTrade>().get().0
}

/// Opens a trade's page over the trades list, from any route.
pub(crate) fn show_trade(key: TradeKey) {
    visit(Place { route: Route::Trades, trade: Some(key) });
}

/// Closes the trade's page: back to the trades list.
pub(crate) fn close_trade() {
    visit(Place { trade: None, ..here() });
}

/// The trade whose facts are being edited over its page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct EditTrade(Option<TradeKey>);

/// The trade being edited (tracked where it is read); its page is open under the form.
pub(crate) fn edit_trade() -> Option<TradeKey> {
    global::<EditTrade>().get().0
}

/// Opens the form that edits the facts of a trade over the trade's page.
pub(crate) fn open_edit_trade(key: TradeKey) {
    batch(|| {
        show_trade(key.clone());
        global::<EditTrade>().set(EditTrade(Some(key)));
    });
}

/// Closes the edit form: the trade's page shows again.
pub(crate) fn close_edit_trade() {
    global::<EditTrade>().set(EditTrade(None));
}

/// The form editor open over the current page, with the form it starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct FormEditor(Option<FieldScope>);

/// The form the editor is open on (tracked where it is read); `None` while it is closed.
pub(crate) fn form_editor() -> Option<FieldScope> {
    global::<FormEditor>().get().0
}

/// Opens "Tuỳ biến form" over whatever page is showing, on the tab of `scope`. Closing it
/// shows that page again.
pub(crate) fn open_form_editor(scope: FieldScope) {
    global::<FormEditor>().set(FormEditor(Some(scope)));
}

/// Closes the form editor.
pub(crate) fn close_form_editor() {
    global::<FormEditor>().set(FormEditor(None));
}

/// Whether the manual entry form is open over the trades list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ManualEntry(bool);

/// Whether the manual entry form is open (tracked where it is read).
pub(crate) fn manual_entry_open() -> bool {
    global::<ManualEntry>().get().0
}

/// Opens the manual entry form over the trades list, from any route.
pub(crate) fn open_manual_entry() {
    batch(|| {
        go(Route::Trades);
        global::<ManualEntry>().set(ManualEntry(true));
    });
}

/// Closes the manual entry form: back to the trades list.
pub(crate) fn close_manual_entry() {
    global::<ManualEntry>().set(ManualEntry(false));
}

/// A day's note the search or the calendar asked the journal to show: the day and the account whose note
/// it is (`None`: the note of all accounts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct JournalDay(Option<(chrono::NaiveDate, Option<i64>)>);

/// Shows the day journal on `day` (of `account_id`, `None` for all accounts).
pub(crate) fn show_journal_day(day: chrono::NaiveDate, account_id: Option<i64>) {
    batch(|| {
        global::<JournalDay>().set(JournalDay(Some((day, account_id))));
        go(Route::Journal);
    });
}

/// The day the search or the calendar asked the journal to show, until [`take_journal_day`] clears it
/// (tracked where it is read).
pub(crate) fn requested_journal_day() -> Option<(chrono::NaiveDate, Option<i64>)> {
    global::<JournalDay>().get().0
}

/// Clears the request once the journal has shown the day.
pub(crate) fn take_journal_day() {
    global::<JournalDay>().set(JournalDay(None));
}
