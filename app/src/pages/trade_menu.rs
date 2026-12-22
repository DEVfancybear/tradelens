//! What a right click on a trade offers, in every table of trades: the same things as the buttons of its
//! page, without opening it first.

use nsh_core::prelude::*;

use super::{
    share::{self, ShareTarget},
    trade_detail,
};
use crate::{
    nav,
    snapshot::TradeRow,
    store::{Writer, writer},
    ui::{
        controls::{confirm_then, root_owner},
        icons::Icon,
        menu::MenuAction,
    },
};

/// Makes the menu of a trade. A `Copy` handle of what its actions need; take it while building a page.
#[derive(Clone, Copy)]
pub(super) struct TradeMenu {
    asker: Owner,
    write: Writer,
    /// Where a deletion that failed is said.
    failure: Signal<Option<String>>,
}

impl TradeMenu {
    pub(super) fn new(failure: Signal<Option<String>>) -> Self {
        Self { asker: root_owner(), write: writer(), failure }
    }

    /// What can be done with `row`: only what its page offers for such a trade.
    pub(super) fn actions(self, row: &TradeRow) -> Vec<MenuAction> {
        let key = row.key().clone();
        let mut actions = vec![{
            let key = key.clone();
            MenuAction::new(Icon::Journal, t!("trades.menu.open"), move || nav::show_trade(key.clone()))
        }];
        if row.origin.is_editable() {
            let key = key.clone();
            actions.push(MenuAction::new(Icon::Edit, t!("trade_detail.edit"), move || {
                nav::open_edit_trade(key.clone());
            }));
        }
        if row.trade.is_closed() {
            let key = key.clone();
            actions.push(MenuAction::new(Icon::Share, t!("trade_detail.share"), move || {
                share::open(ShareTarget::Trade(key.clone()));
            }));
        }
        let (symbol, origin) = (row.trade.symbol.clone(), row.origin);
        actions.push(
            MenuAction::new(Icon::Trash, t!("trade_detail.delete"), move || {
                let (title, said) = trade_detail::delete_question(1, &symbol, origin);
                let key = key.clone();
                confirm_then(self.asker, title, said, t!("trade_detail.delete"), move || {
                    self.failure.try_set(None);
                    trade_detail::delete_trades(self.write, vec![key], move |result| {
                        if let Err(error) = result {
                            self.failure.try_set(Some(error));
                        }
                    });
                });
            })
            .destructive(),
        );
        actions
    }
}
