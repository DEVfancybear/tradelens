//! The conversation with the assistant: what was said, the images sent, and what the assistant did to
//! the journal, with the buttons that take it back.
//!
//! It lives in memory only, under the root: it stays while the trader looks at other pages, and is gone
//! with the app or with "New conversation".

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nsh_core::prelude::*;
use tradelens_cloud::ai::{AiError, Answer, Ask, Image, Message, ToolCall, ToolResult};
use tradelens_core::assistant::{self, Change, Deletion, Effect, Picture, Subject};

use super::{
    Assistant, Moment, answered,
    reveal::{Draft, Reveal},
};
use crate::{store::data_changed, ui::motion};

/// How many times in a row the assistant may use its tools for one question.
const MAX_ROUNDS: usize = 16;
/// How often to look for more of an answer once all that has come is shown.
const LOOK_EVERY: Duration = Duration::from_millis(30);
/// The longest an answer that has come whole is still shown word by word: a hidden window draws no frame
/// that would show it further.
const LAST_WORDS: Duration = Duration::from_secs(1);
/// The largest image taken: more than any screenshot, less than what the services refuse.
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// How many images one message takes.
const MAX_IMAGES: usize = 8;

/// An image waiting to be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shot {
    /// Where it was picked, dropped or pasted from: what the thumbnail shows.
    pub(crate) path: PathBuf,
    bytes: Arc<[u8]>,
}

/// What of the images just given could not be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unfit {
    /// Not a picture, too large, or gone.
    Unreadable,
    TooMany,
}

/// Something in the conversation, in the order it happened.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub(crate) id: u64,
    pub(crate) what: What,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum What {
    Asked {
        text: String,
        shots: Vec<PathBuf>,
    },
    Said(String),
    /// The assistant stored something.
    Changed {
        change: Arc<Change>,
        state: ChangeState,
    },
    /// The assistant asks before it deletes.
    Deleting {
        deletion: Arc<Deletion>,
        state: DeleteState,
    },
    Failed(AiError),
    /// The trader stopped the question before it was answered.
    Stopped,
    /// The assistant no longer knows what is above this.
    Forgot(Forgot),
}

impl What {
    /// Whether this is how a question ended that got no answer.
    fn has_no_answer(&self) -> bool {
        matches!(self, Self::Failed(_) | Self::Stopped)
    }
}

/// Why the assistant was made to forget what was said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Forgot {
    /// The trader stopped sharing something its tools had told it.
    LessShared,
    /// Another service answers from now on.
    OtherService,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChangeState {
    Stored,
    Busy,
    Undone,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DeleteState {
    Asked,
    Busy,
    Deleted(usize),
    Kept,
    Failed(String),
}

/// What the assistant is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Doing {
    #[default]
    Nothing,
    /// Waiting for the service.
    Thinking,
    /// Reading or changing the journal.
    Working,
}

/// The conversation as the service is told it.
#[derive(Default)]
struct Told {
    messages: Vec<Message>,
    /// Every image sent, in order: the assistant names them by their number.
    pictures: Vec<Picture>,
    /// What the trader did with the cards since the last message.
    news: Vec<String>,
}

/// The conversation.
#[derive(Clone, Copy)]
pub(crate) struct Talk {
    pub(crate) entries: Signal<Vec<Entry>>,
    /// What is typed and attached, not sent yet: it stays when the page is left.
    pub(crate) draft: Signal<String>,
    pub(crate) shots: Signal<Vec<Shot>>,
    pub(crate) unfit: Signal<Option<Unfit>>,
    pub(crate) doing: Signal<Doing>,
    /// The answer being written, as far as it is shown.
    pub(crate) live: Signal<String>,
    told: Stored<Told>,
    next_id: Stored<u64>,
    /// The question under way: an answer to an earlier one is dropped.
    turn: Stored<u64>,
    stop: Stored<Arc<AtomicBool>>,
}

impl Talk {
    pub(super) fn new() -> Self {
        Self {
            entries: signal(Vec::new()),
            draft: signal(String::new()),
            shots: signal(Vec::new()),
            unfit: signal(None),
            doing: signal(Doing::Nothing),
            live: signal(String::new()),
            told: stored(Told::default()),
            next_id: stored(0),
            turn: stored(0),
            stop: stored(Arc::default()),
        }
    }

