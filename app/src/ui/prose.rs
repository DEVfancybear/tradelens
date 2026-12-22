//! Text the AI assistant wrote: paragraphs and lists, that can be selected and copied.
//!
//! The models are asked for plain sentences and "- " lists, and still mark words in Markdown now and
//! then. Only what a journal needs of it is read, and nothing of it is a link or a picture: a text that
//! came over the network must not make the app fetch what it names.

use nsh_base::theme;
use nsh_core::prelude::*;

/// A line of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    kind: Kind,
    text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Kind {
    Plain,
    Title,
    /// An item of a list, with what stands before it: a dot or its number.
    Item(String),
}

/// The lines of `written`, without Markdown's marks. Empty lines only part paragraphs.
fn lines(written: &str) -> Vec<Line> {
    written
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.chars().all(|c| "-*_`".contains(c)))
        .map(|line| {
            let of = |kind, text: &str| Line { kind, text: text.replace("**", "").replace('`', "").trim().to_owned() };
            let title = line.trim_start_matches('#');
            if title.len() < line.len() && title.starts_with(' ') {
                return of(Kind::Title, title);
            }
            if let Some(item) = ["- ", "* ", "• "].iter().find_map(|mark| line.strip_prefix(mark)) {
                return of(Kind::Item("•".to_owned()), item);
            }
            match line.split_once(". ") {
                Some((number, item)) if number.len() <= 2 && number.chars().all(|c| c.is_ascii_digit()) => {
                    of(Kind::Item(format!("{number}.")), item)
                }
                _ => of(Kind::Plain, line),
            }
        })
        .collect()
}

/// The lines of a text still being written, without a mark at its end whose words have not come: it
/// would show for a moment as what it is not.
fn lines_so_far(written: &str) -> Vec<Line> {
    let mut lines = lines(written.trim_end_matches(['*', '`', '#']));
    lines.pop_if(|last| last.kind == Kind::Plain && last.text.chars().all(|c| c.is_ascii_digit() || c == '.'));
    lines
}

/// `written` as a column of paragraphs and lists.
pub fn prose(written: &str) -> impl IntoElement + use<> {
    view().gap_2().selectable(true).children(lines(written).into_iter().map(|line| line_view(line.kind, line.text)))
}

/// [`prose`] of a text still being written: only the line that grows is laid out again.
pub fn prose_so_far(written: impl Fn() -> String + 'static) -> impl IntoElement {
    let lines = computed(move || lines_so_far(&written()));
    view().gap_2().selectable(true).child(each(
        move || lines.get().into_iter().enumerate().collect::<Vec<_>>(),
        |(at, line)| (*at, line.kind.clone()),
        |row, _| {
            let kind = row.with_untracked(|(_, line)| line.kind.clone());
            line_view(kind, move || row.with(|(_, line)| line.text.clone()))
        },
    ))
}

fn line_view(kind: Kind, line: impl IntoReactive<SharedString>) -> AnyElement {
    let body = text(line).text_sm().selectable(true).text_color(move || theme().foreground);
    match kind {
        Kind::Plain => body.into_element(),
        Kind::Title => body.font_weight(FontWeight::SEMIBOLD).into_element(),
        Kind::Item(mark) => view()
            .flex_row()
            .gap_2()
            .child(text(mark).text_sm().text_color(move || theme().muted_foreground))
            .child(body.flex_1().min_w(px(0.0)))
            .into_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Line {
        Line { kind: Kind::Plain, text: text.to_owned() }
    }

    fn item(mark: &str, text: &str) -> Line {
        Line { kind: Kind::Item(mark.to_owned()), text: text.to_owned() }
    }

    #[test]
    fn paragraphs_and_lists_lose_their_marks() {
        let written = "## Tuần này\n\nBạn **lời 3.2R** ở `XAUUSD`.\n---\n- Setup A: 60%\n* Setup B\n1. Giữ kỷ luật\n2024. không phải mục";
        assert_eq!(
            lines(written),
            [
                Line { kind: Kind::Title, text: "Tuần này".to_owned() },
                plain("Bạn lời 3.2R ở XAUUSD."),
                item("•", "Setup A: 60%"),
                item("•", "Setup B"),
                item("1.", "Giữ kỷ luật"),
                plain("2024. không phải mục"),
            ]
        );
    }

    #[test]
    fn a_mark_waits_for_its_words_while_the_text_is_written() {
        for (so_far, shown) in [
            ("Ba lệnh:\n1.", vec![plain("Ba lệnh:")]),
            ("Ba lệnh:\n1. Vàng", vec![plain("Ba lệnh:"), item("1.", "Vàng")]),
            ("Ba lệnh:\n-", vec![plain("Ba lệnh:")]),
            ("Ba lệnh:\n##", vec![plain("Ba lệnh:")]),
            ("Lời **3.2R*", vec![plain("Lời 3.2R")]),
            ("Lời 12", vec![plain("Lời 12")]),
        ] {
            assert_eq!(lines_so_far(so_far), shown, "{so_far:?}");
        }
    }

    #[test]
    fn a_negative_figure_is_not_an_item_and_a_hash_not_a_title() {
        assert_eq!(lines("-3.2R\n#1 là vàng"), [plain("-3.2R"), plain("#1 là vàng")]);
    }
}
