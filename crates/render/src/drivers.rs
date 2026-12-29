//! Who drives a wire, as a view draws it (ANNOTATIONS.md, "Roles"): its line in the look of the role that
//! has it, stretch by stretch, and under its name a key of those roles.

use std::collections::BTreeMap;
use std::ops::Range;

use escapement_tickwave_present::driver_paint;
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::format::annotations::roles::Role;
use escapement_tickwave_view::overlay::swatch_length;
use escapement_tickwave_view::roles::{self, Dash, Host, LookColour, stretches_by_place};

use crate::decoded::{self, Decode};
use crate::plot::{LABEL_PX, LINE_WEIGHT, View};
use crate::rows::NAME_PX;
use crate::scene::{Item, Paint, Pen, Stroke};
use crate::text::{Face, Text, elide};

/// A key's line is this tall, in CSS px, and its swatch at least this long.
const LINE: f64 = LABEL_PX + 3.0;
const SWATCH: f64 = 18.0;
const GAP: f64 = 4.0;

static TRACE: Pen = Pen::plain(Paint::Trace);

/// A wire that a role drives somewhere in the window.
struct Driven {
    /// From tick to tick, by the role's place: of two over one place, the later draws it.
    spans: Vec<(i64, i64, usize)>,
    /// Where nothing says who drives it.
    plain: Pen,
    /// The roles its key says, by their places: none where all of them draw alike.
    key: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Drivers {
    /// The sidecar's, then those of the decoders that it doesn't declare.
    pub roles: Vec<Role>,
    pens: Vec<Pen>,
    /// By channel.
    wires: BTreeMap<usize, Driven>,
}

impl Drivers {
    /// Those of `rec`'s wires over `window`, drawn `width` CSS px wide, a trace in ink but where it is
    /// `coloured`: as the annotations say, over what `decode` read. A decoder that only counts its items there says nothing of who drove
    /// them, and its wire is in the second ink.
    pub fn of(
        rec: &Recording,
        decode: Option<&Decode>,
        (window, width): (&Range<i64>, f64),
        coloured: bool,
    ) -> Self {
        let lanes = decode.map_or(&[][..], |d| &d.running.lanes);
        let declared = rec.roles().unwrap_or_default();
        let roles = decoded::roles(declared, lanes);
        let place = |name: &str| roles.iter().position(|r| r.name == name);
        let mut wires: BTreeMap<usize, Driven> = BTreeMap::new();
        let wire = || Driven {
            spans: vec![],
            plain: Pen::plain(Paint::Trace),
            key: vec![],
        };
        for (channel, k) in decode.iter().flat_map(|d| d.running.painted()) {
            let (Some(c), Some(d)) = (rec.channel(&channel), decode) else {
                continue;
            };
            let (lane, src) = (&lanes[k], d.running.source(k, window));
            let of = wires.entry(c).or_insert_with(wire);
            if src.counted(window, width as f32) {
                of.plain = Pen::plain(Paint::Role("ink-2"));
                continue;
            }
            let (map, schema) = (lane.map, &lane.schema);
            let paint = driver_paint(schema, src.items, src.density, &map, window, width as f32);
            of.spans.extend(paint.into_iter().filter_map(|p| {
                let role = place(schema.roles.get(usize::from(p.role))?)?;
                Some((p.span.start, p.span.end, role))
            }));
        }
        // A sidecar that doesn't read paints nothing.
        for paint in rec.paints(window.clone()).unwrap_or_default() {
            let Some(role) = place(&paint.role) else {
                continue;
            };
            let on = rec.channels().iter().enumerate();
            let on =
                on.filter(|(_, ch)| paint.channels.is_empty() || paint.channels.contains(&ch.name));
            for (c, _) in on {
                let of = wires.entry(c).or_insert_with(wire);
                of.spans.push((paint.span.start, paint.span.end, role));
            }
        }
        let pens: Vec<Pen> = (0..roles.len()).map(|k| pen(&roles, k)).collect();
        for wire in wires.values_mut() {
            let mut key: Vec<usize> = wire.spans.iter().map(|&(.., role)| role).collect();
            key.sort_unstable();
            key.dedup();
            let looks = |&k: &usize| (colours(&roles, k, coloured), &pens[k].dash, pens[k].weight);
            if key.len() < 2 || key.iter().any(|k| looks(k) != looks(&key[0])) {
                wire.key = key;
            }
        }
        Self { roles, pens, wires }
    }

