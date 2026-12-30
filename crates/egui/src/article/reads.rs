//! What the links and figures of an article have read, by their citations: each once, however many
//! show it, and kept while the article is. A note comes of the sidecar, an item or an alias of the
//! decode, and what a figure draws of either is read over a stretch of its own, wherever the view
//! stands: its channels by the viewer's own thread, its row by the decode's worker.

use std::collections::HashMap;
use std::ops::Range;

use egui::Context;
use escapement_tickwave_decode::Id;
use escapement_tickwave_view::format::annotations::Annotation;

use crate::Decode;
use crate::decode::Phase;
use crate::decode::aside::{self, Known, Row, stands};
use crate::viewer::{
    FigureAsk, FigureChannels, FigureFailed, FigureOf, FigureRead, Pending, Viewer, stretch_of,
};

/// The recording and the moves that something was read with (`Viewer::read_as`).
type Of = (u64, u64, Vec<(usize, i64)>);
/// A citation, and how many columns its channels are read in: none for the words alone.
type Asked = (String, Option<u32>);
type Answers = Vec<Result<Option<FigureRead>, FigureFailed>>;

#[derive(Default)]
pub(crate) struct Reads {
    of: Option<Of>,
    /// The run of the decode (`Inner::run`) that its items were read of.
    run: u64,
    cited: HashMap<String, Cited>,
    /// What the viewer reads, and for what.
    pending: Option<(Vec<Asked>, Pending<Answers>)>,
    /// The decode has been asked for rows that aren't kept.
    aside: bool,
    pass: u64,
}

#[derive(Default)]
struct Cited {
    stands: Stands,
    /// Its row in the decode, or why it has none, once a figure drew it.
    row: Option<Result<Row, String>>,
    /// Its channels, for each width it is drawn at.
    drawn: Vec<Drawn>,
    /// How often any of this changed.
    stamp: u64,
    /// The last pass that asked for it.
    pass: u64,
}

struct Drawn {
    columns: u32,
    read: Option<FigureChannels>,
    pass: u64,
}

enum Stands {
    /// Looked for in the sidecar, again where a read of it failed as this says.
    Unread(String),
    /// In no sidecar: the decode is asked for it, which waits for what this says.
    Decodes(Option<Known>, String),
    /// There is none, and why.
    No(Option<Known>, String),
    Is(Known),
}

impl Default for Stands {
    fn default() -> Self {
        Self::Unread(String::new())
    }
}

/// What a citation names, as far as it's known: an item with its own words before it's decoded, and
/// where it won't be.
pub(crate) enum Says<'a> {
    /// And what it waits for, where that takes longer than a read.
    Waits(Option<Figure<'a>>, &'a str),
    No(Option<Figure<'a>>, &'a str),
    Is(Figure<'a>),
}

pub(crate) struct Figure<'a> {
    pub note: &'a Annotation,
    /// The lane of its analysis and its id, where the decode has it.
    pub item: Option<(usize, Id)>,
    /// None until they are read; of another width while those of a new one are.
    pub channels: Option<&'a FigureChannels>,
    /// None of a note, and until it is decoded; else why it isn't.
    pub row: Option<Result<&'a Row, &'a str>>,
    /// Another number for each time that more was read of it.
    pub stamp: u64,
}

