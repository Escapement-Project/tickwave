//! What a channel worked out from others takes (testdata/view/worked-out.json holds both viewers to
//! the same): the inputs of a current, a power and a difference, with the channels that each can be,
//! a shunt's resistance times its amplifier's gain, and the two levels of a digital channel as they are
//! dragged.

/// What can be worked out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Make {
    /// From the voltage of a sensor, such as an amplifier over a shunt.
    #[default]
    Current,
    /// A voltage times a current.
    Power,
    /// One channel less another.
    Difference,
}

impl Make {
    pub const ALL: [Self; 3] = [Self::Current, Self::Power, Self::Difference];

    /// What a new channel is called while nobody says, where `taken` has none by that name: with a
    /// number after it where one has.
    pub fn name<'a>(self, taken: impl Iterator<Item = &'a str> + Clone) -> String {
        let own = match self {
            Self::Current => "I",
            Self::Power => "P",
            Self::Difference => "Difference",
        };
        numbered(own.to_owned(), taken)
    }
}

/// What a digital channel made from the one called `of` is called while nobody says.
pub fn digital_name<'a>(of: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    numbered(format!("{of} digital"), taken)
}

/// `own`, or where one of `taken` is that, with the first number after it that none has.
fn numbered<'a>(own: String, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    let free = |name: &String| !taken.clone().any(|t| t == name);
    let mut more = (2..).map(|n| format!("{own} {n}"));
    match free(&own) {
        true => own,
        false => more.find(free).unwrap_or_default(),
    }
}

/// One of the two levels that a digital channel is made at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    Low,
    High,
}

/// The levels, the low one first, as the reader takes the one `held` to `to`: neither goes past the
/// other. Where they are one, the way it goes says which is held.
pub fn dragged([low, high]: [f64; 2], held: End, to: f64) -> (End, [f64; 2]) {
    let held = match held {
        End::High if low == high && to < low => End::Low,
        End::Low if low == high && to > high => End::High,
        held => held,
    };
    let at = match held {
        End::Low => [to.min(high), high],
        End::High => [low, to.max(low)],
    };
    (held, at)
}

/// An analog channel to work from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// What it goes by, whatever its name.
    pub key: String,
    pub name: String,
    /// The name it shows under, which `name` ends in where it's the longer.
    pub shown: String,
    /// Empty where nobody has said it.
    pub unit: String,
    /// It is a sensor's reading, worked out itself, which only a power takes.
    pub added: bool,
}

/// What `make` is worked out from: the word at each input, and which of the channels `all` it can be.
/// One without a unit can be either factor of a power, for the reader to give it one.
pub fn inputs(make: Make, all: &[Choice]) -> Vec<(&'static str, Vec<&Choice>)> {
    let stored = || all.iter().filter(|c| !c.added);
    let within = |unit: &str| {
        let fits = |c: &&Choice| c.unit.is_empty() || c.unit.ends_with(unit);
        all.iter().filter(fits).collect()
    };
    match make {
        Make::Current => {
            let sensors = stored().filter(|c| !c.unit.ends_with('A'));
            vec![("Sensor", sensors.collect())]
        }
        Make::Power => vec![("Voltage", within("V")), ("Current", within("A"))],
        Make::Difference => vec![("This", stored().collect()), ("less", stored().collect())],
    }
}

/// `a` times `b`, as exact as they are typed, with a point or a comma; None where one isn't a number
/// over 0.
pub fn product(a: &str, b: &str) -> Option<String> {
    let ((a, places), (b, more)) = (decimal(a)?, decimal(b)?);
    let places = places + more;
    let digits = format!("{:0>1$}", u128::from(a) * u128::from(b), places + 1);
    let (whole, part) = digits.split_at(digits.len() - places);
    Some(match part.trim_end_matches('0') {
        "" => whole.to_owned(),
        part => format!("{whole}.{part}"),
    })
}

/// The digits of `text`, a decimal over 0, as a whole number, and how many of them stand after its
/// point.
fn decimal(text: &str) -> Option<(u64, usize)> {
    let text = text.trim();
    let (whole, part) = text.split_once(['.', ',']).unwrap_or((text, ""));
    let digits = [whole, part].concat();
    let digits = Some(digits).filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
    let number = digits.parse().ok().filter(|&n| n > 0)?;
    Some((number, part.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// testdata/view/worked-out.json, which the page reads too.
    #[test]
    fn the_shared_table_holds() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/worked-out.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let rows = (table["tests"].as_array().unwrap().iter())
            .flat_map(|group| group["rows"].as_array().unwrap());
        let mut read = 0;
        for row in rows {
            let a = &row["args"];
            let text = |of: &Value, key: &str| of[key].as_str().unwrap().to_owned();
            let is = match row["fn"].as_str().unwrap() {
                "inputs_of" => {
                    let choice = |c: &Value| Choice {
                        key: text(c, "key"),
                        name: text(c, "name"),
                        shown: text(c, "name"),
                        unit: text(c, "unit"),
                        added: c["added"].as_bool().unwrap(),
                    };
                    let all: Vec<Choice> = a["of"].as_array().unwrap().iter().map(choice).collect();
                    let make = match a["make"].as_str().unwrap() {
                        "current" => Make::Current,
                        "power" => Make::Power,
                        "difference" => Make::Difference,
                        other => panic!("{other}"),
                    };
                    let keys = |of: Vec<&Choice>| of.iter().map(|c| c.key.clone()).collect();
                    let laid = inputs(make, &all).into_iter();
                    json!(
                        laid.map(|(w, of)| (w, keys(of)))
                            .collect::<Vec<(_, Vec<_>)>>()
                    )
                }
                "product" => json!(product(&text(a, "a"), &text(a, "b"))),
                "digital_name" => {
                    let taken: Vec<String> = serde_json::from_value(a["taken"].clone()).unwrap();
                    json!(digital_name(
                        &text(a, "of"),
                        taken.iter().map(String::as_str)
                    ))
                }
                "dragged" => {
                    let held = match a["held"].as_str().unwrap() {
                        "low" => End::Low,
                        "high" => End::High,
                        other => panic!("{other}"),
                    };
                    let at = serde_json::from_value(a["at"].clone()).unwrap();
                    let (held, at) = dragged(at, held, a["to"].as_f64().unwrap());
                    let held = match held {
                        End::Low => "low",
                        End::High => "high",
                    };
                    json!([held, at])
                }
                other => panic!("{other}"),
            };
            assert_eq!(is, row["expect"], "{a}");
            read += 1;
        }
        assert_eq!(read, 23, "the table's rows");
    }

    #[test]
    fn a_name_that_is_taken_has_a_number_after_it() {
        let name = |taken: &[&str]| Make::Power.name(taken.iter().copied());
        assert_eq!(name(&["V", "I"]), "P");
        assert_eq!(name(&["P", "I"]), "P 2");
        assert_eq!(name(&["P 2", "P", "P 4"]), "P 3");
    }
}
