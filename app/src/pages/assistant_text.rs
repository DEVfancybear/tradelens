//! The card of a text the assistant writes on request: the summary of a period on the review page, the
//! comment on a trade's page. The text goes nowhere until the trader puts it in their own notes.

use nsh_base::theme;
use nsh_core::{LiveRegion, prelude::*};

use super::assistant::missing_text;
use crate::{
    assistant::{
        Assistant, Missing, assistant,
        compose::{About, Written},
    },
    nav::{self, Route},
    ui::{
        chips::{Tone, chip},
        controls::{Variant, action, link},
        parts::{card, error_note},
        prose::prose,
    },
};

/// What is on the card.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Shown {
    /// Something is missing before the assistant can write.
    NotReady(Missing),
    Blank,
    Text(Written),
}

/// The card named `title` of the text about `about`: `hint` says what it is, `create` is the button that
/// asks for it, and `insert` the one that hands it to `on_insert`.
pub(super) fn text_card(
    title: String,
    hint: String,
    about: Memo<About>,
    create: String,
    insert: String,
    on_insert: impl Fn(String) + Copy + 'static,
) -> impl IntoElement {
    let assistant = assistant();
    let shown = computed(move || {
        assistant
            .missing()
            .map_or_else(|| assistant.written(&about.get()).map_or(Shown::Blank, Shown::Text), Shown::NotReady)
    });
    let write = move || assistant.compose(about.get_untracked());
    let muted = |line: String| text(line).text_xs().text_color(move || theme().muted_foreground);
    card(
        title,
        view().child(dynamic(move || {
            let shown = shown.get();
            let ask = |label: String| view().flex_row().child(action(label, Variant::Secondary, write));
            let about_it = || text(hint.clone()).text_sm().text_color(move || theme().muted_foreground);
            untracked(|| {
                let v = view().gap_3();
                match shown {
                    Shown::NotReady(missing) => v
                        .child(view().flex_row().child(chip(missing_text(missing).0, Tone::Neutral)))
                        .child(about_it())
                        .child(
                            view().flex_row().child(link(t!("assistant.open_settings"), || nav::go(Route::Settings))),
                        ),
                    Shown::Blank => v.child(about_it()).child(muted(sent(assistant))).child(ask(create.clone())),
                    Shown::Text(Written::Busy) => {
                        v.child(muted(t!("assistant.writing")).accessibility_live_region(|| LiveRegion::Polite))
                    }
                    Shown::Text(Written::Nothing) => v.child(muted(t!("assistant.nothing"))),
                    Shown::Text(Written::Failed(failure)) => {
                        v.child(error_note(failure.to_string())).child(ask(t!("assistant.again")))
                    }
                    Shown::Text(Written::Done { text, model }) => {
                        let (written, insert) = (text.clone(), insert.clone());
                        v.child(prose(&text)).child(muted(t!("assistant.disclaimer", model = model))).child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .gap_2()
                                .child(action(insert, Variant::Secondary, move || on_insert(written.clone())))
                                .child(action(t!("assistant.rewrite"), Variant::Ghost, write)),
                        )
                    }
                }
            })
        })),
    )
}

/// What is sent for a text, as the settings have it.
fn sent(assistant: Assistant) -> String {
    let share = assistant.config.with_untracked(|config| config.as_ref().map_or_default(|config| config.share));
    let mut parts = vec![t!("assistant.sent.figures")];
    if share.notes {
        parts.push(t!("assistant.sent.notes"));
    }
    if share.money {
        parts.push(t!("assistant.sent.money"));
    }
    t!("assistant.sent", what = parts.join(", "))
}