impl Reads {
    /// What `citation` names, by now: read further by each pass that asks for it. A figure draws its
    /// channels in so many `columns`; a link needs its words alone.
    pub fn cite(
        &mut self,
        ctx: &Context,
        (viewer, decode): (&Viewer, Option<&Decode>),
        citation: &str,
        columns: Option<u32>,
    ) -> Says<'_> {
        self.begin(ctx.cumulative_pass_nr(), viewer, decode);
        if !self.cited.contains_key(citation) {
            self.cited.insert(citation.to_owned(), Cited::default());
        }
        let cited = self.cited.get_mut(citation).expect("put in above");
        cited.pass = self.pass;
        if let Some(columns) = columns {
            match cited.drawn.iter_mut().find(|d| d.columns == columns) {
                Some(drawn) => drawn.pass = self.pass,
                None => cited.drawn.push(Drawn {
                    columns,
                    read: None,
                    pass: self.pass,
                }),
            }
        }
        // What is asked of the decode has its worker ask for the frame that takes it in.
        if self.pending.is_none() && cited.lacks(self.pass).next().is_some() {
            ctx.request_repaint();
        }
        cited.says(columns)
    }

    /// Nothing asked for is still to be read, or decoded.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        // One whose decoder was refused waits for nothing.
        let decodes = |c: &Cited| match &c.stands {
            Stands::Decodes(known, why) => known.is_some() || why.is_empty(),
            _ => false,
        };
        let mut drawn = self.cited.values().filter(|c| c.pass == self.pass);
        self.pending.is_none() && !self.aside && !drawn.any(decodes)
    }

    /// The first of a pass takes in what was read, and asks for what the pass before lacked.
    fn begin(&mut self, pass: u64, viewer: &Viewer, decode: Option<&Decode>) {
        if self.pass == pass {
            return;
        }
        let last = std::mem::replace(&mut self.pass, pass);
        let of = viewer.read_as();
        if self.of.as_ref() != Some(&of) {
            (self.of, self.pending) = (Some(of), None);
            self.cited.values_mut().for_each(Cited::forget);
        }
        self.take(decode.is_some(), last);
        if let Some(decode) = decode {
            self.decoded(viewer.facts().length, decode, last);
        }
        if self.pending.is_none() {
            let lacks = (self.cited.iter()).filter(|(_, cited)| cited.pass == last);
            let (names, asks): (Vec<Asked>, Vec<_>) = lacks
                .flat_map(|(name, cited)| {
                    let lacks = cited.lacks(last);
                    lacks.map(move |columns| ((name.clone(), columns), (cited.ask(name), columns)))
                })
                .unzip();
            if !names.is_empty() {
                self.pending = Some((names, viewer.aside(FigureAsk(asks))));
            }
        }
    }

    /// Takes in what the viewer read, for what pass `last` drew.
    fn take(&mut self, decodes: bool, last: u64) {
        let Some(read) = self.pending.as_ref().and_then(|(_, read)| read.poll()) else {
            return;
        };
        let names = self
            .pending
            .take()
            .map_or_else(Vec::new, |(names, _)| names);
        for ((name, columns), read) in names.into_iter().zip(read.into_iter().flatten()) {
            let Some(cited) = self.cited.get_mut(&name) else {
                continue;
            };
            let read = match read {
                Ok(Some(read)) => read,
                Ok(None) if decodes => {
                    cited.stands = Stands::Decodes(None, String::new());
                    continue;
                }
                Ok(None) => {
                    cited.stands = Stands::No(None, absent(&name));
                    continue;
                }
                Err(failed) => {
                    cited.stands = match failed.unread {
                        true => Stands::Unread(failed.why),
                        false => Stands::No(None, failed.why),
                    };
                    continue;
                }
            };
            if matches!(cited.stands, Stands::Unread(_)) {
                cited.stands = Stands::Is((Box::new(read.note), None));
            }
            cited.drawn.retain(|d| d.pass >= last);
            if let Some(drawn) = (cited.drawn.iter_mut()).find(|d| Some(d.columns) == columns) {
                drawn.read = read.channels;
                cited.stamp += 1;
            }
        }
    }

    /// Takes in what `decode` has of the items that pass `last` drew, and asks it for more, of a
    /// recording of `length`.
    fn decoded(&mut self, length: i64, decode: &Decode, last: u64) {
        let mut cited: Vec<(&String, &mut Cited)> = (self.cited.iter_mut())
            .filter(|(_, c)| c.of_decode())
            .collect();
        if !self.aside && !cited.iter().any(|(_, c)| c.pass == last) {
            return;
        }
        let mut g = decode.lock();
        if self.run != g.run {
            self.run = g.run;
            for (_, cited) in &mut cited {
                cited.forget();
                cited.stands = Stands::Decodes(None, String::new());
            }
        }
        if let Phase::Refused(why) = &g.phase {
            for (_, cited) in &mut cited {
                cited.stands = Stands::Decodes(None, why.clone());
            }
        }
        let Some((r, recipe)) = g.bound() else {
            return;
        };
        cited.retain(|(_, c)| c.pass == last);
        let mut asked = false;
        for (name, cited) in &mut cited {
            if !matches!(cited.stands, Stands::Decodes(..)) {
                continue;
            }
            cited.stands = match stands(r, recipe, name, &mut asked) {
                None => Stands::No(None, absent(name)),
                Some(aside::Stands::Waits(known, why)) => Stands::Decodes(Some(known), why),
                Some(aside::Stands::Missing(known, why)) => Stands::No(known, why),
                Some(aside::Stands::Is(known)) => Stands::Is(known),
            };
        }
        for (_, cited) in &mut cited {
            if cited.row.is_none()
                && let Some((item, stretch)) = cited.wants_row(length, last)
            {
                cited.row = Row::read(r, item, &stretch).transpose();
                cited.stamp += u64::from(cited.row.is_some());
            }
        }
        // Those copied by now are let go of.
        let wants = cited.iter().filter_map(|(_, c)| c.wants_row(length, last));
        let wants: Vec<_> = wants.map(|((k, _), stretch)| (k, stretch)).collect();
        asked |= r.read_aside(&wants);
        self.aside = !wants.is_empty();
        drop(g);
        if asked {
            decode.wake();
        }
    }
}

