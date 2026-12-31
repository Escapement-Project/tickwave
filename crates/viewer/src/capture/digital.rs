//! The form that makes a digital channel from an analog one, or changes the levels of one made so: the
//! ways into it, and what its Add does.

use eframe::egui::Context;
use escapement_tickwave_egui::view::ChannelKind;
use escapement_tickwave_egui::view::readouts::{
    NBSP, format_scaled, prefixed_units, rational, unit_for,
};
use escapement_tickwave_egui::{LevelsAsked, TwoLevels};
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_import::merge::worked::Change;
use escapement_tickwave_present::worked::{Choice, digital_name};

use super::Capture;
use super::shelved::Reveal;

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
        Some(self.made_at("", from, (of, levels)).about())
    }

    /// The unit of `channel`: the one typed for it, else its own.
    fn unit(&self, channel: usize) -> &str {
        let typed = self.stage.shaping().and_then(|s| s.unit_of(channel));
        typed.unwrap_or(&self.channels[channel].unit)
    }

    /// The channel `name` made at `levels` from the channel `of`, which goes by `from`.
    fn made_at(&self, name: &str, from: String, (of, levels): (usize, [f64; 2])) -> Derive {
        let [low, high] = read(levels, self.unit(of));
        Derive {
            name: name.to_owned(),
            rule: Rule::Levels { from, low, high },
        }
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
        let asked = self.made_at(&name, own(of), (of, levels));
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

/// `levels` of a channel in `unit`, both under the prefix that suits the larger.
fn read(levels: [f64; 2], unit: &str) -> [String; 2] {
    if unit.is_empty() {
        return levels.map(|level| level.to_string());
    }
    // Its digits as a whole number, without the zeros at its end, and the place of the last.
    let digits = |level: f64| {
        let (mut n, d) = rational(level).unwrap_or((0, 1));
        let mut place = -(d.ilog10() as i32);
        while n != 0 && n % 10 == 0 {
            (n, place) = (n / 10, place + 1);
        }
        (n, place)
    };
    let units = prefixed_units(unit);
    let [low, high] = levels;
    let (n, place) = digits(if low.abs() > high.abs() { low } else { high });
    let under = unit_for(n, place, &units);
    levels.map(|level| {
        let (n, place) = digits(level);
        format_scaled(n, place, &units, Some(under)).replace(NBSP, " ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_levels_read_in_the_larger_ones_unit() {
        let says = |levels, unit| read(levels, unit).join(", ");
        assert_eq!(says([1.1, 2.2], "V"), "1.1 V, 2.2 V");
        assert_eq!(says([0.9, 2.2], "V"), "0.9 V, 2.2 V");
        assert_eq!(says([0.05, 0.25], "V"), "50 mV, 250 mV");
        assert_eq!(says([900.0, 2200.0], "mV"), "0.9 V, 2.2 V");
        assert_eq!(says([-0.000_004, 0.0], "A"), "\u{2212}4 \u{b5}A, 0 \u{b5}A");
        assert_eq!(says([0.25, 1000.0], ""), "0.25, 1000");
    }
}
