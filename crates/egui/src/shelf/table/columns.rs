//! How wide the table's columns are: each as its widest figure gets over the whole recording, or
//! where the traces would then have no room, over as many digits as A to B has. None of them gives
//! back any of its room while the table stands, so no figure moves another.

use egui::{Color32, FontId, Painter};
use escapement_tickwave_words::of;

use super::cells::{COLUMNS, Unsaid};

/// The room between two columns, and how much of it is after a figure, for the button it may be.
pub(super) const PAD: f32 = 14.0;
pub(super) const AFTER: f32 = 5.0;
/// How wide the names get, and in a list no wider than `SLIM`.
const NAMES: std::ops::RangeInclusive<f32> = 58.0..=190.0;
const SLIM_NAMES: f32 = 92.0;
const SLIM: f32 = 480.0;
/// The least room for the traces.
const TRACE: f32 = 120.0;
/// The arrow after `falls`, with the room of the button it is on.
pub(super) const ARROW: f32 = 12.0;
const TURN: f32 = ARROW + 8.0;

#[derive(Default)]
pub(super) struct Columns {
    pub names: f32,
    figures: [f32; COLUMNS],
    /// The most characters a figure in each column has room for.
    longest: [usize; COLUMNS],
    traced: bool,
}

/// The fonts of the table's parts.
pub(super) struct Fonts {
    pub names: FontId,
    pub heads: FontId,
    pub figures: FontId,
}

pub(super) fn width(painter: &Painter, text: &str, font: &FontId) -> f32 {
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER);
    galley.size().x
}

/// What the columns have to hold: the names, the heads, and the rows of figures over the whole
/// recording and over as many digits as A to B has.
pub(super) struct Holds<'t> {
    pub names: Vec<&'t str>,
    pub heads: [Vec<Unsaid>; 2],
    pub whole: Vec<Vec<String>>,
    pub near: &'t dyn Fn() -> Vec<Vec<String>>,
}

impl Columns {
    /// Has them hold `holds` in `room`, with traces where `traced`.
    pub fn widen(
        &mut self,
        painter: &Painter,
        fonts: &Fonts,
        (holds, room, traced): (&Holds<'_>, f32, bool),
    ) {
        self.traced = traced;
        let names = holds.names.iter().map(|n| width(painter, n, &fonts.names));
        let most = if room <= SLIM {
            SLIM_NAMES
        } else {
            *NAMES.end()
        };
        let names = names.fold(*NAMES.start(), f32::max).min(most);
        self.names = self.names.max(names.ceil() + PAD);
        for (k, head) in holds.heads.iter().flat_map(|row| row.iter().enumerate()) {
            let turns = matches!(head.english(), "rises" | "falls");
            let (head, more) = if turns {
                ("falls", TURN)
            } else {
                (head.english(), 0.0)
            };
            let column = &mut self.figures[k];
            *column = column.max((width(painter, of(head), &fonts.heads) + more + PAD).ceil());
        }
        let whole = self.with(painter, fonts, &holds.whole);
        let fits =
            !traced || room <= SLIM || self.names + whole.iter().sum::<f32>() + TRACE <= room;
        match fits {
            true => self.hold(painter, fonts, &holds.whole),
            false => self.hold(painter, fonts, &(holds.near)()),
        }
    }

    /// How wide they are once they hold `rows` of figures too.
    fn with(&self, painter: &Painter, fonts: &Fonts, rows: &[Vec<String>]) -> [f32; COLUMNS] {
        std::array::from_fn(|k| {
            let figures = rows.iter().filter_map(|row| row.get(k));
            let wide = figures.map(|says| (width(painter, says, &fonts.figures) + PAD).ceil());
            wide.fold(self.figures[k], f32::max)
        })
    }

    fn hold(&mut self, painter: &Painter, fonts: &Fonts, rows: &[Vec<String>]) {
        self.figures = self.with(painter, fonts, rows);
        for (k, longest) in self.longest.iter_mut().enumerate() {
            let says = rows.iter().filter_map(|row| row.get(k));
            *longest = says.map(|s| s.chars().count()).fold(*longest, usize::max);
        }
    }

    /// Has them hold a row of `figures` that is longer than they expected, a count past a million
    /// say.
    pub fn stretch(&mut self, painter: &Painter, fonts: &Fonts, figures: &[&str]) {
        let more = |(says, longest): (&&str, &usize)| says.chars().count() > *longest;
        if figures.len() == COLUMNS && figures.iter().zip(&self.longest).any(more) {
            let row = figures.iter().map(|&says| says.to_owned()).collect();
            self.hold(painter, fonts, &[row]);
        }
    }

    /// Where column `k` starts, from the table's left; the traces start where the last ends.
    pub fn start(&self, k: usize) -> f32 {
        self.names + self.figures[..k].iter().sum::<f32>()
    }

    /// The least room the table has everything in.
    pub fn least(&self) -> f32 {
        self.start(COLUMNS) + if self.traced { TRACE } else { 0.0 }
    }
}