    /// Whether a question is under way (tracked).
    pub(crate) fn is_busy(self) -> bool {
        self.doing.get() != Doing::Nothing
    }

    fn is_busy_now(self) -> bool {
        self.doing.get_untracked() != Doing::Nothing
    }

    /// Waits until the answer to the question `turn`, which has come whole, is shown to its last word.
    async fn show_whole(self, turn: u64, draft: &Mutex<Draft>) {
        draft.lock().expect("lock poisoned").is_whole = true;
        let since = Instant::now();
        while self.turn.get() == turn
            && since.elapsed() < LAST_WORDS
            && self.live.with_untracked(|shown| *shown != draft.lock().expect("lock poisoned").text)
        {
            timer(LOOK_EVERY).await;
        }
    }

    /// Whether the last question can be asked again: it failed or was stopped.
    fn can_ask_again(self) -> bool {
        self.entries.with_untracked(|all| all.last().is_some_and(|last| last.what.has_no_answer()))
    }

    fn push(self, what: What) {
        let id = self.next_id.with(|next| {
            *next += 1;
            *next
        });
        self.entries.update(|all| {
            // The end of a question without an answer goes with the next one: only the last can be asked again.
            all.pop_if(|last| last.what.has_no_answer());
            all.push(Entry { id, what });
        });
    }

    /// Changes the entry `id`, if the conversation still has it.
    fn change(self, id: u64, change: impl FnOnce(&mut What)) {
        self.entries.update(|all| {
            if let Some(entry) = all.iter_mut().find(|entry| entry.id == id) {
                change(&mut entry.what);
            }
        });
    }

    fn tell(self, news: String) {
        self.told.with(|told| told.news.push(news));
    }

    pub(crate) fn remove_shot(self, path: &Path) {
        batch(|| {
            self.unfit.set(None);
            self.shots.update(|shots| shots.retain(|shot| shot.path != path));
        });
    }

    /// Whether there is something to send (tracked).
    pub(crate) fn has_draft(self) -> bool {
        self.draft.with(|text| !text.trim().is_empty()) || self.shots.with(|shots| !shots.is_empty())
    }
}

impl Assistant {
    /// Adds the images at `paths` to the message being written.
    pub(crate) fn attach(self, paths: Vec<PathBuf>) {
        let talk = self.talk;
        self.owner.run(move || {
            spawn(async move {
                let Ok(read) = blocking(move || paths.into_iter().map(read_shot).collect::<Vec<_>>()).await else {
                    return talk.unfit.set(Some(Unfit::Unreadable));
                };
                let unreadable = read.iter().any(Option::is_none);
                batch(|| {
                    talk.unfit.set(unreadable.then_some(Unfit::Unreadable));
                    talk.shots.update(|shots| {
                        for shot in read.into_iter().flatten() {
                            if shots.iter().any(|known| known.bytes == shot.bytes) {
                                continue;
                            }
                            if shots.len() == MAX_IMAGES {
                                talk.unfit.set(Some(Unfit::TooMany));
                                break;
                            }
                            shots.push(shot);
                        }
                    });
                });
            });
        });
    }

    /// Whether a question can be asked now.
    fn listens(self) -> bool {
        !self.talk.is_busy_now() && untracked(|| self.is_ready())
    }

    /// Sends what is typed and attached.
    pub(crate) fn send(self) {
        let talk = self.talk;
        let text = talk.draft.with_untracked(|draft| draft.trim().to_owned());
        let shots = talk.shots.get_untracked();
        if (text.is_empty() && shots.is_empty()) || !self.listens() {
            return;
        }
        batch(|| {
            talk.draft.set(String::new());
            talk.shots.set(Vec::new());
            talk.unfit.set(None);
            self.put(text, shots);
        });
    }

    /// Sends `text` as it is, one of the suggestions of an empty conversation; what is being typed stays.
    pub(crate) fn say(self, text: String) {
        if self.listens() {
            self.put(text, Vec::new());
        }
    }

