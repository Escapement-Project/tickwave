//! A Decoders tab's words for settings and what can be added, for egui's tab and the browser's:
//! a setting's default, and its value as a form holds it; a setting's number in its notation, and
//! a number a reader types read back; a reader's value for a setting taken, or refused with what
//! the setting takes; a count with its thousands grouped; and which port a decoder reads another's
//! output by.

use escapement_tickwave_decode::{
    Definition, Name, Notation, Setting, SettingDecl, SettingType, Time,
};

pub use escapement_tickwave_decode::grouped;

/// A setting's whole number as its notation reads, decimal where it gives none: in hex, as
/// many digits as `max` takes. A negative one reads in decimal whatever the notation.
pub fn number(v: i64, notation: Option<Notation>, max: i64) -> String {
    let bits = 64 - max.max(1).leading_zeros() as usize;
    match notation {
        _ if v < 0 => v.to_string(),
        Some(Notation::Hex) => format!("0x{v:0w$X}", w = bits.div_ceil(4)),
        Some(Notation::Binary) => format!("0b{v:0bits$b}"),
        _ => v.to_string(),
    }
}

/// Setting `decl` as a Decoders tab names it: its label, else its key.
pub fn named(decl: &SettingDecl) -> &str {
    decl.label.as_deref().unwrap_or(&decl.name)
}

/// Setting `decl`'s default; none for a type this version doesn't know.
pub fn default_of(decl: &SettingDecl) -> Option<Setting> {
    Some(match &decl.ty {
        &SettingType::Flag { default } => Setting::Flag(default),
        &SettingType::Int { default, .. } => Setting::Int(default),
        SettingType::Choice { names, default } => Setting::Name(names.get(*default)?.clone()),
        SettingType::List { default, .. } => Setting::List(default.clone()),
        &SettingType::Time { default } => Setting::Time(default),
        _ => return None,
    })
}

/// A setting's value as a Decoders tab's form holds it: a flag, or what a reader types for it.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    Flag(bool),
    /// A whole number in its notation, a name, or a time as it reads.
    Text(String),
    /// A list's rows, each a whole number in its notation.
    Rows(Vec<String>),
}

/// Setting value `v` of `decl` as a form holds it; none for a value this version doesn't know.
pub fn typed(decl: &SettingDecl, v: &Setting) -> Option<Typed> {
    let max = match &decl.ty {
        &SettingType::Int { max, .. } | &SettingType::List { max, .. } => max,
        _ => i64::MAX,
    };
    Some(match v {
        &Setting::Flag(b) => Typed::Flag(b),
        &Setting::Int(i) => Typed::Text(number(i, decl.notation, max)),
        Setting::List(l) => Typed::Rows(l.iter().map(|&i| number(i, decl.notation, max)).collect()),
        Setting::Name(n) => Typed::Text(n.to_string()),
        Setting::Time(t) => Typed::Text(t.to_string()),
        _ => return None,
    })
}

/// Setting value `v` of `decl` as the Decoders tab says it: as a form holds it (`typed`), a flag as
/// on or off and a list's rows joined.
pub fn said(decl: &SettingDecl, v: &Setting) -> String {
    match typed(decl, v) {
        Some(Typed::Flag(b)) => if b { "on" } else { "off" }.to_owned(),
        Some(Typed::Text(t)) => t,
        Some(Typed::Rows(rows)) => rows.join(", "),
        None => String::new(),
    }
}

/// A whole number typed in decimal, or in hex or binary with `0x` or `0b`, `_` between digits.
pub fn parse(text: &str) -> Option<i64> {
    let t: String = text.trim().chars().filter(|&c| c != '_').collect();
    let (negative, t) = match t.strip_prefix('-') {
        Some(rest) => (true, rest.to_owned()),
        None => (false, t),
    };
    let lower = t.to_ascii_lowercase();
    let (radix, digits) = match (lower.strip_prefix("0x"), lower.strip_prefix("0b")) {
        (Some(h), _) => (16, h),
        (_, Some(b)) => (2, b),
        _ => (10, lower.as_str()),
    };
    // A second sign, or one after `0x`, is not a whole number written out.
    if !digits.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    let v = i64::from_str_radix(digits, radix).ok()?;
    Some(if negative { v.checked_neg()? } else { v })
}

