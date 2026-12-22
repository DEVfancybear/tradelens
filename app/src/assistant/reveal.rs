//! The pace an answer is shown at while it is written.
//!
//! A service sends its answer in bursts, and lines shown as they come would jerk. What has come is shown
//! a few words per frame instead, the faster the more of it waits.

use std::time::Duration;

/// How long what waits would take to be shown at the pace of the moment, in milliseconds: long enough to
/// bridge the gap between two bursts, short enough to stay close behind the service.
const BEHIND: usize = 300;
/// The same once the whole answer has come: nothing is left to bridge.
const BEHIND_WHOLE: usize = 100;

/// An answer as it comes in.
#[derive(Debug, Default)]
pub(super) struct Draft {
    pub(super) text: String,
    /// Nothing more comes.
    pub(super) is_whole: bool,
}

/// How far a [`Draft`] is shown.
#[derive(Debug, Default)]
pub(super) struct Reveal {
    /// In bytes of its text.
    reached: usize,
}

impl Reveal {
    /// How much of `draft` waits to be shown, in bytes. A draft shorter than what was shown is another
    /// answer, shown from its start.
    pub(super) fn waiting(&mut self, draft: &Draft) -> usize {
        if self.reached > draft.text.len() {
            self.reached = 0;
        }
        draft.text.len() - self.reached
    }

    /// Goes on for the time `elapsed`, and gives what of `draft` shows now: whole words, so that none
    /// starts on one line and moves to the next as it grows.
    pub(super) fn advance<'draft>(&mut self, draft: &'draft Draft, elapsed: Duration) -> &'draft str {
        let waiting = self.waiting(draft);
        let elapsed = usize::try_from(elapsed.as_millis()).unwrap_or(usize::MAX);
        let behind = if draft.is_whole { BEHIND_WHOLE } else { BEHIND };
        self.reached += (waiting.saturating_mul(elapsed) / behind).max(1).min(waiting);
        let text = draft.text.as_str();
        if draft.is_whole && self.reached == text.len() {
            return text;
        }
        let shown = &text[..text.floor_char_boundary(self.reached)];
        shown.rfind(char::is_whitespace).map_or("", |end| &shown[..end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    /// What has come of an answer still being sent.
    fn part(text: &str) -> Draft {
        Draft { text: text.to_owned(), is_whole: false }
    }

    fn whole(text: &str) -> Draft {
        Draft { is_whole: true, ..part(text) }
    }

    #[test]
    fn a_burst_is_shown_over_many_frames_in_whole_words() {
        let burst = part(&"Lệnh đẹp nhất tuần này ".repeat(20));
        let mut reveal = Reveal::default();
        let mut before = 0;
        let mut frames = 0;
        while reveal.waiting(&burst) > 0 {
            let shown = reveal.advance(&burst, FRAME);
            assert!(burst.text[shown.len()..].starts_with(' ') || shown.is_empty(), "a whole word: {shown:?}");
            let grown = shown.len() - before;
            assert!(grown < burst.text.len() / 10, "{grown} bytes at once");
            before = shown.len();
            frames += 1;
        }
        assert!(frames > 30, "shown in {frames} frames");
    }

    #[test]
    fn the_end_of_an_answer_shows_once_nothing_more_comes() {
        let mut reveal = Reveal::default();
        let long = Duration::from_secs(1);
        assert_eq!(reveal.advance(&part("Tuần này lời 3."), long), "Tuần này lời", "3.2R may follow");
        assert_eq!(reveal.advance(&whole("Tuần này lời 3.2R"), long), "Tuần này lời 3.2R");
    }

    #[test]
    fn a_whole_answer_does_not_keep_the_trader_waiting() {
        let answer = whole(&"một hai ba bốn ".repeat(200));
        let mut reveal = Reveal::default();
        let frames = std::iter::from_fn(|| (reveal.waiting(&answer) > 0).then(|| reveal.advance(&answer, FRAME).len()));
        let frames = frames.count();
        assert!(frames < 60, "within a second: {frames} frames");
    }

    #[test]
    fn another_answer_starts_from_its_beginning() {
        let mut reveal = Reveal::default();
        let first = whole("Để mình xem nhật ký của bạn.");
        assert_eq!(reveal.advance(&first, Duration::MAX), first.text);
        assert_eq!(reveal.waiting(&Draft::default()), 0);
        let second = part("Tháng này bạn có 12 lệnh, lời 4.5R.");
        assert_eq!(reveal.waiting(&second), second.text.len());
    }
}
