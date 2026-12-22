//! Where the trader has been: the places the back and forward buttons go to.

use tradelens_core::TradeKey;

use super::Route;

/// How many places are kept behind: more than anyone goes back through.
const LIMIT: usize = 64;

/// Something to go back to: a page, or the page of a trade over it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Place {
    pub(super) route: Route,
    pub(super) trade: Option<TradeKey>,
}

/// The places behind the one on screen and, after going back, those ahead of it; the nearest is last.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct History {
    behind: Vec<Place>,
    ahead: Vec<Place>,
}

impl History {
    /// The trader goes from `here` to a place of their choosing: `here` is one step back, and what was
    /// ahead is gone, as in a browser.
    pub(super) fn leave(&mut self, here: Place) {
        self.ahead.clear();
        if self.behind.last() != Some(&here) {
            self.behind.push(here);
        }
        if self.behind.len() > LIMIT {
            self.behind.remove(0);
        }
    }

    /// The nearest place behind that `exists`, `here` being one step ahead of it afterwards. Places that are
    /// gone (a trade deleted meanwhile) are dropped on the way. `None`: there is nowhere to go back to.
    pub(super) fn back(&mut self, here: Place, exists: &dyn Fn(&Place) -> bool) -> Option<Place> {
        step(&mut self.behind, &mut self.ahead, here, exists)
    }

    /// The same, the other way.
    pub(super) fn forward(&mut self, here: Place, exists: &dyn Fn(&Place) -> bool) -> Option<Place> {
        step(&mut self.ahead, &mut self.behind, here, exists)
    }
}

fn step(from: &mut Vec<Place>, onto: &mut Vec<Place>, here: Place, exists: &dyn Fn(&Place) -> bool) -> Option<Place> {
    while let Some(place) = from.pop() {
        if place != here && exists(&place) {
            onto.push(here);
            return Some(place);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(route: Route) -> Place {
        Place { route, trade: None }
    }

    fn trade(position_id: i64) -> Place {
        let key = TradeKey { account_id: 1, position_id, segment: 0 };
        Place { route: Route::Trades, trade: Some(key) }
    }

    fn any(_: &Place) -> bool {
        true
    }

    #[test]
    fn back_and_forward_walk_the_places_in_order() {
        let mut history = History::default();
        history.leave(page(Route::Dashboard));
        history.leave(page(Route::Trades));
        assert_eq!(history.back(trade(7), &any), Some(page(Route::Trades)));
        assert_eq!(history.back(page(Route::Trades), &any), Some(page(Route::Dashboard)));
        assert_eq!(history.back(page(Route::Dashboard), &any), None, "the first page has nothing behind it");
        assert_eq!(history.forward(page(Route::Dashboard), &any), Some(page(Route::Trades)));
        assert_eq!(history.forward(page(Route::Trades), &any), Some(trade(7)));
        assert_eq!(history.forward(trade(7), &any), None);
    }

    #[test]
    fn a_new_place_drops_what_was_ahead() {
        let mut history = History::default();
        history.leave(page(Route::Dashboard));
        assert_eq!(history.back(page(Route::Trades), &any), Some(page(Route::Dashboard)));
        history.leave(page(Route::Dashboard));
        assert_eq!(history.forward(page(Route::Calendar), &any), None);
        assert_eq!(history.back(page(Route::Calendar), &any), Some(page(Route::Dashboard)));
    }

    #[test]
    fn a_trade_deleted_meanwhile_is_passed_over() {
        let mut history = History::default();
        history.leave(page(Route::Dashboard));
        history.leave(trade(7));
        let gone = trade(7);
        assert_eq!(history.back(page(Route::Trades), &|place| *place != gone), Some(page(Route::Dashboard)));
    }

    #[test]
    fn the_places_kept_are_bounded() {
        let mut history = History::default();
        for position in 0..200 {
            history.leave(trade(position));
        }
        let mut steps = 0;
        let mut here = page(Route::Trades);
        while let Some(place) = history.back(here.clone(), &any) {
            here = place;
            steps += 1;
        }
        assert_eq!(steps, LIMIT);
        assert_eq!(here, trade(200 - i64::try_from(LIMIT).expect("a small count")));
    }
}
