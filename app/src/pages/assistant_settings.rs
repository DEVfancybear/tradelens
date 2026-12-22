//! The card "Trợ lý AI" of the settings: turning the assistant on, the service that answers and the
//! access to it, the model, and what of the journal it may see.

use nsh_base::theme;
use nsh_core::{LiveRegion, prelude::*};
use tradelens_cloud::ai::{Effort, Service};

use crate::{
    assistant::{Assistant, Config, Notice, Phase, Switch, assistant},
    ui::{
        chips::{Tone, chip},
        controls::{
            Choice, Variant, action, action_when, confirm_then, link, root_owner, secret_field, segmented, select_value,
        },
        forms::{setting_row, switch_control, switch_row},
        parts::{card_with_control, error_note, warning_banner},
    },
};

/// Where a trader sees how much of their ChatGPT plan is left.
pub(super) const PLAN_USAGE_URL: &str = "https://chatgpt.com/settings/usage";

/// Where a trader makes an API key.
fn key_page(service: Service) -> &'static str {
    match service {
        Service::Gemini => "https://aistudio.google.com/apikey",
        Service::OpenAi | Service::ChatGpt => "https://platform.openai.com/api-keys",
    }
}

pub(super) fn service_label(service: Service) -> String {
    match service {
        Service::ChatGpt => t!("assistant.service.chatgpt"),
        Service::OpenAi => t!("assistant.service.openai"),
        Service::Gemini => t!("assistant.service.gemini"),
    }
}

/// The choice that leaves the level of thinking to the model.
const MODELS_OWN: &str = "default";

fn effort_label(effort: Effort) -> String {
    match effort {
        Effort::Minimal => t!("assistant.effort.minimal"),
        Effort::Low => t!("assistant.effort.low"),
        Effort::Medium => t!("assistant.effort.medium"),
        Effort::High => t!("assistant.effort.high"),
        Effort::XHigh => t!("assistant.effort.xhigh"),
        Effort::Max => t!("assistant.effort.max"),
    }
}

fn hint(line: impl IntoReactive<SharedString>) -> Text {
    text(line).text_xs().text_color(move || theme().muted_foreground)
}

pub(crate) fn assistant_card() -> impl IntoElement {
    let assistant = assistant();
    let is_on = computed(move || assistant.is_on());
    card_with_control(
        t!("assistant.title"),
        t!("assistant.on.hint"),
        switch_control(t!("assistant.on"), move || is_on.get(), move |on| assistant.turn(Switch::from(on))),
        dynamic(move || is_on.get().then(|| untracked(|| choices(assistant)))),
    )
}

/// What there is to choose once the assistant is on.
fn choices(assistant: Assistant) -> impl IntoElement {
    let service = computed(move || {
        assistant.config.with(|config| config.as_ref().map_or(Service::ChatGpt, |config| config.service))
    });
    let shares = move |pick: fn(tradelens_core::assistant::Share) -> bool| {
        move || assistant.config.with(|config| config.as_ref().is_some_and(|config| pick(config.share)))
    };
    view()
        .child(setting_row(
            t!("assistant.service"),
            Some(t!("assistant.service.hint")),
            segmented(
                t!("assistant.service"),
                &Service::ALL,
                service_label,
                move || service.get(),
                move |next| assistant.use_service(next),
            ),
        ))
        .child(dynamic(move || {
            let service = service.get();
            untracked(|| match service {
                Service::ChatGpt => plan_access(assistant).into_element(),
                Service::OpenAi | Service::Gemini => key_access(assistant, service).into_element(),
            })
        }))
        .child(model_row(assistant))
        .child(notice_line(assistant))
        .child(effort_row(assistant))
        .child(switch_row(
            t!("assistant.share_notes"),
            Some(t!("assistant.share_notes.hint")),
            shares(|share| share.notes),
            move |on| assistant.share_notes(Switch::from(on)),
        ))
        .child(switch_row(
            t!("assistant.share_money"),
            Some(t!("assistant.share_money.hint")),
            shares(|share| share.money),
            move |on| assistant.share_money(Switch::from(on)),
        ))
        .child(hint(t!("assistant.sends")).pt_3())
}

/// Signing in with ChatGPT, to use what the trader's plan includes.
fn plan_access(assistant: Assistant) -> impl IntoElement {
    let email = computed(move || assistant.keys.with(|keys| keys.as_ref().and_then(|keys| keys.chatgpt.clone())));
    let known = computed(move || assistant.keys.with(Option::is_some));
    let phase = computed(move || assistant.phase.get());
    let owner = root_owner();
    view().py_3().gap_2().border_b_1().border_color(move || theme().border).child(dynamic(move || {
        let (email, phase) = (email.get(), phase.get());
        if !known.get() {
            return None;
        }
        Some(untracked(|| match (phase, email) {
            (Phase::SigningIn, _) => view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap_1()
                        .child(hint(t!("assistant.chatgpt.waiting")))
                        // OpenAI keeps some refusals on its own page (an organization that shuts apps out): the
                        // browser never comes back, and the app can only wait.
                        .child(hint(t!("assistant.chatgpt.waiting.stuck"))),
                )
                .child(action(t!("common.cancel"), Variant::Secondary, move || assistant.cancel_sign_in()))
                .into_element(),
            (_, Some(email)) => view()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .child(chip(email, Tone::Primary))
                        .child(link(t!("assistant.chatgpt.usage"), || drop(open_url(PLAN_USAGE_URL))))
                        .child(action_when(
                            t!("assistant.chatgpt.sign_out"),
                            Variant::Ghost,
                            move || assistant.phase.get() == Phase::Idle,
                            move || {
                                confirm_then(
                                    owner,
                                    t!("assistant.chatgpt.sign_out.title"),
                                    t!("assistant.chatgpt.sign_out.body"),
                                    t!("assistant.chatgpt.sign_out"),
                                    move || assistant.sign_out(),
                                );
                            },
                        )),
                )
                .child(hint(t!("assistant.chatgpt.using_plan")))
                .into_element(),
            (_, None) => view()
                .gap_2()
                .child(view().flex_row().child(action(
                    t!("assistant.chatgpt.sign_in"),
                    Variant::Secondary,
                    move || {
                        assistant.sign_in();
                    },
                )))
                .child(hint(t!("assistant.chatgpt.about")))
                .into_element(),
        }))
    }))
}

