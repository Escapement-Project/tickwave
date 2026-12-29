//! The host's notes, as it gives them to a shelf: a row of each, and the card of the one chosen.

use std::ops::Range;

use egui::Id;

/// A note of the host's as a list has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Note {
    /// The same for as long as it is the same note, wherever the host's next reading has it.
    pub id: Option<Id>,
    /// What its row says.
    pub words: String,
    /// What a find looks through.
    pub searched: String,
    /// The list's rows are narrowed by it, and a card's arrows go through the notes that share it.
    pub kind: Option<String>,
    /// Where it lies on the axis: none while a decoder has yet to say.
    pub at: Option<Range<i64>>,
    /// Another of them stands for it, which a card's arrows go to in its place.
    pub named: bool,
    /// What it stands for itself, by its citation: the card of that item has it first.
    pub names: Option<String>,
}

/// The host's notes: in order of time, those that wait last.
#[derive(Clone, Copy, Debug, Default)]
pub struct Notes<'a> {
    pub rows: &'a [Note],
    /// Another number whenever `rows` differ.
    pub generation: u64,
    /// The one chosen, by its place.
    pub chosen: Option<usize>,
    /// What the card of the one chosen says: none while the host reads it.
    pub card: Option<&'a NoteCard>,
    /// What notes on an item's card measure, in words, of those that the last frame asked for
    /// (`Asks::reads`): nothing of one that measures nothing, or isn't read yet.
    pub figures: &'a [(usize, String)],
    /// A reader may write one, and why not where the host offers it but can't now.
    pub may_write: Option<Result<(), &'a str>>,
    /// The host has more to say of them, which the list's ⋯ asks for (`Asks::notes_menu`).
    pub more: Option<&'a str>,
}

/// What the card of a note says, which its host has read. When it lies and what kind it is are its
/// row's (`Note`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteCard {
    pub heading: String,
    /// When it starts, or why nobody knows yet, and how long it lasts.
    pub when: (String, Option<String>),
    /// What it measures, in words: empty while that is read.
    pub reads: Option<String>,
    pub text: Option<String>,
    /// Its id, its channels and whatever else there is to know of it, each by its name.
    pub figures: Vec<(String, String)>,
    /// The channels it is on, by their places in the recording.
    pub channels: Vec<usize>,
    pub by: By,
    /// Why the reader can't write now, as `Notes::may_write` has it.
    pub off: Option<&'static str>,
}

/// Who wrote a note, and with it what a reader can do with that one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    /// The reader, who changes it and removes it.
    #[default]
    Reader,
    /// A program, which writes it again each time it runs: a reader writes one about it.
    Program,
    /// A program that wrote it once, as an agent does: a reader writes one about it, or removes it.
    Agent,
}

/// What a reader wants to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Writes {
    New,
    /// One about the item selected.
    AboutItem,
    /// One about the note chosen.
    AboutNote,
    /// One on the pair of edges that is selected (`ShelfState::pair`).
    AboutPair,
    /// The note chosen otherwise.
    Change,
    /// The note chosen no more.
    Remove,
}

/// The notes that a card's arrows go through from the one chosen: those of its kind, or of none
/// where it has none.
#[derive(Default)]
pub(super) struct Alike {
    /// The notes it was read of, by their generation, and the one chosen.
    of: Option<(u64, usize)>,
    /// Which of them that is, from 1, and how many they are.
    pub nth: Option<(u64, u64)>,
    /// The one before it, and the next.
    pub beside: [Option<usize>; 2],
}

impl Alike {
    pub fn take(&mut self, notes: &Notes<'_>) {
        let of = notes.chosen.map(|n| (notes.generation, n));
        if self.of == of {
            return;
        }
        *self = Self {
            of,
            ..Self::default()
        };
        let Some((n, chosen)) = notes.chosen.and_then(|n| Some((n, notes.rows.get(n)?))) else {
            return;
        };
        let alike = |note: &Note| !note.named && note.kind == chosen.kind;
        let all: Vec<usize> = (0..notes.rows.len())
            .filter(|&k| alike(&notes.rows[k]))
            .collect();
        if let Ok(at) = all.binary_search(&n) {
            self.nth = Some((at as u64 + 1, all.len() as u64));
            self.beside = [at.checked_sub(1), Some(at + 1)].map(|k| all.get(k?).copied());
        }
    }
}
