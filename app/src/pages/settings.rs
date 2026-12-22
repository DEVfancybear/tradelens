//! Cài đặt: appearance, the clock times are shown on, the language, where the data lives, the keyboard shortcuts and updates. Design: `docs/design/screens/settings.html`.
//!
//! Every choice is a setting of the database (`Db::set_setting`), so it survives restarts and
//! travels with the data file.

use nsh_base::theme;
use nsh_core::prelude::*;
use tradelens_core::{Db, DbError, catalog::FieldScope, i18n::Lang, time::TimeDisplay};

use super::assistant_settings::assistant_card;
use crate::{
    assistant::assistant,
    i18n, nav,
    store::{Reading, query, writer},
    ui::{
        controls::{Choice, Variant, action, action_when, link, segmented, select_value},
        forms::{setting_row, switch_row},
        parts::{card, error_line, page},
    },
    update::{Auto, Install, Phase, VERSION, repository_url, updater},
    zone::TIME_DISPLAY_KEY,
};

/// The settings key of the look the trader chose.
const APPEARANCE_KEY: &str = "appearance";

/// The keys of the app, as the design lists them: the key of what they do in `locales/`, and the chord.
const SHORTCUTS: &[(&str, &str)] = &[
    ("settings.shortcuts.search", "Ctrl+K"),
    ("settings.shortcuts.manual_entry", "Ctrl+N"),
    ("settings.shortcuts.next_trade", "J / K"),
    ("settings.shortcuts.save_form", "Ctrl+Enter"),
    ("settings.shortcuts.switch_page", "Ctrl+1…9"),
    ("settings.shortcuts.history", "Alt+← / →"),
    ("settings.shortcuts.sync_now", "Ctrl+Shift+S"),
];

/// The three looks the trader picks from.
const APPEARANCES: &[Appearance] = &[Appearance::Dark, Appearance::Light, Appearance::System];

/// The two clocks the trader picks from.
const CLOCKS: &[TimeDisplay] = &[TimeDisplay::Local, TimeDisplay::Server];

fn appearance_label(appearance: Appearance) -> String {
    match appearance {
        Appearance::Dark => t!("settings.look.dark"),
        Appearance::Light => t!("settings.look.light"),
        Appearance::System => t!("settings.look.system"),
    }
}

fn appearance_key(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Dark => "dark",
        Appearance::Light => "light",
        Appearance::System => "system",
    }
}

/// The look stored as `text`; anything else follows the system.
fn parse_appearance(text: &str) -> Appearance {
    match text.trim() {
        "dark" => Appearance::Dark,
        "light" => Appearance::Light,
        _ => Appearance::System,
    }
}

fn clock_label(clock: TimeDisplay) -> String {
    match clock {
        TimeDisplay::Local => t!("settings.clock.local"),
        TimeDisplay::Server => t!("settings.clock.server"),
    }
}

/// A file size as the data card says it: `18.4 MB`, `120 KB`.
fn size_text(bytes: u64) -> String {
    const KB: u64 = 1_024;
    const MB: u64 = KB * KB;
    let whole = |unit: u64| u32::try_from(bytes / (unit / 10)).map_or(f64::from(u32::MAX), f64::from) / 10.0;
    if bytes >= MB { format!("{:.1} MB", whole(MB)) } else { format!("{} KB", bytes.div_ceil(KB)) }
}

/// What the page shows of the stored settings.
#[derive(Debug, Clone, PartialEq, Default)]
struct Stored {
    appearance: String,
    time_display: String,
    /// The data file and its size, when the data is in a file.
    file: Option<(String, u64)>,
}

fn read_settings(db: &Db) -> Result<Stored, DbError> {
    Ok(Stored {
        appearance: db.setting(APPEARANCE_KEY)?.unwrap_or_default(),
        time_display: db.setting(TIME_DISPLAY_KEY)?.unwrap_or_default(),
        file: db.path().map(|path| {
            let size = std::fs::metadata(path).map_or(0, |m| m.len());
            (path.display().to_string(), size)
        }),
    })
}

/// Keeps the window in the look the trader chose: call it once, where the app starts. A change
/// made in the settings is shown at once and the saved choice brings it back on the next run.
pub(crate) fn follow_appearance() {
    let saved = query(|db, _| db.setting(APPEARANCE_KEY));
    effect(move || {
        if let Some(value) = saved.value() {
            set_color_scheme(parse_appearance(value.as_deref().unwrap_or_default()));
        }
    });
}

