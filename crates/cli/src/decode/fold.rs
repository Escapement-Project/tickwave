//! What repeats in `tickwave decode --list`, written once: a probe that asks a chip that isn't there
//! gives the same few lines a thousand times over.

use std::collections::VecDeque;
use std::io::{self, Write};

use escapement_tickwave_view::readouts::format_count;

/// The most lines of a group that repeats: a transfer's items and those of the decoders stacked on
/// it, a few transfers over.
const GROUP: usize = 64;
/// The groups alike, one after another, that are written as one and a count.
const ALIKE: usize = 3;

#[derive(Clone, Debug)]
pub struct Line {
    /// When it starts, as it is written.
    pub time: String,
    /// How long after all before it had ended that is, where that was asked for: a group's lines
    /// may differ in it, as in their times.
    pub gap: Option<String>,
    /// The rest of it.
    pub says: String,
    /// It starts something: a line of text, or an item of a wire's own that is part of no other. A
    /// group is cut before one where it holds one.
    pub starts: bool,
}

/// A group that repeats, written once already.
struct Repeating {
    group: Vec<Line>,
    /// How often it came again.
    more: i64,
    /// When it last began.
    last: String,
    /// The lines since that are the group's so far.
    begun: Vec<Line>,
}

/// Writes lines to `out` as they come, a few held back.
pub struct Folded<'a> {
    out: &'a mut dyn Write,
    /// The last lines, not written yet.
    held: VecDeque<Line>,
    /// For each length of group, from one line: how many lines up to the last are each as the one
    /// that far before it.
    alike: [usize; GROUP],
    repeating: Option<Repeating>,
}

impl<'a> Folded<'a> {
    pub fn new(out: &'a mut dyn Write) -> Self {
        Self {
            out,
            held: VecDeque::new(),
            alike: [0; GROUP],
            repeating: None,
        }
    }

    pub fn push(&mut self, line: Line) -> io::Result<()> {
        let Some(r) = &mut self.repeating else {
            return self.hold(line);
        };
        if r.group[r.begun.len()].says == line.says {
            r.begun.push(line);
            if r.begun.len() == r.group.len() {
                r.more += 1;
                r.last = r.begun.swap_remove(0).time;
                r.begun.clear();
            }
            return Ok(());
        }
        for begun in self.end()? {
            self.push(begun)?;
        }
        self.push(line)
    }

    /// Writes what is held.
    pub fn finish(mut self) -> io::Result<()> {
        let begun = self.end()?;
        for line in self.held.iter().chain(&begun) {
            write(self.out, line)?;
        }
        Ok(())
    }

    /// Holds `line`, and folds the lines held where it ends a group's third time in a row.
    fn hold(&mut self, line: Line) -> io::Result<()> {
        for (n, alike) in self.alike.iter_mut().enumerate() {
            let before = self.held.len().checked_sub(n + 1);
            *alike = match before.is_some_and(|b| self.held[b].says == line.says) {
                true => *alike + 1,
                false => 0,
            };
        }
        self.held.push_back(line);
        let repeats = (1..=GROUP).find(|&n| {
            let from = self.held.len().checked_sub(ALIKE * n);
            self.alike[n - 1] >= (ALIKE - 1) * n && from.is_some_and(|from| self.starts(from, n))
        });
        if let Some(n) = repeats {
            return self.fold(n);
        }
        if self.held.len() >= ALIKE * GROUP
            && let Some(line) = self.held.pop_front()
        {
            write(self.out, &line)?;
        }
        Ok(())
    }

    /// The `n` lines held from the `from`th on are a group to show: they begin with what starts
    /// something, or hold nothing that does.
    fn starts(&self, from: usize, n: usize) -> bool {
        self.held[from].starts || !self.held.range(from..from + n).any(|l| l.starts)
    }

    /// Writes what is held up to the first of the last `ALIKE` groups of `n` lines, which repeats.
    fn fold(&mut self, n: usize) -> io::Result<()> {
        let groups = self.held.split_off(self.held.len() - ALIKE * n);
        for line in self.held.drain(..).chain(groups.range(..n).cloned()) {
            write(self.out, &line)?;
        }
        self.repeating = Some(Repeating {
            last: groups[(ALIKE - 1) * n].time.clone(),
            group: groups.into_iter().take(n).collect(),
            more: ALIKE as i64 - 1,
            begun: vec![],
        });
        Ok(())
    }

