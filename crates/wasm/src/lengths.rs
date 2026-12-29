//! How long each of a digital channel's pulses lasts (`escapement_tickwave_look::Lasts`), and a window
//! of them as a row of dots. The page has both read a part at a time: it fetches one part's bytes while
//! another is read, and answers what else is asked in between.

use std::ops::Range;

use escapement_tickwave_look::{Counted, DotRow, Dots, Grid, Lasts, Piece};
use escapement_tickwave_view::pairs::{EdgeKind, PairEnd, PairReader};
use escapement_tickwave_view::readouts::format_brief;
use js_sys::{Array, Uint8ClampedArray};
use wasm_bindgen::prelude::*;

use crate::Recording;
use crate::reads::{NEVER, blocks_here, object, ticks_of, whole};

/// The most CSS pixels a row has either way, whatever a page asks for.
const WIDEST: f64 = 16_384.0;

/// A digital channel's pulses by how long they last.
#[wasm_bindgen]
pub struct PulseLengths {
    channel: usize,
    counted: Counted,
    /// What they come to, once all are counted.
    lasts: Option<Lasts>,
}

/// The dots of a window's pulses, in a row `tall` CSS pixels high.
#[wasm_bindgen]
pub struct PulseDots {
    tall: f64,
    grid: Grid,
    dots: Dots,
}

impl PulseLengths {
    /// The row that shows `window` in `wide` by `tall` CSS pixels. None where there is no pulse.
    fn row(&self, window: Range<i64>, (wide, tall): (f64, f64)) -> Option<DotRow<'_>> {
        let lasts = self.lasts.as_ref()?;
        Some(DotRow {
            scale: lasts.scale()?,
            lasts,
            window,
            wide,
            tall,
        })
    }
}

impl Recording {
    /// What `lengths` come to, whose pulses are all counted by now.
    fn sum_up(&self, lengths: &mut PulseLengths) -> Result<(), JsError> {
        if lengths.lasts.is_none() {
            lengths.lasts = self.ask(|v| lengths.counted.lasts(v))?;
        }
        Ok(())
    }
}

#[wasm_bindgen]
impl Recording {
    /// The lengths of digital channel `channel`'s pulses, with none counted yet.
    #[wasm_bindgen(js_name = pulseLengths)]
    pub fn pulse_lengths(&self, channel: usize) -> PulseLengths {
        PulseLengths {
            channel,
            counted: Counted::new(channel),
            lasts: None,
        }
    }

    /// Where to part ticks `[start, end)` of digital channel `channel` into parts of about `edges` edges:
    /// its start, that of a block after every so many, and its end.
    #[wasm_bindgen(unchecked_return_type = "Float64Array | undefined")]
    pub fn parts(
        &self,
        channel: usize,
        start: f64,
        end: f64,
        edges: f64,
    ) -> Result<JsValue, JsError> {
        let kind = EdgeKind::Edge;
        let got = self.ask(|v| {
            let ends = [PairEnd { channel, kind }; 2];
            let reader = PairReader::new(v, ends, whole(start, end), &NEVER)?;
            reader.stretches(v, edges as u64)
        })?;
        Ok(got.map_or(JsValue::UNDEFINED, ticks_of))
    }

    /// Whether the blocks of channel `channel` over ticks `[from, to)` are here.
    pub fn here(&self, channel: usize, from: f64, to: f64) -> Result<Option<bool>, JsError> {
        let span = whole(from, to);
        self.ask(|v| blocks_here(v, channel, span.start, span.end).map(|()| true))
    }

    /// Counts the pulses that begin in ticks `[from, to)` into `lengths`.
    #[wasm_bindgen(js_name = countLengths)]
    pub fn count_lengths(
        &self,
        lengths: &mut PulseLengths,
        from: f64,
        to: f64,
    ) -> Result<Option<bool>, JsError> {
        let counted = &mut lengths.counted;
        self.ask(|v| counted.add(v, &whole(from, to), &NEVER).map(|()| true))
    }

    /// The dots of ticks `[start, end)`, none filled in yet, in a row `wide` and `tall` CSS pixels large.
    /// Every pulse is counted into `lengths` by now. Undefined where there is none.
    #[wasm_bindgen(js_name = pulseDots)]
    pub fn pulse_dots(
        &self,
        lengths: &mut PulseLengths,
        start: f64,
        end: f64,
        wide: f64,
        tall: f64,
    ) -> Result<Option<PulseDots>, JsError> {
        self.sum_up(lengths)?;
        let window = whole(start, end);
        let row = lengths.row(window, (wide.clamp(1.0, WIDEST), tall.clamp(1.0, WIDEST)));
        Ok(row.map(|row| {
            let grid = row.grid();
            PulseDots {
                tall: row.tall,
                dots: grid.empty(),
                grid,
            }
        }))
    }