    /// Asks `text` with `shots`.
    fn put(self, text: String, shots: Vec<Shot>) {
        let talk = self.talk;
        talk.told.with(|told| {
            let first = told.pictures.len() + 1;
            let images =
                shots.iter().zip(first..).filter_map(|(shot, n)| Image::new(n, Arc::clone(&shot.bytes))).collect();
            told.pictures
                .extend(shots.iter().map(|shot| Picture { name: name_of(&shot.path), bytes: shot.bytes.to_vec() }));
            let mut message = String::new();
            for line in told.news.drain(..) {
                message.extend(["[", &line, "]\n"]);
            }
            message.push_str(&text);
            told.messages.push(Message::User { text: message, images });
        });
        talk.push(What::Asked { text, shots: shots.into_iter().map(|shot| shot.path).collect() });
        self.run();
    }

    /// Asks the question that failed or was stopped again.
    pub(crate) fn try_again(self) {
        let talk = self.talk;
        if !talk.can_ask_again() || !self.listens() {
            return;
        }
        talk.entries.update(|all| {
            all.pop();
        });
        self.run();
    }

    /// Stops the question under way. What the assistant has already stored stays, with its buttons.
    pub(crate) fn stop(self) {
        let talk = self.talk;
        talk.stop.get().store(true, Ordering::Relaxed);
        // The service may take a while to notice; its answer is dropped. The tools are let finish: what
        // they change must show.
        if talk.doing.get_untracked() == Doing::Thinking {
            talk.turn.with(|turn| *turn += 1);
            batch(|| {
                let said = talk.live.get_untracked();
                if !said.trim().is_empty() {
                    talk.push(What::Said(said));
                }
                talk.live.set(String::new());
                talk.doing.set(Doing::Nothing);
                talk.push(What::Stopped);
            });
        }
    }

    /// Has the assistant start over while the conversation stays on screen. The whole of it goes with every
    /// question, answers of the tools and images included: what the trader no longer shares, or has only
    /// shown to another service, must not be sent again. A question under way is stopped.
    pub(super) fn forget(self, why: Forgot) {
        let talk = self.talk;
        if talk.told.with(|told| told.messages.is_empty()) {
            return;
        }
        batch(|| {
            self.stop();
            // Whatever is still running tells its answer to no one; what it changes shows all the same.
            talk.turn.with(|turn| *turn += 1);
            talk.told.replace(Told::default());
            talk.live.set(String::new());
            talk.doing.set(Doing::Nothing);
            talk.push(What::Forgot(why));
        });
    }

    /// Forgets the conversation; what was done to the journal stays done.
    pub(crate) fn start_over(self) {
        let talk = self.talk;
        if talk.is_busy_now() {
            return;
        }
        talk.told.replace(Told::default());
        talk.entries.set(Vec::new());
    }

    fn run(self) {
        let talk = self.talk;
        let stop = Arc::new(AtomicBool::new(false));
        talk.stop.replace(Arc::clone(&stop));
        let turn = talk.turn.with(|turn| {
            *turn += 1;
            *turn
        });
        let draft = Arc::new(Mutex::new(Draft::default()));
        let is_still = !motion::is_on();
        // A trade goes to the account in view when it was asked for, whichever is looked at meanwhile.
        let account = self.store.accounts.get_untracked().id();
        talk.doing.set(Doing::Thinking);
        self.owner.run(move || {
            let written = Arc::clone(&draft);
            spawn(async move {
                let mut reveal = Reveal::default();
                let mut last = Instant::now();
                while talk.turn.get() == turn && talk.is_busy_now() {
                    let is_shown = reveal.waiting(&written.lock().expect("lock poisoned")) == 0;
                    if is_shown {
                        timer(LOOK_EVERY).await;
                        last = Instant::now();
                        continue;
                    }
                    let now = next_frame().await;
                    let elapsed = if is_still { Duration::MAX } else { now.saturating_duration_since(last) };
                    last = now;
                    if talk.turn.get() != turn {
                        break;
                    }
                    let so_far = reveal.advance(&written.lock().expect("lock poisoned"), elapsed).to_owned();
                    if talk.live.with_untracked(|shown| *shown != so_far) {
                        talk.live.set(so_far);
                    }
                }
            });
            spawn(async move {
                let ended = self.converse(turn, account, &stop, &draft).await;
                if talk.turn.get() != turn {
                    return;
                }
                batch(|| {
                    talk.live.set(String::new());
                    talk.doing.set(Doing::Nothing);
                    match ended {
                        Ok(()) => {}
                        Err(AiError::Stopped) => talk.push(What::Stopped),
                        Err(failure) => {
                            self.lost(&failure);
                            talk.push(What::Failed(failure));
                        }
                    }
                });
            });
        });
    }