    /// Ends the group that repeats, if one does: says how often it came, and gives the lines of it
    /// that came after its last whole one.
    fn end(&mut self) -> io::Result<Vec<Line>> {
        let Some(r) = self.repeating.take() else {
            return Ok(vec![]);
        };
        let more = format_count(r.more);
        match r.group.len() {
            1 => writeln!(
                self.out,
                "# the line above comes {more} times more, the last at {}",
                r.last
            )?,
            n => writeln!(
                self.out,
                "# the {n} lines above come {more} times more, the last from {}",
                r.last
            )?,
        }
        Ok(r.begun)
    }
}

fn write(out: &mut dyn Write, line: &Line) -> io::Result<()> {
    match &line.gap {
        Some(gap) => writeln!(out, "{}  {gap}  {}", line.time, line.says),
        None => writeln!(out, "{}  {}", line.time, line.says),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `lines` folded, each a word, at its place as its time. A capital starts something.
    fn folded(lines: &str) -> String {
        let mut out = vec![];
        let mut folded = Folded::new(&mut out);
        for (at, says) in lines.split_whitespace().enumerate() {
            let line = Line {
                time: at.to_string(),
                gap: None,
                says: says.into(),
                starts: says.starts_with(char::is_uppercase),
            };
            folded.push(line).unwrap();
        }
        folded.finish().unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn three_groups_alike_are_one_and_a_count() {
        let more = |n: usize, times: usize, last: usize| {
            format!("# the {n} lines above come {times} times more, the last from {last}\n")
        };
        assert_eq!(folded("a a"), "0  a\n1  a\n");
        assert_eq!(
            folded("x a a a a b"),
            "0  x\n1  a\n# the line above comes 3 times more, the last at 4\n5  b\n"
        );
        assert_eq!(folded("a b a b"), "0  a\n1  b\n2  a\n3  b\n");
        assert_eq!(
            folded("x a b a b a b a b y"),
            format!("0  x\n1  a\n2  b\n{}9  y\n", more(2, 3, 7))
        );
        let poll = "T request none ack ";
        assert_eq!(
            folded(&poll.repeat(1000)),
            format!("0  T\n1  request\n2  none\n3  ack\n{}", more(4, 999, 3996))
        );
    }

    /// What came of a group after its last whole one is written as it is, and can start another.
    #[test]
    fn what_ends_a_group_is_written_whole() {
        assert_eq!(
            folded("a b c a b c a b c a b b b"),
            "0  a\n1  b\n2  c\n# the 3 lines above come 2 times more, the last from 6\n\
             9  a\n10  b\n# the line above comes 2 times more, the last at 12\n"
        );
    }

    /// The line before a transfer that repeats is often its last one's too, and the group still
    /// starts with the transfer.
    #[test]
    fn a_group_starts_with_what_starts_something() {
        assert_eq!(
            folded("U ack T ack T ack T ack V"),
            "0  U\n1  ack\n2  T\n3  ack\n\
             # the 2 lines above come 2 times more, the last from 6\n8  V\n"
        );
    }

    #[test]
    fn a_group_longer_than_is_looked_for_is_written_each_time() {
        let group = |n: usize| (0..n).map(|k| format!("w{k} ")).collect::<String>();
        let lines = |n: usize| folded(&group(n).repeat(3)).lines().count();
        assert_eq!(lines(GROUP), GROUP + 1);
        assert_eq!(lines(GROUP + 1), 3 * (GROUP + 1));
        // One that ends as what came before it did is seen a group later.
        let ends = group(GROUP - 1);
        let late = folded(&format!("{ends}{}", format!("T {ends}").repeat(3)));
        assert_eq!(late.lines().count(), GROUP - 1 + GROUP + 1);
    }

    /// Every line is written or counted, in its order, whatever repeats.
    #[test]
    fn nothing_is_lost() {
        let mut seed = 1u32;
        for _ in 0..2000 {
            let words: Vec<&str> = (0..40)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    ["a", "b", "T"][(seed >> 16) as usize % 3]
                })
                .collect();
            let given = words.join(" ");
            let mut got: Vec<String> = vec![];
            let mut run = 0;
            for line in folded(&given).lines() {
                let Some(count) = line.strip_prefix("# the ") else {
                    run += 1;
                    got.push(line.split("  ").nth(1).unwrap().into());
                    continue;
                };
                let words: Vec<&str> = count.split(' ').collect();
                let (n, times) = match words[0] {
                    "line" => (1, words[3]),
                    n => (n.parse().unwrap(), words[4]),
                };
                assert!(run >= n, "{given}: {count}");
                let group = got[got.len() - n..].to_vec();
                (0..times.parse().unwrap()).for_each(|_| got.extend(group.clone()));
                run = 0;
            }
            assert_eq!(got, words, "{given}");
        }
    }
}