    /// Channel `c`'s `count` columns, a device px each across `v`'s plot, cut where another role
    /// draws them.
    pub fn strokes(&self, c: usize, v: &View, count: usize) -> Vec<Stroke<'_>> {
        let whole = |pen| {
            vec![Stroke {
                from: 0,
                to: count,
                pen,
            }]
        };
        let Some(wire) = self.wires.get(&c) else {
            return whole(&TRACE);
        };
        let l = v.layout;
        let per = count as f64 / (l.right - l.left);
        let column = |t: i64| ((v.x(t as f64) - l.left) * per).round() as i64;
        let spans = wire
            .spans
            .iter()
            .map(|&(a, b, role)| (column(a), column(b), role));
        let cut = stretches_by_place(&spans.collect::<Vec<_>>(), 0, count as i64);
        let strokes = cut.into_iter().map(|s| Stroke {
            from: s.px0 as usize,
            to: s.px1 as usize,
            pen: s.role.map_or(&wire.plain, |k| &self.pens[k]),
        });
        let strokes: Vec<_> = strokes.collect();
        if strokes.is_empty() {
            whole(&wire.plain)
        } else {
            strokes
        }
    }

    fn key(&self, c: usize) -> impl ExactSizeIterator<Item = (&str, &Pen)> {
        let key = self.wires.get(&c).map_or(&[][..], |wire| &wire.key);
        key.iter().map(|&k| (&*self.roles[k].label, &self.pens[k]))
    }

    /// The least height the row of channel `c` holds its name and its key in; None without one.
    pub fn least(&self, c: usize) -> Option<f64> {
        let lines = self.key(c).len();
        (lines > 0).then(|| (lines + 1) as f64 * LINE + 12.0)
    }

    /// How wide channel `c`'s key is.
    pub fn width(&self, text: &Text, c: usize) -> f64 {
        let label = |s: &str| f64::from(text.width(Face::Text400, LABEL_PX as f32, s));
        let widths = self
            .key(c)
            .map(|(says, pen)| swatch(pen) + GAP + label(says));
        widths.fold(0.0, f64::max)
    }

    /// Where the middle of channel `c`'s name goes in a row: over its key, where it has one.
    pub fn name_at(&self, c: usize, (top, height): (f64, f64)) -> f64 {
        top + (height - self.key(c).len() as f64 * LINE) / 2.0
    }

    /// The key under channel `c`'s name, from `x` to `end`.
    pub fn draw_key(
        &self,
        text: &Text,
        c: usize,
        row: (f64, f64),
        (x, end): (f64, f64),
        s: f64,
        out: &mut Vec<Item>,
    ) {
        let under = self.name_at(c, row) + NAME_PX / 2.0 + LINE / 2.0;
        for (at, (says, pen)) in self.key(c).enumerate() {
            let (y, long) = (under + at as f64 * LINE, swatch(pen));
            let width = LINE_WEIGHT + pen.weight;
            out.push(Item::Path {
                runs: vec![vec![(x * s, y * s), ((x + long) * s, y * s)]],
                width: width * s,
                paint: pen.paint,
                dash: (pen.dash.as_ref()).map(|d| crate::scene::Dash {
                    pattern: d.iter().map(|w| w * width * s).collect(),
                    offset: 0.0,
                }),
            });
            let from = x + long + GAP;
            let measure = |t: &str| text.width(Face::Text400, LABEL_PX as f32, t);
            let Some(says) = elide(says, (end - from) as f32, 1, measure) else {
                continue;
            };
            text.draw(Face::Text400, &says);
            out.push(Item::Text {
                x: from * s,
                y: (y + 4.0) * s,
                face: Face::Text400,
                size: LABEL_PX * s,
                paint: Paint::Role("ink-2"),
                text: says,
                squeeze: None,
            });
        }
    }
}

fn swatch(pen: &Pen) -> f64 {
    let dash = pen.dash.clone().map_or(Dash::Solid, Dash::Pattern);
    swatch_length(&dash, LINE_WEIGHT + pen.weight, SWATCH)
}

/// Role `k`'s colour by day and by night, to tell whether two draw alike.
fn colours(roles: &[Role], k: usize, coloured: bool) -> [Option<LookColour<()>>; 2] {
    let look = |night| roles::look(roles, &roles[k].name, Host::default(), night);
    [false, true].map(|night| match look(night)?.colour {
        LookColour::Trace if !coloured => Some(LookColour::Ink),
        colour => Some(colour),
    })
}

/// Role `k`'s.
fn pen(roles: &[Role], k: usize) -> Pen {
    let look = roles::look::<()>(roles, &roles[k].name, Host::default(), false);
    let (weight, dash) = look.map_or((0.0, Dash::Solid), |l| (l.weight, l.dash));
    Pen {
        paint: Paint::Driver(k),
        weight,
        dash: match dash {
            Dash::Solid => None,
            Dash::Pattern(d) => Some(d),
        },
    }
}
