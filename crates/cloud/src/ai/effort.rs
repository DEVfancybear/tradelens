//! How long a model thinks before it answers, and which levels each model takes.
//!
//! The list of a ChatGPT plan may name the levels of a model; the lists the API keys get do not, so
//! the ones the providers document are kept here by name:
//! <https://developers.openai.com/api/docs/guides/reasoning> and
//! <https://aistudio.google.com/docs/thinking>.

use super::Service;

/// How much a model thinks before it answers: more reads a chart better, takes longer and uses more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effort {
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

use Effort::{High, Low, Max, Medium, Minimal, XHigh};

/// What a model of a generation not known here takes at the least.
const USUAL: &[Effort] = &[Low, Medium, High];

/// The levels by how the name of a model starts: the first line that fits counts.
const OPENAI: &[(&str, &[Effort])] = &[("gpt-5", USUAL), ("gpt-", &[Low, Medium, High, XHigh, Max])];
const GEMINI: &[(&str, &[Effort])] = &[
    // These count tokens of thinking instead of taking a level.
    ("gemini-2", &[]),
    ("gemini-3-pro", &[Low, High]),
    ("gemini-3.1-pro", USUAL),
    ("gemini-3.8", USUAL),
    ("gemini-3", &[Minimal, Low, Medium, High]),
    ("gemini-4-neon", &[Low, Medium, High, XHigh]),
    ("gemini-4-hydrogen", &[Low, Medium, High, XHigh]),
    ("gemini-helium", &[Minimal, Low, Medium, High, XHigh]),
];

impl Effort {
    pub const ALL: [Self; 6] = [Minimal, Low, Medium, High, XHigh, Max];

    /// The name both services know it by, which the settings store too.
    pub fn key(self) -> &'static str {
        match self {
            Minimal => "minimal",
            Low => "low",
            Medium => "medium",
            High => "high",
            XHigh => "xhigh",
            Max => "max",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|effort| effort.key() == key.trim())
    }
}

impl Service {
    /// The levels `model` takes, as far as its name tells; none when it takes no level at all.
    pub fn efforts(self, model: &str) -> &'static [Effort] {
        let known = match self {
            Self::OpenAi | Self::ChatGpt => OPENAI,
            Self::Gemini => GEMINI,
        };
        known.iter().find(|(start, _)| model.starts_with(start)).map_or(USUAL, |(_, efforts)| efforts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_stored_by_its_key() {
        for effort in Effort::ALL {
            assert_eq!(Effort::parse(effort.key()), Some(effort));
        }
        assert_eq!(Effort::parse("none"), None);
        assert_eq!(Effort::parse(""), None);
    }

    #[test]
    fn a_model_offers_the_levels_it_takes() {
        assert_eq!(Service::ChatGpt.efforts("gpt-6.1-terra"), [Low, Medium, High, XHigh, Max]);
        assert_eq!(Service::OpenAi.efforts("gpt-5.5"), [Low, Medium, High]);
        assert_eq!(Service::Gemini.efforts("gemini-3.8-flash"), [Low, Medium, High]);
        assert_eq!(Service::Gemini.efforts("gemini-3-pro-preview"), [Low, High]);
        assert_eq!(Service::Gemini.efforts("gemini-3.6-flash"), [Minimal, Low, Medium, High]);
        assert_eq!(Service::Gemini.efforts("gemini-2.5-flash"), []);
        for service in Service::ALL {
            assert!(!service.efforts(service.default_model()).is_empty(), "{service:?}");
        }
    }
}
