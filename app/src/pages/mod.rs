//! One module per screen; [`page`] picks the one of a route.

use nsh_core::prelude::*;

use crate::nav::Route;

mod account_picker;
mod account_trades;
mod accounts;
mod analytics;
mod assistant;
mod assistant_settings;
mod assistant_text;
mod calendar;
mod catalog_tags;
mod cloud;
mod dashboard;
mod data_sources;
pub(crate) mod entry_plan;
pub(crate) mod form_editor;
mod journal;
mod leaving;
pub(crate) mod manual_entry;
mod missed;
mod mt5_connect;
mod news;
mod playbook;
pub(crate) mod position;
mod review;
pub(crate) mod search;
mod settings;
pub(crate) mod share;
mod trade_detail;
mod trade_menu;
mod trades;

pub(crate) use settings::follow_appearance;

pub(crate) fn page(route: Route) -> AnyElement {
    match route {
        Route::Dashboard => dashboard::dashboard().into_element(),
        Route::Trades => trades::trades().into_element(),
        Route::Calendar => calendar::calendar().into_element(),
        Route::News => news::news_page().into_element(),
        Route::Analytics => analytics::analytics().into_element(),
        Route::Journal => journal::journal().into_element(),
        Route::Review => review::review().into_element(),
        Route::Missed => missed::missed().into_element(),
        Route::Assistant => assistant::assistant_page().into_element(),
        Route::Playbook => playbook::playbook().into_element(),
        Route::Accounts => accounts::accounts().into_element(),
        Route::DataSources => data_sources::data_sources().into_element(),
        Route::Cloud => cloud::cloud().into_element(),
        Route::Settings => settings::settings().into_element(),
    }
}