/// The API key of a service.
fn key_access(assistant: Assistant, service: Service) -> impl IntoElement {
    let has_key = computed(move || assistant.keys.with(|keys| keys.as_ref().map(|keys| keys.has(service))));
    let typed = signal(String::new());
    let owner = root_owner();
    let label = t!("assistant.key", service = service_label(service));
    view()
        .py_3()
        .gap_2()
        .border_b_1()
        .border_color(move || theme().border)
        .child(dynamic(move || {
            let has_key = has_key.get()?;
            let label = label.clone();
            Some(untracked(|| {
                if has_key {
                    return view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(hint(t!("assistant.key.saved")).flex_1().min_w(px(0.0)))
                        .child(action(t!("assistant.key.forget"), Variant::Ghost, move || {
                            confirm_then(
                                owner,
                                t!("assistant.key.forget.title"),
                                t!("assistant.key.forget.body"),
                                t!("assistant.key.forget"),
                                move || assistant.forget_key(),
                            );
                        }))
                        .into_element();
                }
                view()
                    .gap_2()
                    .child(
                        view()
                            .flex_row()
                            .gap_2()
                            .child(view().flex_1().min_w(px(0.0)).child(secret_field(
                                label,
                                t!("assistant.key.placeholder"),
                                move || typed.get(),
                                move |text| typed.set(text.to_owned()),
                            )))
                            .child(action_when(
                                t!("assistant.key.save"),
                                Variant::Secondary,
                                move || typed.with(|key| !key.trim().is_empty()),
                                move || {
                                    let key = typed.get_untracked().trim().to_owned();
                                    typed.set(String::new());
                                    assistant.save_key(key);
                                },
                            )),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .child(link(t!("assistant.key.get"), move || drop(open_url(key_page(service)))))
                            .child(hint(t!("assistant.key.where"))),
                    )
                    .into_element()
            }))
        }))
        .when(service == Service::Gemini, |v| v.child(warning_banner(t!("assistant.gemini.free"))))
        .when(service == Service::OpenAi, |v| v.child(hint(t!("assistant.openai.billing"))))
}

/// The model, among those the service offered when it was last asked, and the button that asks.
fn model_row(assistant: Assistant) -> impl IntoElement {
    let model = computed(move || {
        assistant.config.with(|config| config.as_ref().map(|config| (config.service, config.model())))
    });
    let choices = move || {
        let Some((service, chosen)) = model.get() else { return Vec::new() };
        let offered = assistant.models.with(|all| {
            all.iter().find(|(known, _)| *known == service).map_or_default(|(_, models)| {
                models.iter().map(|m| Choice::new(m.id.clone(), m.name.clone())).collect::<Vec<_>>()
            })
        });
        if offered.is_empty() { vec![Choice::new(chosen.clone(), chosen)] } else { offered }
    };
    setting_row(
        t!("assistant.model"),
        Some(t!("assistant.model.hint")),
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(select_value(
                t!("assistant.model"),
                choices,
                move || model.get().map_or_default(|(_, model)| model.into()),
                move |next| assistant.use_model(next.to_string()),
            ))
            .child(action_when(
                t!("assistant.check"),
                Variant::Secondary,
                move || assistant.is_ready() && assistant.phase.get() == Phase::Idle,
                move || assistant.check(),
            )),
    )
}

/// How long the model thinks, among the levels it takes; nothing for a model that takes none.
fn effort_row(assistant: Assistant) -> impl IntoElement {
    let has_levels = computed(move || !assistant.efforts().is_empty());
    let chosen = move || assistant.config.with(|config| config.as_ref().and_then(Config::effort));
    let choices = move || {
        let own = Choice::new(MODELS_OWN, t!("assistant.effort.default"));
        let levels = assistant.efforts().into_iter().map(|effort| Choice::new(effort.key(), effort_label(effort)));
        std::iter::once(own).chain(levels).collect::<Vec<_>>()
    };
    dynamic(move || {
        has_levels.get().then(|| {
            untracked(|| {
                setting_row(
                    t!("assistant.effort"),
                    Some(t!("assistant.effort.hint")),
                    select_value(
                        t!("assistant.effort"),
                        choices,
                        move || chosen().map_or(MODELS_OWN, Effort::key).into(),
                        move |next| assistant.use_effort(Effort::parse(&next)),
                    ),
                )
            })
        })
    })
}

/// How the last sign-in, key or check went.
fn notice_line(assistant: Assistant) -> impl IntoElement {
    dynamic(move || {
        if assistant.phase.get() == Phase::Checking {
            return Some(view().pt_3().child(hint(t!("assistant.checking"))));
        }
        let line = match assistant.notice.get()? {
            Notice::Works(count) => text(t!("assistant.works", n = count))
                .text_xs()
                .text_color(crate::ui::theme::profit)
                .accessibility_live_region(|| LiveRegion::Polite),
            Notice::SignOutUnconfirmed => error_note(t!("assistant.chatgpt.sign_out.unconfirmed")),
            Notice::Failed(failure) => error_note(failure.to_string()),
            Notice::NotStored(error) => error_note(error),
        };
        Some(view().pt_3().child(line))
    })
}