pub(crate) fn settings() -> impl IntoElement {
    let stored = query(|db, _| read_settings(db));
    let write = writer();
    let error = signal(None::<String>);
    let looks = signal(Appearance::System);
    let clock = signal(TimeDisplay::Local);
    // A memo: a read of the database that brings the same settings must not put back the choice the
    // trader has just made, before its own write is read.
    let latest = computed(move || stored.value());
    effect(move || {
        if let Some(read) = latest.get() {
            batch(|| {
                looks.set(parse_appearance(&read.appearance));
                clock.set(TimeDisplay::parse(&read.time_display));
            });
        }
    });
    let remember = move |key: &'static str, value: String| {
        write.run(move |db: &mut Db| db.set_setting(key, &value), move |result| error.set(result.err()));
    };
    // The design's two columns. Its shortcuts are on the right, but most of its left cards are not
    // built yet: they stand on the left, and go where the design has them once the assistant is on and
    // its choices make the left column the longer one (see the design README's table).
    let assistant = assistant();
    let left_is_long = computed(move || assistant.is_on());
    let shortcuts = move |here: bool| dynamic(move || (left_is_long.get() == here).then(|| untracked(shortcuts_card)));
    page(
        t!("settings.title"),
        t!("settings.summary"),
        view().gap_6().child(dynamic(move || error.get().or_else(|| stored.error()).map(error_line))).child(
            view()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap_6()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(520.0))
                        .gap_6()
                        .child(appearance_card(looks, remember))
                        .child(time_card(clock, remember))
                        .child(assistant_card())
                        .child(shortcuts(false)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(320.0))
                        .max_w(px(384.0))
                        .gap_6()
                        .child(data_card(stored))
                        .child(forms_card())
                        .child(shortcuts(true))
                        .child(about_card()),
                ),
        ),
    )
}

