//! The form that makes a digital channel from an analog one, or changes the levels of one made so: the
//! ways into it, and what its Add does.

use eframe::egui::Context;
use escapement_tickwave_egui::view::ChannelKind;
use escapement_tickwave_egui::{LevelsAsked, TwoLevels};
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_import::merge::worked::Change;
use escapement_tickwave_present::worked::{Choice, digital_name};

use super::Capture;
use super::shelved::Reveal;
use crate::capture_list::in_unit;

/// The form while it is open.
pub struct Form {
    pub levels: TwoLevels,
    /// The name of the channel it asked for, while that is being made.
    pub adds: Option<String>,
}

impl Form {
    /// What it asked for couldn't be made, and why. Whether it had asked for something.
    pub fn failed(&mut self, why: &str) -> bool {
        let asked = self.adds.take().is_some();
        if asked {
            self.levels.refused(why);
        }
        asked
    }

    /// The form in the capture that takes this one's place, whose channels have the numbers that `now`
    /// gives: none where its channel is there, made as it asked.
    pub fn carried(self, now: impl Fn(usize) -> Option<usize>) -> Option<Self> {
        let of = now(self.levels.channel()).filter(|_| self.adds.is_none())?;
        let changes = match self.levels.changed() {
            Some(made) => Some(now(made)?),
            None => None,
        };
        Some(Self {
            levels: self.levels.onto(of, changes),
            adds: None,
        })
    }
}

impl Capture {
    /// The analog channels that a digital one can be made from, in the order of the rows, each by its
    /// name in the recording: none in a merge.
    pub(super) fn analogs(&self) -> Vec<Choice> {
        let names = self.names();
        let can = self.rows.order.iter().filter(|&&c| self.is_analog(c));
        can.map(|&c| Choice {
            key: self.channels[c].name.clone(),
            name: names.of(c).whole.to_owned(),
            shown: names.of(c).shown.to_owned(),
            unit: self.unit(c).to_owned(),
            added: false,
        })
        .collect()
    }

    /// Whether a digital channel can be made from `channel`.
    pub(super) fn is_analog(&self, channel: usize) -> bool {
        let info = &self.channels[channel];
        let listed = self.stage.shaping().is_none_or(|s| s.lists(channel));
        let reads = info.kind != ChannelKind::Digital && info.unavailable.is_none();
        reads && listed && self.stage.merging().is_none()
    }

    /// The channel that digital channel `made` was made from, and at which levels; None for one that
    /// doesn't say.
    fn levels_of(&self, made: usize) -> Option<(usize, [f64; 2])> {
        let levels = (self.viewer).recording(|r| r.shaping(made)?.levels.clone())?;
        let of = self.channels.iter().position(|c| c.name == levels.of)?;
        let (low, high) = levels.figures()?;
        Some((of, [low, high]))
    }

    /// What digital channel `made` was made from, in words.
    pub(super) fn levels_say(&self, made: usize) -> Option<String> {
        let (of, levels) = self.levels_of(made)?;
        let from = self.shown_as(of);
        Some(in_unit(made_at("", from, levels), self.unit(of)).about())
    }

    /// The unit of `channel`: the one typed for it, else its own.
    fn unit(&self, channel: usize) -> &str {
        let typed = self.stage.shaping().and_then(|s| s.unit_of(channel));
        typed.unwrap_or(&self.channels[channel].unit)
    }

    /// Opens the form for a digital channel from `of`, which gets a row where it has none.
    pub(super) fn digital_from(&mut self, ctx: &Context, of: usize) {
        let name = digital_name(&self.shown_as(of), self.called().iter().map(String::as_str));
        self.show_form(ctx, TwoLevels::new(of, name));
    }

    /// Opens the form as it was for the digital channel `made`.
    pub(super) fn change_levels(&mut self, ctx: &Context, made: usize) {
        let Some((of, levels)) = self.levels_of(made) else {
            return;
        };
        let name = self.saved_names().swap_remove(made);
        self.show_form(ctx, TwoLevels::new(of, name).changes(made, levels));
    }

    fn show_form(&mut self, ctx: &Context, levels: TwoLevels) {
        self.show_rows(ctx, vec![levels.channel()]);
        self.reveal = Some(Reveal::Form);
        self.works.form = Some(Form { levels, adds: None });
    }

    /// Does what the reader asked of the form as it was last drawn.
    pub(super) fn follow_form(&mut self, ctx: &Context) {
        let Some(form) = &mut self.works.form else {
            return;
        };
        let (name, levels) = match form.levels.asked() {
            None => return,
            Some(LevelsAsked::Make { name, low, high }) => (name, [low, high]),
            Some(_) => {
                self.works.form = None;
                return;
            }
        };
        let own = |c: usize| self.channels[c].name.clone();
        let (of, made) = (form.levels.channel(), form.levels.changed().map(own));
        let asked = made_at(&name, own(of), levels);
        let asks = match self.stage.shaping_mut() {
            Some(shaping) => shaping.add(asked, made.as_deref()),
            None => {
                let change = Change {
                    add: vec![asked],
                    remove: made.into_iter().collect(),
                    ..Change::default()
                };
                self.ask_rework(ctx, change);
                Ok(())
            }
        };
        if let Some(form) = &mut self.works.form {
            match asks {
                Ok(()) => form.adds = Some(name),
                Err(why) => form.levels.refused(why),
            }
        }
        ctx.request_repaint();
    }
}

/// The channel `name` made at `levels` from the channel `from`: as plain numbers, which stay as they are
/// where that one's unit is typed later.
fn made_at(name: &str, from: String, levels: [f64; 2]) -> Derive {
    let [low, high] = levels.map(|level| level.to_string());
    Derive {
        name: name.to_owned(),
        rule: Rule::Levels { from, low, high },
    }
}