/// The port `reader`'s input takes an analysis of definition `read` by, where it reads one: an
/// input that names the definition, or any, and every kind it reads in its schema.
pub fn reads(reader: &Definition, read: &Definition) -> Option<String> {
    let (_, input) = reader.upstream_input(&read.name)?;
    let held = |k: &Name| read.schema.kind_id(k).is_some();
    input.kinds.iter().all(held).then(|| input.port.to_string())
}

/// What setting `decl` takes, as a sentence: what a refused value is told.
pub fn takes(decl: &SettingDecl) -> String {
    match &decl.ty {
        SettingType::Flag { .. } => "On or off.".into(),
        &SettingType::Int { min, max, .. } => {
            let n = |x| number(x, decl.notation, max);
            format!("A whole number from {} to {}.", n(min), n(max))
        }
        SettingType::Choice { names, .. } => {
            let names: Vec<&str> = names.iter().map(|n| n.as_ref()).collect();
            format!("One of {}.", names.join(", "))
        }
        &SettingType::List {
            min, max, at_most, ..
        } => {
            let n = |x| number(x, decl.notation, max);
            format!(
                "At most {at_most} whole numbers, each from {} to {}.",
                n(min),
                n(max)
            )
        }
        SettingType::Time { .. } => "A number and its unit: s, ms, us, ns or ps.".into(),
        _ => "Nothing this version can set.".into(),
    }
}

