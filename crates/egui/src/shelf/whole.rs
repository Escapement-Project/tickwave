//! All the rows of a list that has only some of them (`long`) as text, to copy or to save: read
//! through a piece at a time on the decode's worker, and written here as they come.

use escapement_tickwave_decode::{KindId, Store};
use escapement_tickwave_present::decoding::Running;
use escapement_tickwave_present::{Index, Lines};

use super::long::Long;
use super::rows::Rows;
use super::{Export, Narrow, Scene, ShelfState, list, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum To {
    Copy,
    Save,
}

pub(super) struct Whole {
    pub to: To,
    pub of: Long,
    hidden: Vec<KindId>,
    /// Whether its rows say what kind each is.
    kinds: bool,
    /// The lines under way, where it is of text.
    lines: Option<Lines<'static>>,
    written: Export,
    pub share: f32,
    came: Option<Store>,
}

impl Whole {
    /// Of the list `of`, narrowed as `narrow` says, which gives a file the name `filename`.
    pub fn new(
        to: To,
        (of, narrow, kinds): (&Long, &Narrow, bool),
        filename: String,
        scene: &Scene<'_>,
    ) -> Self {
        let schema = scene.analyses[of.rows.lane].schema;
        Self {
            to,
            of: of.clone(),
            hidden: narrow.hidden.clone(),
            kinds,
            lines: narrow.lines.and_then(|kind| Lines::held(schema, kind)),
            written: Export {
                filename,
                text: String::new(),
            },
            share: 0.0,
            came: None,
        }
    }

    /// Takes the rows that came, where they still do: false once its decode let go of them.
    pub fn takes(&mut self, r: &mut Running) -> bool {
        let Some((rows, share)) = r.take_rows() else {
            return false;
        };
        (self.came, self.share) = (Some(rows), share as f32);
        true
    }

    /// Writes what came, and gives all of it once it is written.
    pub fn writes(&mut self, scene: &Scene<'_>) -> Option<Export> {
        let store = self.came.take()?;
        let lane = self.of.rows.lane;
        let over = self.share >= 1.0;
        let out = &mut self.written.text;
        if let Some(lines) = &mut self.lines {
            let kind = lines.kind();
            let mut ended: Vec<_> = (store.items().values())
                .filter(|item| item.id.kind == kind)
                .flat_map(|item| lines.push(item))
                .collect();
            if over {
                ended.extend(lines.finish());
            }
            let rows = Rows::Lines {
                lane,
                lines: &ended,
            };
            *out += &text::written(&rows, scene, lane);
        } else {
            let mut index = Index::default();
            let an = &scene.analyses[lane];
            index.step(&store, an.schema, an.reads.is_some(), usize::MAX);
            let shown = index.shown(&self.hidden, self.of.rows.marked);
            let rows = Rows::Items {
                lane,
                shown,
                store: &store,
            };
            let first = out.is_empty();
            *out += &list::text(&rows, 0..rows.len(), scene, (self.kinds, first));
        }
        over.then(|| self.written.clone())
    }
}

impl ShelfState {
    /// Takes the rows that came of those read, on until the open list is another.
    pub(super) fn takes_whole(&mut self, r: &mut Running) -> bool {
        let Some(whole) = &mut self.whole else {
            return false;
        };
        let is = (self.long.as_ref()).is_some_and(|long| long.is_of(&whole.of));
        if !(is && whole.takes(r)) {
            r.drop_rows();
            self.whole = None;
        }
        true
    }

    /// Writes what came, and once that is all, copies it or has the host save it.
    pub(super) fn writes_whole(&mut self, ctx: &egui::Context, scene: &Scene<'_>) {
        let Some(mut whole) = self.whole.take() else {
            return;
        };
        match (whole.writes(scene), whole.to) {
            (None, _) => self.whole = Some(whole),
            (Some(all), To::Copy) => ctx.copy_text(all.text),
            (Some(all), To::Save) => self.export = Some(all),
        }
    }

    /// Reads all the rows of the open list through for `whole`, or no further.
    pub(super) fn reads_whole(&mut self, r: &mut Running, whole: Option<Whole>) {
        match &whole {
            Some(whole) => r.read_rows(&whole.of.rows, whole.of.of.clone()),
            None => r.drop_rows(),
        }
        self.whole = whole;
    }
}