    /// Asks the service, runs the tools it wants, and asks again with their answers, until it has
    /// nothing more to run.
    async fn converse(
        self,
        turn: u64,
        account: Option<i64>,
        stop: &Arc<AtomicBool>,
        draft: &Arc<Mutex<Draft>>,
    ) -> Result<(), AiError> {
        let talk = self.talk;
        // What is shared is read each time: the trader may have changed it.
        let moment = || Moment { account, ..self.moment() };
        for _ in 0..MAX_ROUNDS {
            talk.doing.set(Doing::Thinking);
            let answer = self.ask(moment(), stop, draft).await;
            if answer.is_ok() {
                talk.show_whole(turn, draft).await;
            }
            if talk.turn.get() != turn {
                return Err(AiError::Stopped);
            }
            let answer = answer?;
            batch(|| {
                *draft.lock().expect("lock poisoned") = Draft::default();
                talk.live.set(String::new());
                if !answer.text.is_empty() {
                    talk.push(What::Said(answer.text.clone()));
                }
            });
            if answer.calls.is_empty() {
                talk.told.with(|told| told.messages.push(Message::Model(answer)));
                return Ok(());
            }
            talk.doing.set(Doing::Working);
            let done = self.use_tools(moment(), answer.calls.clone()).await?;
            let (results, effects): (Vec<ToolResult>, Vec<Effect>) = done.into_iter().unzip();
            let is_current = talk.turn.get() == turn;
            if is_current {
                talk.told.with(|told| told.messages.extend([Message::Model(answer), Message::Results(results)]));
            }
            batch(|| {
                for effect in effects {
                    match effect {
                        Effect::None => {}
                        Effect::Changed(change) => {
                            talk.push(What::Changed { change: Arc::from(change), state: ChangeState::Stored });
                        }
                        Effect::Confirm(deletion) => {
                            talk.push(What::Deleting { deletion: Arc::new(deletion), state: DeleteState::Asked });
                        }
                    }
                }
            });
            if !is_current || stop.load(Ordering::Relaxed) {
                return Err(AiError::Stopped);
            }
        }
        Err(AiError::CutShort)
    }

    async fn ask(self, moment: Moment, stop: &Arc<AtomicBool>, draft: &Arc<Mutex<Draft>>) -> Result<Answer, AiError> {
        let (Some(caller), Some(db)) = (self.caller(), self.store.database()) else {
            return Err(AiError::Other(t!("store.not_open")));
        };
        let messages = self.talk.told.with(|told| told.messages.clone());
        let (stop, draft) = (Arc::clone(stop), Arc::clone(draft));
        answered(
            blocking(move || {
                let context = moment
                    .context(&db.lock().expect("database lock poisoned"), Vec::new())
                    .map_err(|error| AiError::Other(error.to_string()))?;
                let ask = Ask {
                    model: &caller.model,
                    effort: caller.effort,
                    instructions: &assistant::chat_instructions(&context),
                    messages: &messages,
                    tools: &assistant::tools(),
                };
                caller
                    .client()?
                    .ask(&ask, &stop, &mut |piece| draft.lock().expect("lock poisoned").text.push_str(piece))
            })
            .await,
        )
    }

    /// Runs the tools in order, on a blocking thread, and tells the pages when one changed the journal.
    async fn use_tools(self, moment: Moment, calls: Vec<ToolCall>) -> Result<Vec<(ToolResult, Effect)>, AiError> {
        let Some(db) = self.store.database() else { return Err(AiError::Other(t!("store.not_open"))) };
        let pictures = self.talk.told.with(|told| told.pictures.clone());
        answered(
            blocking(move || {
                let mut db = db.lock().expect("database lock poisoned");
                let context = moment.context(&db, pictures).map_err(|error| AiError::Other(error.to_string()))?;
                let mut changed = false;
                let done = calls
                    .iter()
                    .map(|call| {
                        let reply = assistant::run(&mut db, &context, &call.name, &call.arguments);
                        changed |= matches!(reply.effect, Effect::Changed(_));
                        (call.result(reply.content), reply.effect)
                    })
                    .collect();
                if changed {
                    data_changed();
                }
                Ok::<_, AiError>(done)
            })
            .await,
        )
    }