fn appearance_card(
    looks: Signal<Appearance>,
    remember: impl Fn(&'static str, String) + Copy + 'static,
) -> impl IntoElement {
    card(
        t!("settings.appearance"),
        setting_row(
            t!("settings.color_mode"),
            Some(t!("settings.color_mode.hint")),
            segmented(
                t!("settings.color_mode"),
                APPEARANCES,
                appearance_label,
                move || looks.get(),
                move |next| {
                    looks.set(next);
                    set_color_scheme(next);
                    remember(APPEARANCE_KEY, appearance_key(next).to_owned());
                },
            ),
        ),
    )
}

/// The clock times are shown on, and the language of the app's text (the design's "Ngôn ngữ").
fn time_card(clock: Signal<TimeDisplay>, remember: impl Fn(&'static str, String) + Copy + 'static) -> impl IntoElement {
    let language = i18n::picker();
    card(
        t!("settings.time"),
        view()
            .child(setting_row(
                t!("settings.clock"),
                Some(t!("settings.clock.hint")),
                segmented(
                    t!("settings.clock"),
                    CLOCKS,
                    clock_label,
                    move || clock.get(),
                    move |next| {
                        clock.set(next);
                        remember(TIME_DISPLAY_KEY, next.key().to_owned());
                    },
                ),
            ))
            .child(setting_row(
                t!("settings.language"),
                Some(t!("settings.language.hint")),
                // Each language is named in itself, whatever the window's language.
                select_value(
                    t!("settings.language"),
                    || Lang::ALL.iter().map(|lang| Choice::new(lang.key(), lang.name())).collect(),
                    || i18n::language().key().into(),
                    move |next| language.choose(Lang::parse(&next)),
                ),
            )),
    )
}

/// Where the data file is.
fn data_card(stored: Reading<Stored>) -> impl IntoElement {
    let file = move || stored.value().and_then(|s| s.file.clone());
    card(
        t!("settings.data"),
        view()
            .gap_3()
            .child(
                view().gap_1().child(text(t!("settings.data.file")).text_sm().font_weight(FontWeight::MEDIUM)).child(
                    text(move || match file() {
                        Some((path, size)) => format!("{path} · {}", size_text(size)),
                        None => t!("settings.data.in_memory"),
                    })
                    .text_xs()
                    .font_family(crate::ui::theme::mono)
                    .text_color(move || theme().muted_foreground),
                ),
            )
            .child(action_when(
                t!("settings.data.open_folder"),
                Variant::Secondary,
                move || file().is_some(),
                move || {
                    if let Some((path, _)) = file() {
                        let folder = std::path::Path::new(&path).parent().map(std::path::Path::to_path_buf);
                        if let Some(folder) = folder {
                            drop(reveal_path(folder));
                        }
                    }
                },
            )),
    )
}

/// The way to the form editor.
fn forms_card() -> impl IntoElement {
    card(
        t!("settings.forms"),
        view()
            .gap_3()
            .child(text(t!("settings.forms.hint")).text_xs().text_color(move || theme().muted_foreground))
            .child(view().flex_row().child(action(t!("settings.forms.open"), Variant::Secondary, || {
                nav::open_form_editor(FieldScope::Trade);
            }))),
    )
}

fn shortcuts_card() -> impl IntoElement {
    card(
        t!("settings.shortcuts"),
        view().children(SHORTCUTS.iter().map(|&(what, keys)| {
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                // A point less than the design's 8, for the one row more it has here.
                .py(px(7.0))
                .border_b_1()
                .border_color(move || theme().border)
                // Beside its keys, not over them: in the narrower column on the right a long one wraps.
                .child(text(t!(what)).text_sm().flex_1().min_w(px(0.0)))
                .child(
                    text(keys)
                        .text_xs()
                        .font_family(crate::ui::theme::mono)
                        .text_color(move || theme().muted_foreground),
                )
        })),
    )
}

/// The version, where its update stands and the way to the project: the design's "Về TradeLens",
/// with the buttons that check now and restart into a downloaded version.
fn about_card() -> impl IntoElement {
    let update = updater();
    let state = update.state;
    let busy = computed(move || state.get().busy());
    let ready = computed(move || matches!(state.get().phase, Phase::Ready(_)));
    let from_source = computed(move || state.get().install == Install::FromSource);
    card(
        t!("settings.about"),
        view()
            .gap_3()
            .child(
                view()
                    .gap_1()
                    .child(text(format!("TradeLens {VERSION}")).text_sm().font_weight(FontWeight::SEMIBOLD))
                    .child(text(move || state.get().status()).text_xs().text_color(move || theme().muted_foreground))
                    .child(dynamic(move || {
                        from_source.get().then(|| {
                            text(t!("settings.about.from_source"))
                                .text_xs()
                                .text_color(move || theme().muted_foreground)
                        })
                    })),
            )
            .child(switch_row(
                t!("settings.about.auto_update"),
                Some(t!("settings.about.auto_update.hint")),
                move || state.get().settings.auto(),
                move |on| update.set_auto(if on { Auto::On } else { Auto::Off }),
            ))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(action_when(
                        t!("settings.about.check"),
                        Variant::Secondary,
                        move || !busy.get(),
                        move || update.check(),
                    ))
                    .child(dynamic(move || {
                        ready.get().then(|| {
                            action(t!("settings.about.restart"), Variant::Primary, move || {
                                update.restart();
                            })
                        })
                    })),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_3()
                    .child(link(t!("settings.about.source"), || drop(open_url(repository_url()))))
                    .child(link(t!("settings.about.notes"), move || drop(open_url(state.get_untracked().notes_page()))))
                    .child(link(t!("settings.about.report_bug"), || {
                        drop(open_url(format!("{}/issues", repository_url())));
                    })),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_round_trips_and_unknown_follows_the_system() {
        for look in APPEARANCES {
            assert_eq!(parse_appearance(appearance_key(*look)), *look);
        }
        assert_eq!(parse_appearance(""), Appearance::System);
        assert_eq!(parse_appearance("sepia"), Appearance::System);
    }

    #[test]
    fn sizes_read_in_kilobytes_and_megabytes() {
        assert_eq!(size_text(512), "1 KB");
        assert_eq!(size_text(120 * 1_024), "120 KB");
        assert_eq!(size_text(18 * 1_024 * 1_024 + 450 * 1_024), "18.4 MB");
    }

    #[test]
    fn the_stored_settings_are_read_back() {
        let mut db = Db::in_memory().expect("a memory database opens");
        let empty = read_settings(&db).expect("reads");
        assert_eq!(empty.appearance, "");
        assert_eq!(empty.file, None, "a memory database has no file");
        db.set_setting(APPEARANCE_KEY, "light").expect("stored");
        db.set_setting(TIME_DISPLAY_KEY, "server").expect("stored");
        let read = read_settings(&db).expect("reads");
        assert_eq!(parse_appearance(&read.appearance), Appearance::Light);
        assert_eq!(TimeDisplay::parse(&read.time_display), TimeDisplay::Server);
    }
}
