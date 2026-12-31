//! The figures a note states of its own (ANNOTATIONS.md, "Values"), as its form has them: a line for
//! each, its name and what it is, and one more that is empty.

use std::collections::{BTreeMap, BTreeSet};

use escapement_tickwave_words::tr;

/// One of a line's two fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shelf) enum Part {
    Name,
    Is,
}

/// A field of the line of this key.
pub(in crate::shelf) type At = (u64, Part);

#[derive(Default)]
pub(in crate::shelf) struct Line {
    /// Its own while others come and go.
    pub key: u64,
    pub name: String,
    pub is: String,
    /// What is wrong with it, said of one of its fields.
    pub wrong: Option<(Part, String)>,
}

impl Line {
    fn empty(&self) -> bool {
        self.name.trim().is_empty() && self.is.trim().is_empty()
    }
}

pub(in crate::shelf) struct Stated {
    lines: Vec<Line>,
    /// How many lines there have been.
    made: u64,
}

impl Stated {
    pub fn new(values: BTreeMap<String, String>) -> Self {
        let mut stated = Self {
            lines: Vec::new(),
            made: 0,
        };
        for (name, is) in values {
            stated.add(name, is);
        }
        stated.changed();
        stated
    }

    /// What each is, by its name.
    pub fn values(&self) -> BTreeMap<String, String> {
        let given = self.lines.iter().filter(|l| !l.empty());
        let trimmed = |text: &str| text.trim().to_owned();
        given.map(|l| (trimmed(&l.name), trimmed(&l.is))).collect()
    }

    pub fn lines(&mut self) -> &mut [Line] {
        &mut self.lines
    }

    /// The reader wrote in a line: one empty line ends them.
    pub fn changed(&mut self) {
        while let [.., last, end] = &self.lines[..]
            && last.empty()
            && end.empty()
        {
            self.lines.pop();
        }
        if self.lines.last().is_none_or(|last| !last.empty()) {
            self.add(String::new(), String::new());
        }
    }

    /// Takes out the line of this key, and gives the one the reader goes on at.
    pub fn take(&mut self, key: u64) -> At {
        let at = self.lines.iter().position(|l| l.key == key);
        if let Some(at) = at {
            self.lines.remove(at);
        }
        self.changed();
        let next = at.unwrap_or(0).min(self.lines.len() - 1);
        (self.lines[next].key, Part::Name)
    }

    /// Says a name that is there twice where it is again, and gives that: the second would take the
    /// first's place.
    pub fn twice(&mut self) -> Option<At> {
        let mut names = BTreeSet::new();
        for line in self.lines.iter_mut().filter(|l| !l.empty()) {
            let name = line.name.trim().to_owned();
            if names.contains(&name) {
                line.wrong = Some((Part::Name, tr!("{name} is there already", name)));
                return Some((line.key, Part::Name));
            }
            names.insert(name);
        }
        None
    }

    /// Says `why`, a line of what the sidecar's check has, at the figure it is of, and gives that
    /// field; None where it is of something else.
    pub fn refused(&mut self, why: &str) -> Option<At> {
        let of = why
            .split_once("values: ")
            .filter(|(before, _)| before.is_empty() || before.ends_with(": "));
        let (_, of) = of?;
        let about = |line: &Line| {
            let (name, is) = (line.name.trim(), line.is.trim());
            if of.starts_with(&format!("name {name:?} is ")) {
                return Some(Part::Name);
            }
            (of.starts_with(&format!("{name} = {is:?} "))).then_some(Part::Is)
        };
        let given = self.lines.iter_mut().filter(|l| !l.empty());
        let (line, part) = given
            .filter_map(|l| about(l).map(|part| (l, part)))
            .next()?;
        line.wrong = Some((part, of.to_owned()));
        Some((line.key, part))
    }

    fn add(&mut self, name: String, is: String) {
        self.made += 1;
        self.lines.push(Line {
            key: self.made,
            name,
            is,
            wrong: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stated(of: &[(&str, &str)]) -> Stated {
        Stated::new(
            of.iter()
                .map(|&(name, is)| (name.into(), is.into()))
                .collect(),
        )
    }

    fn lines(s: &mut Stated) -> Vec<String> {
        let line = |l: &mut Line| format!("{} {}", l.name, l.is).trim().to_owned();
        s.lines().iter_mut().map(line).collect()
    }

    /// Writes `text` in the line at place `k`.
    fn write(s: &mut Stated, k: usize, name: &str, is: &str) {
        let line = &mut s.lines()[k];
        (line.name, line.is) = (name.into(), is.into());
        s.changed();
    }

    #[test]
    fn one_empty_line_ends_them_whatever_is_written_and_taken_out() {
        let mut s = stated(&[("asked", "50 MHz")]);
        assert_eq!(lines(&mut s), ["asked 50 MHz", ""]);
        write(&mut s, 1, "read", "17");
        assert_eq!(lines(&mut s), ["asked 50 MHz", "read 17", ""]);
        write(&mut s, 1, " ", "");
        assert_eq!(lines(&mut s).len(), 2, "one is enough");
        let key = s.lines()[0].key;
        let next = s.lines()[1].key;
        assert_eq!(s.take(key), (next, Part::Name));
        assert_eq!(lines(&mut s), [""]);
        assert!(s.values().is_empty());
    }

    #[test]
    fn a_name_there_twice_is_said_where_it_is_again() {
        let mut s = stated(&[("asked", "50 MHz")]);
        assert_eq!(s.twice(), None);
        write(&mut s, 1, " asked ", "17");
        let second = s.lines()[1].key;
        assert_eq!(s.twice(), Some((second, Part::Name)));
        let wrong = s.lines()[1].wrong.clone();
        assert_eq!(wrong, Some((Part::Name, "asked is there already".into())));
        assert_eq!(s.lines()[0].wrong, None);
    }

    /// As the sidecar's check words it, on the first line after what the viewer puts before that, and on
    /// one of its own. What is of something else is left to be said of the note.
    #[test]
    fn what_is_wrong_with_a_figure_is_said_of_its_field() {
        let mut s = stated(&[("Write data", "17"), ("asked", "50MHz")]);
        let [write, asked] = [0, 1].map(|k| s.lines()[k].key);
        let name = "name \"Write data\" is not lower-case letters";
        let is = "asked = \"50MHz\" is not a decimal";
        let why = format!("the annotations: annotation 2 (\"own\"): values: {name}");
        assert_eq!(s.refused(&why), Some((write, Part::Name)));
        assert_eq!(s.refused(&format!("values: {is}")), Some((asked, Part::Is)));
        assert_eq!(s.lines()[0].wrong, Some((Part::Name, name.into())));
        assert_eq!(s.lines()[1].wrong, Some((Part::Is, is.into())));
        for other in [
            "values: gone = \"1\" is not",
            "id: \"a b\" has a space",
            "label values: asked",
        ] {
            assert_eq!(s.refused(other), None, "{other}");
        }
    }
}