    /// Puts the pulses that begin in ticks `[from, to)` of the window into `dots`.
    #[wasm_bindgen(js_name = fillDots)]
    pub fn fill_dots(
        &self,
        lengths: &PulseLengths,
        dots: &mut PulseDots,
        from: f64,
        to: f64,
    ) -> Result<Option<bool>, JsError> {
        let Some(lasts) = &lengths.lasts else {
            return Ok(Some(true));
        };
        let PulseDots { grid, dots, .. } = dots;
        self.ask(|v| {
            let part = whole(from, to);
            lasts.fill(v, grid, &part, dots, &NEVER).map(|()| true)
        })
    }
    /// `dots` for the page to paint, with `ratio` pixels to a CSS pixel. `covers` is three images one under
    /// another, whose alpha is what low pulses cover, what high ones do, and what those unlike the rest do.
    /// `marks` is each whole power of ten and what it says. `labels` is how long a pulse unlike the rest is,
    /// where there is room for that in a line `high`, `widths` being those of `letters`.
    #[wasm_bindgen(
        js_name = drawnDots,
        unchecked_return_type = "import('../../../web/src/render/lengths.ts').DotsDrawn | undefined"
    )]
    pub fn drawn_dots(
        &self,
        lengths: &PulseLengths,
        dots: &PulseDots,
        ratio: f64,
        high: f64,
        letters: &str,
        widths: &[f64],
    ) -> Result<JsValue, JsError> {
        let PulseDots { tall, grid, dots } = dots;
        let Some(row) = lengths.row(grid.window.clone(), (grid.across, *tall)) else {
            return Ok(JsValue::UNDEFINED);
        };
        let size = [row.wide, row.tall].map(|css| ((css * ratio).round() as usize).max(1));
        let covers = [Dots::LOW, Dots::HIGH, Dots::ODD]
            .map(|which| dots.covers(which, size.into(), ratio))
            .concat();
        let covers: Vec<u8> = covers.iter().flat_map(|&a| [0, 0, 0, a]).collect();
        let marks = row
            .scale
            .labels(0.0)
            .map(|(power, says)| object([("y", row.mark(power).into()), ("says", says.into())]));
        let own = self.ask(|v| Ok((v.timebase(), v.mapping(lengths.channel)?.m())))?;
        let says = |p: &Piece| {
            own.map(|(timebase, m)| format_brief(p.to.axis - p.from.axis, timebase, m))
                .unwrap_or_default()
        };
        let width = |c: char| {
            let at = letters.chars().position(|l| l == c);
            at.and_then(|at| widths.get(at)).copied().unwrap_or(high)
        };
        let labels = row.labels(dots, high, |p| says(p).chars().map(width).sum());
        let labels = labels.iter().map(|label| {
            let right = label.left - row.at(&label.pulse).0;
            object([
                ("from", (label.pulse.from.axis as f64).into()),
                ("right", right.into()),
                ("y", label.middle.into()),
                ("says", says(&label.pulse).into()),
            ])
        });
        Ok(object([
            ("covers", Uint8ClampedArray::from(&covers[..]).into()),
            ("wide", (size[0] as f64).into()),
            ("tall", (size[1] as f64).into()),
            ("marks", marks.collect::<Array>().into()),
            ("labels", labels.collect::<Array>().into()),
            ("odd", (dots.odd.len() as f64).into()),
        ]))
    }

    /// The pulse in the row of ticks `[start, end)`, `wide` and `tall` CSS pixels large, whose dot is
    /// nearest to (`x`, `y`), and `reach` from it at most: null where there is none. Every pulse is counted
    /// into `lengths` by now.
    #[expect(
        clippy::too_many_arguments,
        reason = "JavaScript passes each as a number"
    )]
    #[wasm_bindgen(
        js_name = pulseNear,
        unchecked_return_type = "import('../../../web/src/render/lengths.ts').Pulse | null | undefined"
    )]
    pub fn pulse_near(
        &self,
        lengths: &mut PulseLengths,
        start: f64,
        end: f64,
        wide: f64,
        tall: f64,
        x: f64,
        y: f64,
        reach: f64,
    ) -> Result<JsValue, JsError> {
        self.sum_up(lengths)?;
        let Some(row) = lengths.row(whole(start, end), (wide, tall)) else {
            return Ok(JsValue::NULL);
        };
        let got = self.ask(|v| row.near(v, (x, y), reach, &NEVER))?;
        let pulse = |p: Option<Piece>| {
            p.map_or(JsValue::NULL, |p| {
                let (_, y) = row.at(&p);
                object([
                    ("high", p.level.into()),
                    ("from", (p.from.axis as f64).into()),
                    ("to", (p.to.axis as f64).into()),
                    ("ticks", (p.length() as f64).into()),
                    ("y", y.into()),
                    ("ring", DotRow::RING.into()),
                ])
            })
        };
        Ok(got.map_or(JsValue::UNDEFINED, pulse))
    }
}
