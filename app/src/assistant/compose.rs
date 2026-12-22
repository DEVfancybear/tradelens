//! Texts the assistant writes on request, each from one reading of the journal: the summary of a week
//! or a month, and the comment on a trade. They are kept until the app closes; the trader copies what
//! they want of them into their own notes.

use std::sync::{Arc, atomic::AtomicBool};

use chrono::NaiveDate;
use nsh_core::prelude::*;
use serde_json::Value;
use tradelens_cloud::ai::{AiError, Ask, Image, Message};
use tradelens_core::{
    Db, TradeKey,
    assistant::{self, Context},
    review::Period,
};

use super::{Assistant, Moment, answered};
use crate::store::Store;

/// How many images of a trade go with its facts, the first ones.
const IMAGES: usize = 2;

/// What a text is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum About {
    /// The week or month that starts on a day, on one account or on all.
    Period {
        period: Period,
        start: NaiveDate,
        account: Option<i64>,
    },
    Trade(TradeKey),
}

/// How far a text is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Written {
    Busy,
    /// The text, and the model that wrote it.
    Done {
        text: String,
        model: String,
    },
    /// There is nothing to write about: no trade closed in the period.
    Nothing,
    Failed(AiError),
}

/// A text asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Text {
    about: About,
    written: Written,
}

impl Assistant {
    /// The text about `about`, if it was asked for (tracked).
    pub(crate) fn written(self, about: &About) -> Option<Written> {
        self.written.with(|all| all.iter().find(|text| text.about == *about).map(|text| text.written.clone()))
    }

    /// Writes the text about `about`, again if it was written.
    pub(crate) fn compose(self, about: About) {
        let busy = untracked(|| self.written(&about)) == Some(Written::Busy);
        let (Some(caller), Some(db)) = (self.caller(), self.store.database()) else { return };
        if busy || !untracked(|| self.is_ready()) {
            return;
        }
        // The path of the data folder is asked for here: NSH gives it on the UI thread only.
        let files = Store::database_path().map(|path| path.with_file_name("attachments"));
        let moment = self.moment();
        self.settle_text(about.clone(), Written::Busy);
        self.owner.run(move || {
            spawn(async move {
                let asked = about.clone();
                let answer = blocking(move || {
                    let source = {
                        let db = db.lock().expect("database lock poisoned");
                        Source::read(&db, moment, &asked, files.as_deref())
                            .map_err(|error| AiError::Other(error.to_string()))?
                    };
                    let Some(source) = source else { return Ok(Written::Nothing) };
                    let messages = [Message::User { text: source.facts.to_string(), images: source.images }];
                    let ask = Ask {
                        model: &caller.model,
                        effort: caller.effort,
                        instructions: &source.instructions,
                        messages: &messages,
                        tools: &[],
                    };
                    let answer = caller.client()?.ask(&ask, &AtomicBool::new(false), &mut |_| {})?;
                    Ok::<_, AiError>(Written::Done { text: answer.text, model: caller.model.clone() })
                })
                .await;
                let written = answered(answer).unwrap_or_else(|failure| {
                    self.lost(&failure);
                    Written::Failed(failure)
                });
                self.settle_text(about, written);
            });
        });
    }

    fn settle_text(self, about: About, written: Written) {
        self.written.update(|all| match all.iter_mut().find(|text| text.about == about) {
            Some(text) => text.written = written,
            None => all.push(Text { about, written }),
        });
    }
}

/// What a text is written from.
struct Source {
    instructions: String,
    facts: Value,
    images: Vec<Image>,
}

impl Source {
    /// `None` when there is nothing to write about.
    fn read(
        db: &Db,
        moment: Moment,
        about: &About,
        files: Option<&std::path::Path>,
    ) -> Result<Option<Self>, tradelens_core::DbError> {
        let context = moment.context(db, Vec::new())?;
        Ok(match about {
            About::Period { period, start, account } => {
                let context = Context { account: *account, ..context };
                assistant::period_facts(db, &context, *period, *start)?.map(|facts| Self {
                    instructions: assistant::summary_instructions(&context),
                    facts,
                    images: Vec::new(),
                })
            }
            About::Trade(key) => Some(Self {
                instructions: assistant::comment_instructions(&context),
                facts: assistant::trade_facts(db, &context, key)?,
                images: images_of(db, key, files)?,
            }),
        })
    }
}

/// The first images of a trade that can be read.
fn images_of(db: &Db, key: &TradeKey, files: Option<&std::path::Path>) -> Result<Vec<Image>, tradelens_core::DbError> {
    let (Some(journal), Some(files)) = (db.journal(key)?, files) else { return Ok(Vec::new()) };
    let bytes = journal.screenshots.iter().filter_map(|shot| std::fs::read(shot.file_in(files)).ok());
    Ok((1..)
        .zip(bytes)
        .filter_map(|(number, bytes)| Image::new(number, Arc::<[u8]>::from(bytes)))
        .take(IMAGES)
        .collect())
}