    /// Takes back what the card `id` says was stored.
    pub(crate) fn undo(self, id: u64) {
        let talk = self.talk;
        let found = talk.entries.with_untracked(|all| {
            all.iter().find(|entry| entry.id == id).and_then(|entry| match &entry.what {
                What::Changed { change, state: ChangeState::Stored | ChangeState::Failed(_) } => {
                    Some(Arc::clone(change))
                }
                _ => None,
            })
        });
        let Some(change) = found else { return };
        let set = move |next: ChangeState| {
            talk.change(id, |what| {
                if let What::Changed { state, .. } = what {
                    *state = next;
                }
            });
        };
        set(ChangeState::Busy);
        let about = about(&change.subject);
        self.owner.run(move || {
            self.store.writer().run(
                move |db| assistant::undo(db, &change),
                move |undone| match undone {
                    Ok(()) => {
                        talk.tell(format!("The trader took back what you stored about {about} with the undo button"));
                        set(ChangeState::Undone);
                    }
                    Err(error) => set(ChangeState::Failed(error)),
                },
            );
        });
    }

    /// Deletes the trades the card `id` asks about.
    pub(crate) fn delete(self, id: u64) {
        let talk = self.talk;
        let Some(deletion) = self.asked_deletion(id) else { return };
        self.settle(id, DeleteState::Busy);
        self.owner.run(move || {
            self.store.writer().run(
                move |db| assistant::delete(db, &deletion),
                move |deleted| match deleted {
                    Ok(count) => {
                        talk.tell(format!("The trader confirmed: {count} trades were deleted"));
                        self.settle(id, DeleteState::Deleted(count));
                    }
                    Err(error) => self.settle(id, DeleteState::Failed(error)),
                },
            );
        });
    }

    /// Keeps the trades the card `id` asks about.
    pub(crate) fn keep(self, id: u64) {
        if self.asked_deletion(id).is_some() {
            self.talk.tell("The trader said no: nothing was deleted".to_owned());
            self.settle(id, DeleteState::Kept);
        }
    }

    fn asked_deletion(self, id: u64) -> Option<Arc<Deletion>> {
        self.talk.entries.with_untracked(|all| {
            all.iter().find(|entry| entry.id == id).and_then(|entry| match &entry.what {
                What::Deleting { deletion, state: DeleteState::Asked | DeleteState::Failed(_) } => {
                    Some(Arc::clone(deletion))
                }
                _ => None,
            })
        })
    }

    fn settle(self, id: u64, next: DeleteState) {
        self.talk.change(id, |what| {
            if let What::Deleting { state, .. } = what {
                *state = next;
            }
        });
    }
}

/// What a change was about, for the model.
fn about(subject: &Subject) -> String {
    match subject {
        Subject::Added(trade) | Subject::Edited(trade) => {
            format!("the {} trade opened {}", trade.symbol, trade.opened.format("%Y-%m-%d"))
        }
        Subject::MissedAdded(missed) | Subject::MissedEdited(missed) => {
            format!("the missed {} trade seen {}", missed.symbol, missed.seen.format("%Y-%m-%d"))
        }
        Subject::DayNote { day, .. } => format!("the note of {day}"),
    }
}

/// An image a service reads, or `None`.
fn read_shot(path: PathBuf) -> Option<Shot> {
    let bytes: Arc<[u8]> = std::fs::read(&path)
        .inspect_err(|error| log::warn!("an image for the assistant cannot be read: {error}"))
        .ok()?
        .into();
    (bytes.len() <= MAX_IMAGE_BYTES && Image::new(1, Arc::clone(&bytes)).is_some()).then_some(Shot { path, bytes })
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_default(|name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_are_taken() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).expect("written");
            path
        };
        let png = file("chart.png", b"\x89PNG\r\n\x1a\n");
        assert_eq!(read_shot(png.clone()).expect("a picture").path, png);
        assert_eq!(read_shot(file("notes.png", b"text")), None, "a picture by name only");
        assert_eq!(read_shot(dir.path().join("gone.png")), None);
    }
}
