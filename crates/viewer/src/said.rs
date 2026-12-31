//! What there is to say of what a tab has open, and what the reader can do about it.

use eframe::egui::Context;
use escapement_tickwave_words::tr;

use crate::command::{Command, Next};

/// How long something is under way before that is said, in seconds: what is over sooner would only
/// flash by.
const MOMENT: f64 = 0.3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// What is under way, and over by itself.
    UnderWay(String),
    Problem(String),
    /// What came of something.
    Notice(String),
}

impl Said {
    pub fn words(&self) -> &str {
        match self {
            Said::UnderWay(words) | Said::Problem(words) | Said::Notice(words) => words,
        }
    }
}

/// A sidecar's problems: what they came to, a line for each, and where it is.
pub struct Listed<'a> {
    pub lead: &'a str,
    pub lines: &'a [String],
    pub at: String,
}

/// What the reader can do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    StopRepair,
    /// Why no copy can be repaired now, where none can.
    Repair(Option<&'static str>),
    /// An address that opens.
    Stop,
    /// A capture that converts.
    Cancel,
    CancelSave,
}

impl Way {
    pub fn words(self) -> &'static str {
        match self {
            Way::StopRepair => tr!("Stop repair"),
            Way::Repair(_) => tr!("Repair a copy"),
            Way::Stop => tr!("Stop"),
            Way::Cancel | Way::CancelSave => tr!("Cancel"),
        }
    }

    pub fn off(self) -> Option<&'static str> {
        match self {
            Way::Repair(off) => off,
            _ => None,
        }
    }

    pub fn says(self) -> Option<&'static str> {
        let copies = tr!("What there is, as a finished recording. This one stays as it is");
        matches!(self, Way::Repair(_)).then_some(copies)
    }

    pub fn does(self) -> Command {
        match self {
            Way::StopRepair => Command::StopRepair,
            Way::Repair(_) => Command::Open(Next::Repair),
            Way::Stop | Way::Cancel => Command::Stop,
            Way::CancelSave => Command::CancelSave,
        }
    }
}

/// What is kept of it from frame to frame.
#[derive(Default)]
pub struct Heard {
    /// Since when something has been under way, in input time.
    since: Option<f64>,
    /// What the reader put away, while there is still that to say.
    away: Vec<String>,
}

impl Heard {
    /// The first of `all` that is said now.
    pub fn first(&mut self, ctx: &Context, all: Vec<Said>) -> Option<Said> {
        let now = ctx.input(|i| i.time);
        let under = |said: &Said| matches!(said, Said::UnderWay(_));
        self.away
            .retain(|words| all.iter().any(|said| said.words() == words));
        self.since = (all.iter().any(under)).then(|| self.since.unwrap_or(now));
        let still = self.since.map_or(0.0, |since| since + MOMENT - now);
        if still > 0.0 {
            ctx.request_repaint_after_secs(still as f32);
        }
        all.into_iter().find(|said| match under(said) {
            true => still <= 0.0,
            false => !self.away.iter().any(|words| words == said.words()),
        })
    }

    pub fn put_away(&mut self, words: String) {
        self.away.push(words);
    }

    /// Has it say again what was put away, as that may come about anew.
    pub fn again(&mut self) {
        self.away.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::RawInput;

    /// What `heard` says of `all` at `time`.
    fn at(ctx: &Context, heard: &mut Heard, time: f64, all: &[Said]) -> Option<Said> {
        let mut said = None;
        let input = RawInput {
            time: Some(time),
            ..RawInput::default()
        };
        ctx.run_ui(input, |ui| said = heard.first(ui.ctx(), all.to_vec()))
            .drop_without_applying_deltas();
        said
    }

    /// What is under way is said once it has lasted, and what else there is to say until then.
    #[test]
    fn what_is_soon_over_is_not_said() {
        let ctx = Context::default();
        let mut heard = Heard::default();
        let [opens, reads] = ["Opening", "Reading"].map(|words| Said::UnderWay(words.into()));
        let wrong = Said::Problem("broken".into());
        let mut says = |time: f64, all: &[&Said]| {
            let all: Vec<Said> = all.iter().map(|&said| said.clone()).collect();
            at(&ctx, &mut heard, time, &all)
        };
        assert_eq!(says(1.0, &[&opens]), None);
        assert_eq!(says(1.2, &[&opens, &wrong]), Some(wrong.clone()));
        // One after the other is one wait.
        assert_eq!(says(1.4, &[&reads, &wrong]), Some(reads.clone()));
        assert_eq!(says(1.5, &[]), None);
        assert_eq!(says(1.6, &[&reads]), None, "another");
    }

    /// What is put away stays so while there is that to say, and what is under it is said then.
    #[test]
    fn what_is_put_away_stays_away_until_it_comes_again() {
        let ctx = Context::default();
        let mut heard = Heard::default();
        let [one, two] = ["one", "two"].map(|words| Said::Notice(words.into()));
        let both = [one.clone(), two.clone()];
        assert_eq!(at(&ctx, &mut heard, 1.0, &both), Some(one.clone()));
        heard.put_away("one".into());
        assert_eq!(at(&ctx, &mut heard, 1.1, &both), Some(two.clone()));
        assert_eq!(at(&ctx, &mut heard, 1.2, &both[1..]), Some(two));
        assert_eq!(at(&ctx, &mut heard, 1.3, &both), Some(one));
    }
}