/// A value a reader gave for a setting, before it is held to the setting's type: as a page's
/// control sends it, or as typed.
#[derive(Clone, Debug, PartialEq)]
pub enum Given<'a> {
    Flag(bool),
    Int(i64),
    /// A name, a time, or a whole number in any notation `parse` reads.
    Text(&'a str),
    /// A list's rows, each a whole number or its text.
    List(Vec<Given<'a>>),
    /// Anything else, which no setting takes.
    Other,
}

/// `given` as setting `decl`'s value, or what the setting takes (`takes`) where it isn't one.
pub fn value(decl: &SettingDecl, given: &Given<'_>) -> Result<Setting, String> {
    let refused = || takes(decl);
    let int = |g: &Given<'_>, min: i64, max: i64| {
        let v = match g {
            &Given::Int(v) => Some(v),
            Given::Text(t) => parse(t),
            _ => None,
        };
        v.filter(|v| (min..=max).contains(v)).ok_or_else(refused)
    };
    match (&decl.ty, given) {
        (SettingType::Flag { .. }, &Given::Flag(f)) => Ok(Setting::Flag(f)),
        (&SettingType::Int { min, max, .. }, g) => int(g, min, max).map(Setting::Int),
        (SettingType::Choice { names, .. }, Given::Text(t)) => (names.iter())
            .find(|n| n.as_ref() == *t)
            .map(|n| Setting::Name(n.clone()))
            .ok_or_else(refused),
        (
            &SettingType::List {
                min, max, at_most, ..
            },
            Given::List(rows),
        ) if rows.len() <= at_most => (rows.iter())
            .map(|g| int(g, min, max))
            .collect::<Result<_, _>>()
            .map(Setting::List),
        (SettingType::Time { .. }, Given::Text(t)) => {
            Time::parse(t).map(Setting::Time).ok_or_else(refused)
        }
        _ => Err(refused()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_number_reads_in_its_notation_and_is_typed_back() {
        let word = 0xFFFF_FFFF;
        assert_eq!(number(0x2477_0011, Some(Notation::Hex), word), "0x24770011");
        assert_eq!(number(1, Some(Notation::Hex), word), "0x00000001");
        assert_eq!(number(-1, Some(Notation::Hex), word), "-1");
        assert_eq!(number(5, Some(Notation::Binary), 7), "0b101");
        assert_eq!(number(4, None, 32), "4");
        for typed in ["0x24770011", "0X2477_0011", " 611778577 "] {
            assert_eq!(parse(typed), Some(0x2477_0011), "{typed}");
        }
        assert_eq!(parse("-1"), Some(-1));
        assert_eq!(parse("0b101"), Some(5));
        for typed in ["", "x", "0x", "1.5", "--1", "-+1", "0x-1"] {
            assert_eq!(parse(typed), None, "{typed}");
        }
    }

    /// A setting's name, default, and value as a form holds it and as the tab says it: its label
    /// else its key, a whole number in its notation, a list's rows so, a flag ticked and said on or
    /// off.
    #[test]
    fn a_setting_is_held_as_typed_and_said_from_that() {
        let list =
            SettingDecl::list("idr", -1..=0xFFFF_FFFF, 2, vec![0x10]).notation(Notation::Hex);
        let choice = SettingDecl::choice("mode", ["a", "b"], 1);
        let flag = SettingDecl::flag("on", true);
        let time = SettingDecl::time("gap", Time::us(5));
        assert_eq!(default_of(&list), Some(Setting::List(vec![0x10])));
        assert_eq!(default_of(&choice), Some(Setting::Name("b".into())));
        assert_eq!(default_of(&flag), Some(Setting::Flag(true)));
        let rows = Setting::List(vec![0x10, -1]);
        assert_eq!(
            typed(&list, &rows),
            Some(Typed::Rows(vec!["0x00000010".into(), "-1".into()]))
        );
        assert_eq!(said(&list, &rows), "0x00000010, -1");
        assert_eq!(
            typed(&flag, &Setting::Flag(false)),
            Some(Typed::Flag(false))
        );
        assert_eq!(said(&flag, &Setting::Flag(false)), "off");
        let gap = default_of(&time).unwrap();
        assert_eq!(typed(&time, &gap), Some(Typed::Text(said(&time, &gap))));
        assert_eq!(said(&time, &gap), Time::us(5).to_string());
        // Named by its label, else its key.
        assert_eq!(named(&flag), "on");
        assert_eq!(named(&flag.label("Overrun detection")), "Overrun detection");
    }

    /// A reader's values held to each type: taken where they fit, else refused with what the
    /// setting takes, whatever the junk, and never a panic.
    #[test]
    fn a_readers_value_is_taken_or_refused_with_what_the_setting_takes() {
        let int = SettingDecl::int("turnaround", 1..=4, 1).notation(Notation::Decimal);
        let list = SettingDecl::list("idr", -1..=0xFFFF_FFFF, 2, vec![]).notation(Notation::Hex);
        let choice = SettingDecl::choice("mode", ["a", "b"], 0);
        let time = SettingDecl::time("gap", Time::parse("1 us").unwrap());
        let flag = SettingDecl::flag("on", false);
        assert_eq!(value(&int, &Given::Int(2)), Ok(Setting::Int(2)));
        assert_eq!(value(&int, &Given::Text(" 0x3 ")), Ok(Setting::Int(3)));
        let row = Given::Text("0x2477_0011");
        assert_eq!(
            value(&list, &Given::List(vec![row, Given::Int(-1)])),
            Ok(Setting::List(vec![0x2477_0011, -1]))
        );
        assert_eq!(
            value(&choice, &Given::Text("b")),
            Ok(Setting::Name("b".into()))
        );
        assert!(matches!(
            value(&time, &Given::Text("2.5 ns")),
            Ok(Setting::Time(_))
        ));
        assert_eq!(value(&flag, &Given::Flag(true)), Ok(Setting::Flag(true)));
        let big = "9".repeat(4000);
        for junk in [
            Given::Text(""),
            Given::Text("abc"),
            Given::Text("0x"),
            Given::Text(&big),
            Given::Text("-9223372036854775808"),
            Given::Int(5),
            Given::Int(i64::MIN),
            Given::Flag(true),
            Given::Other,
            Given::List(vec![]),
        ] {
            assert_eq!(
                value(&int, &junk),
                Err("A whole number from 1 to 4.".into()),
                "{junk:?}"
            );
        }
        let three = Given::List(vec![Given::Int(0); 3]);
        for junk in [
            three,
            Given::List(vec![Given::Text("zz")]),
            Given::List(vec![Given::Int(1 << 40)]),
            Given::Text("1"),
        ] {
            assert_eq!(
                value(&list, &junk),
                Err("At most 2 whole numbers, each from -1 to 0xFFFFFFFF.".into()),
                "{junk:?}"
            );
        }
        assert_eq!(
            value(&choice, &Given::Text("c")),
            Err("One of a, b.".into())
        );
        assert_eq!(
            value(&time, &Given::Text("soon")),
            Err("A number and its unit: s, ms, us, ns or ps.".into())
        );
        assert_eq!(value(&flag, &Given::Text("on")), Err("On or off.".into()));
    }
}