impl Cited {
    /// Lets go of what was read of a recording, or by a decode, that another took the place of.
    fn forget(&mut self) {
        (self.stands, self.row) = (Stands::default(), None);
        self.drawn.iter_mut().for_each(|d| d.read = None);
        self.stamp += 1;
    }

    /// The decode says where it stands, not the sidecar.
    fn of_decode(&self) -> bool {
        matches!(self.stands, Stands::Decodes(..) | Stands::Is((_, Some(_))))
    }

    /// How wide what the viewer still has to read for pass `last` is, None for the note alone.
    fn lacks(&self, last: u64) -> impl Iterator<Item = Option<u32>> {
        let drawn =
            move |d: &Drawn| (d.pass == last && d.read.is_none()).then_some(Some(d.columns));
        let known = matches!(self.stands, Stands::Is(..));
        let widths = self.drawn.iter().filter_map(drawn);
        let unread = matches!(self.stands, Stands::Unread(_));
        let alone = unread && !self.drawn.iter().any(|d| d.pass == last);
        (widths.filter(move |_| known || unread)).chain(alone.then_some(None))
    }

    fn ask(&self, name: &str) -> FigureOf {
        match &self.stands {
            Stands::Is((note, _)) => FigureOf::Note(note.clone()),
            _ => FigureOf::Named(name.to_owned()),
        }
    }

    /// The item, and the stretch of its row that the decode still has to give, of a recording of
    /// `length`, where a figure drew it in pass `last`. One with too many items to keep goes on being
    /// drawn from there.
    fn wants_row(&self, length: i64, last: u64) -> Option<((usize, Id), Range<i64>)> {
        let Stands::Is((note, Some(item))) = &self.stands else {
            return None;
        };
        let lacks = match &self.row {
            None => true,
            Some(Ok(row)) => row.held.is_none(),
            Some(Err(_)) => false,
        };
        let drawn = self.drawn.iter().any(|d| d.pass == last);
        (lacks && drawn).then(|| (*item, stretch_of(note, length)))
    }

    fn says(&self, columns: Option<u32>) -> Says<'_> {
        let of = |known| self.figure(known, columns);
        match &self.stands {
            Stands::Unread(why) => Says::Waits(None, why),
            Stands::Decodes(known, why) => Says::Waits(known.as_ref().map(of), why),
            Stands::No(known, why) => Says::No(known.as_ref().map(of), why),
            Stands::Is(known) => Says::Is(of(known)),
        }
    }

    fn figure<'a>(&'a self, (note, item): &'a Known, columns: Option<u32>) -> Figure<'a> {
        let read = |d: &Drawn| Some(d.columns) == columns && d.read.is_some();
        let own = self.drawn.iter().find(|d| read(d));
        let any = || self.drawn.iter().find(|d| d.read.is_some());
        let drawn = columns.and_then(|_| own.or_else(any));
        let row = self.row.as_ref();
        Figure {
            note,
            item: *item,
            channels: drawn.and_then(|d| d.read.as_ref()),
            row: row.map(|row| row.as_ref().map_err(String::as_str)),
            stamp: self.stamp,
        }
    }
}

/// As the page says it of a citation that names nothing.
fn absent(name: &str) -> String {
    format!("no annotation {name}")
}
