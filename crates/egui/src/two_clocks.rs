//! Two recordings of a merge whose clocks don't run alike: one is held at a place both have, and moved
//! anywhere else it stretches about that place. The Open page goes by the same rule
//! (`web/src/two-clocks.ts`), both held to testdata/view/two-clocks.json.

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_words::tr;

/// Where a recording lies on the merge's axis: its tick `x` at `align + floor(x × stretch)`. Its ticks
/// are the merge's, as long as its clock says they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lie {
    pub align: i64,
    pub stretch: Ratio,
}

/// A clock that is further off than one part in this many isn't lined up: the stretch stops there.
const FURTHEST: i128 = 10;
/// The most a stretch's denominator is, so that its product with a tick's own ratio stays exact.
const FINEST: u64 = 1 << 26;
/// A ratio's terms stay below this in a recording (FORMAT.md, "Times").
const TERM: u64 = 1 << 53;

impl Lie {
    /// Where tick `x` of the recording lies.
    pub fn place(self, x: i64) -> i64 {
        let lies = i128::from(self.align) + floor(x.into(), self.stretch);
        held(lies)
    }

    /// The recording's first tick that lies at merged tick `y` or later.
    pub fn tick(self, y: i64) -> i64 {
        let Self { align, stretch } = self;
        held(-floor(i128::from(align) - i128::from(y), inverse(stretch)))
    }

    /// The recording held at its tick `pin`, once its tick `at` is moved to merged tick `to`. `term` is
    /// the largest term of its sources' ticks as ratios of merged ones, which bounds the stretch's.
    pub fn stretched(self, pin: i64, at: i64, to: i64, term: u64) -> Self {
        let n = i128::from(to) - i128::from(self.place(pin));
        let d = i128::from(at) - i128::from(pin);
        let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
        let most = ((TERM - 1) / term.max(1) / 2).clamp(1, FINEST);
        let stretch = if d == 0 {
            return self;
        } else if (n - d).abs() * FURTHEST > d {
            ratio(FURTHEST + (n - d).signum(), FURTHEST)
        } else {
            nearest(n, d, most.into())
        };
        self.about(stretch, pin)
    }

    /// Let go: both clocks run alike again, and tick `pin` stays where it is.
    pub fn alike(self, pin: i64) -> Self {
        self.about(Ratio::ONE, pin)
    }

    /// Stretched by `stretch`, tick `pin` where it was.
    fn about(self, stretch: Ratio, pin: i64) -> Self {
        let align = i128::from(self.place(pin)) - floor(pin.into(), stretch);
        Self {
            align: held(align),
            stretch,
        }
    }
}

fn held(t: i128) -> i64 {
    t.clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

fn floor(x: i128, by: Ratio) -> i128 {
    (x * i128::from(by.num())).div_euclid(by.den().into())
}

fn inverse(r: Ratio) -> Ratio {
    ratio(r.den().into(), r.num().into())
}

/// `n / d`, both over 0 and within a `u64`.
fn ratio(n: i128, d: i128) -> Ratio {
    let term = |t: i128| u64::try_from(t).ok();
    (term(n).zip(term(d)))
        .and_then(|(n, d)| Ratio::new(n, d))
        .unwrap_or(Ratio::ONE)
}

/// The ratio nearest `n / d` whose denominator is `most` at most, in lowest terms.
fn nearest(n: i128, d: i128, most: i128) -> Ratio {
    // The convergents of its continued fraction, up to the last whose denominator fits.
    let (mut before, mut last) = ((0, 1), (1, 0));
    let (mut a, mut b) = (n, d);
    while b != 0 {
        let whole = a / b;
        let next = (before.0 + whole * last.0, before.1 + whole * last.1);
        if next.1 > most {
            break;
        }
        (before, last) = (last, next);
        (a, b) = (b, a - whole * b);
    }
    if b != 0 {
        // Between the last two of them, the furthest that fits may be nearer still.
        let k = (most - before.1) / last.1;
        let further = (before.0 + k * last.0, before.1 + k * last.1);
        if 2 * b * further.1 > d {
            last = further;
        }
    }
    ratio(last.0, last.1)
}

/// How far its clock is off, and which way: `38.0 ppm slow` for one whose ticks are to be longer. Empty
/// for one that runs alike.
pub fn drift_text(stretch: Ratio) -> String {
    let (n, d) = (i128::from(stretch.num()), i128::from(stretch.den()));
    let of = |parts: i128| (2 * (n - d).abs() * parts + d) / (2 * d);
    let (tenths, whole, hundredths) = (of(10_000_000), of(1_000_000), of(10_000));
    let far = match (tenths, whole) {
        _ if n == d => return String::new(),
        (0, _) => tr!("under 0.1 ppm").to_owned(),
        (..10_000, _) => format!("{}.{} ppm", tenths / 10, tenths % 10),
        (_, ..10_000) => format!("{},{:03} ppm", whole / 1000, whole % 1000),
        _ => format!("{}.{:02} %", hundredths / 100, hundredths % 100),
    };
    match n > d {
        true => tr!("{amount} slow", amount = far),
        false => tr!("{amount} fast", amount = far),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn ratio_of(v: &Value) -> Ratio {
        Ratio::new(v[0].as_u64().unwrap(), v[1].as_u64().unwrap()).unwrap()
    }

    #[test]
    fn a_recording_held_and_stretched_lies_as_the_shared_table_has_it() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/two-clocks.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for row in (table["tests"].as_array().unwrap().iter())
            .flat_map(|group| group["rows"].as_array().unwrap())
        {
            let a = &row["args"];
            let tick = |name: &str| a[name].as_i64().unwrap();
            let lie = || Lie {
                align: a["lie"][0].as_i64().unwrap(),
                stretch: ratio_of(&a["lie"][1]),
            };
            let got = match row["fn"].as_str().unwrap() {
                "stretched" => {
                    let term = a["term"].as_u64().unwrap_or(1);
                    let l = lie().stretched(tick("pin"), tick("at"), tick("to"), term);
                    json!([l.align, [l.stretch.num(), l.stretch.den()]])
                }
                "place" => json!(lie().place(tick("tick"))),
                "tick" => json!(lie().tick(tick("at"))),
                "drift" => json!(drift_text(ratio_of(&a["stretch"]))),
                other => panic!("no {other}"),
            };
            assert_eq!(got, row["expect"], "{row}");
        }
    }

    #[test]
    fn letting_go_leaves_the_pin_where_it_was() {
        let stretched = Lie {
            align: 187_312_300,
            stretch: Ratio::new(1_000_038, 1_000_000).unwrap(),
        };
        let alike = stretched.alike(22_687_700);
        assert_eq!(alike.stretch, Ratio::ONE);
        assert_eq!(alike.place(22_687_700), stretched.place(22_687_700));
        assert_ne!(alike.align, stretched.align);
    }
}
