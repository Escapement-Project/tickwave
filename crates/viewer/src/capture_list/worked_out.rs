//! What a channel worked out from others takes of the list, and how one joins it.

use escapement_tickwave_egui::view::readouts::{
    NBSP, format_scaled, prefixed_units, rational, unit_for,
};
use escapement_tickwave_import::convert::Settings;
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_present::worked::{Choice, Make, inputs};

use super::{Asked, Of, Row, Shaping};

/// The zstd level of a small recording, for what is written once and read at once.
const QUICKLY: i32 = 1;

impl Shaping {
    /// The channels there are to work from, each by its row's `source`: the capture's analog ones, and
    /// the readings worked out from those. None for a merge.
    pub fn choices(&self) -> Vec<Choice> {
        if matches!(self.of, Of::Merge(_)) {
            return Vec::new();
        }
        let reading = |d: &Derive| matches!(d.rule, Rule::Sensor { .. });
        let from = |r: &&Row| r.analog && r.derived.as_ref().is_none_or(reading);
        (self.rows.iter().filter(from))
            .map(|r| Choice {
                key: r.source.clone(),
                name: r.called().to_owned(),
                shown: self.shown(r).to_owned(),
                unit: r.unit.trim().to_owned(),
                added: r.derived.is_some(),
            })
            .collect()
    }

    /// The name of each channel, as it is to be.
    pub fn called(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.called().to_owned()).collect()
    }

    /// The unit that `channel` is to have.
    pub fn unit_of(&self, channel: usize) -> Option<&str> {
        let row = self.rows.iter().find(|r| r.channel == channel)?;
        Some(row.unit.trim())
    }

    /// The channel of the row `source`.
    pub fn channel_of(&self, source: &str) -> Option<usize> {
        let row = self.rows.iter().find(|r| r.source == source)?;
        Some(row.channel)
    }

    /// The row of `channel` by its `source`, where a current can be worked out from it.
    pub fn sensor(&self, channel: usize) -> Option<String> {
        let row = self.rows.iter().find(|r| r.channel == channel)?;
        let choices = self.choices();
        let mut sensors = inputs(Make::Current, &choices)
            .into_iter()
            .flat_map(|(_, of)| of);
        sensors
            .any(|c| c.key == row.source)
            .then(|| row.source.clone())
    }

    /// The channels and the settings that convert only `asked` and what it takes, each by its row's
    /// `source`, or why it can't be worked out.
    pub fn alone(&self, asked: &Derive) -> Result<(Vec<(String, String)>, Settings), String> {
        self.adding(asked.clone(), None)?;
        let of = |source: &String| self.rows.iter().find(|r| r.source == *source);
        let takes: Vec<&Row> = asked.operands().iter().filter_map(of).collect();
        let readings: Vec<&Derive> = takes.iter().filter_map(|r| r.derived.as_ref()).collect();
        let under = readings.iter().flat_map(|d| d.operands()).filter_map(of);
        let mut stored: Vec<&Row> = takes.iter().copied().chain(under).collect();
        stored.retain(|r| r.derived.is_none());
        stored.sort_by_key(|r| r.channel);
        stored.dedup_by_key(|r| r.channel);

        let renamed = |d: &Derive, name: &str| d.renamed(name, |c| self.named(c));
        let mut derived: Vec<Derive> = (readings.iter())
            .map(|d| renamed(d, &self.named(&d.name)))
            .collect();
        derived.push(renamed(asked, &asked.name));
        let called = |r: &&Row| (r.source.clone(), r.called().to_owned());
        let settings = Settings {
            units: (stored.iter())
                .filter_map(|r| Some((r.called().to_owned(), r.typed_unit()?.to_owned())))
                .collect(),
            derived,
            level: QUICKLY,
            ..Settings::default()
        };
        Ok((stored.iter().map(called).collect(), settings))
    }

    /// Asks for the capture with the channel `asked` too, in place of the one whose row is `instead`
    /// where there is one, or says why that can't be worked out.
    pub fn add(&mut self, asked: Derive, instead: Option<&str>) -> Result<(), String> {
        self.asked = Some(Asked::Add(self.adding(asked, instead)?));
        Ok(())
    }

    /// The row `source` is called `name` from here.
    pub fn call(&mut self, source: &str, name: &str) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.source == source) {
            row.name = if name == source { "" } else { name }.to_owned();
        }
    }

    /// Has each channel worked out from others lie where the first of those does.
    pub(super) fn lead(&mut self) {
        let made = |r: &&Row| r.derived.is_some();
        let led = (self.rows.iter().filter(made)).map(|r| (r.channel, self.first_from(r).channel));
        let led: Vec<_> = led.collect();
        self.shape.set_follows(led);
    }
}

/// `made` with the levels of a digital channel, which it has as plain numbers, in `unit`.
pub fn in_unit(mut made: Derive, unit: &str) -> Derive {
    if let Rule::Levels { low, high, .. } = &mut made.rule
        && let (Ok(l), Ok(h)) = (low.parse(), high.parse())
    {
        [*low, *high] = read([l, h], unit);
    }
    made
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
