//! The persistence views of a recording as the reader has them: those its file gives, those set up
//! since, the one that shows, and what of them is something to save.

use serde::{Deserialize, Serialize};

use super::{Anchor, Holds, Persistence, SpanOf, Usual};

/// A view, and how it opened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub table: Persistence,
    /// None for one that had been changed by then.
    opened: Option<Persistence>,
    /// The window it goes back to.
    home: (i64, i64),
    usual: Option<Usual>,
    /// Its window is to be cut by what is usual, which isn't known yet.
    waits: bool,
}

impl View {
    fn new(table: Persistence, waits: bool) -> Self {
        Self {
            opened: Some(table.clone()),
            home: table.around,
            usual: None,
            waits,
            table,
        }
    }

    /// Whether its window is still to come, by `Views::measured`.
    pub fn waits(&self) -> bool {
        self.waits
    }

    /// Whether `Views::measured` is to say what is usual, for its window or for how far that goes.
    pub fn unmeasured(&self) -> bool {
        self.usual.is_none()
    }

    /// The window it opened with.
    pub fn home(&self) -> (i64, i64) {
        self.home
    }

    /// How far its window may go.
    pub fn reach(&self) -> (i64, i64) {
        self.usual.map_or(self.home, |u| u.reach(self.home))
    }
}

/// Every view, in the order the reader is offered them.
#[derive(Clone, Debug, Default)]
pub struct Views {
    list: Vec<View>,
    /// By its id, as is `last`, the one that showed before.
    shown: Option<String>,
    last: Option<String>,
    /// The one taken away last, and the place it had.
    gone: Option<(usize, View)>,
    filed: Vec<Persistence>,
}

fn ticks((start, end): (i64, i64)) -> SpanOf {
    SpanOf::Ticks { start, end }
}

fn of<'a>(tables: &'a [Persistence], id: &str) -> Option<&'a Persistence> {
    tables.iter().find(|t| t.id == id)
}

impl Views {
    /// Takes in the views that the recording's file has now. One the reader changed or took away
    /// stays so, unless the file changed it since.
    pub fn read(&mut self, filed: Vec<Persistence>) {
        let was = std::mem::replace(&mut self.filed, filed);
        let mut had = std::mem::take(&mut self.list);
        for now in &self.filed {
            let before = of(&was, &now.id);
            let place = had.iter().position(|v| v.table.id == now.id);
            match place.map(|k| had.remove(k)) {
                Some(mine) if mine.table == *now => self.list.push(mine),
                Some(mine) if before == Some(now) || before.is_none() => self.list.push(mine),
                None if before == Some(now) => {}
                _ => self.list.push(View::new(now.clone(), false)),
            }
        }
        // Those set up here, and those the file no longer has that the reader had changed.
        had.retain(|v| of(&was, &v.table.id) != Some(&v.table));
        self.list.append(&mut had);
        let shown = self.shown.take();
        self.show(shown.as_deref());
    }

    /// The file has been written, with `filed`. What the reader has changed since stays so.
    pub fn saved(&mut self, filed: Vec<Persistence>) {
        self.filed = filed;
    }

    /// Goes on from `mine`, the views that the reader had where the file had `then`, over those it
    /// has now. Those only opened since stay.
    pub fn resume(&mut self, then: Vec<Persistence>, mine: Vec<Persistence>) {
        let now = std::mem::replace(&mut self.filed, then);
        let opened = self.opened();
        self.list = (mine.into_iter())
            .map(|table| View {
                opened: None,
                ..View::new(table, false)
            })
            .collect();
        self.read(now);
        self.open(opened);
    }

    /// The views only opened, which are nothing to save.
    pub fn opened(&self) -> Vec<Persistence> {
        let new = |v: &&View| of(&self.filed, &v.table.id).is_none() && !self.changed(v);
        let known = self.list.iter().filter(|v| !v.waits).filter(new);
        known.map(|v| v.table.clone()).collect()
    }

    /// Takes in `tables` as views only opened, after the others.
    pub fn open(&mut self, tables: Vec<Persistence>) {
        for table in tables {
            if self.place(&table.id).is_none() {
                self.list.push(View::new(table, false));
            }
        }
    }

    /// Those of the file.
    pub fn filed(&self) -> &[Persistence] {
        &self.filed
    }

    pub fn list(&self) -> &[View] {
        &self.list
    }

    fn place(&self, id: &str) -> Option<usize> {
        self.list.iter().position(|v| v.table.id == id)
    }

    pub fn shown(&self) -> Option<&View> {
        self.list.get(self.place(self.shown.as_deref()?)?)
    }

    fn shown_mut(&mut self) -> Option<&mut View> {
        let place = self.place(self.shown.as_deref()?)?;
        self.list.get_mut(place)
    }

    /// The view that shows, or that showed last, else the first: what the reader goes back to.
    pub fn latest(&self) -> Option<&View> {
        let last = self.shown.as_deref().or(self.last.as_deref());
        let last = last.and_then(|id| self.place(id));
        self.list.get(last.unwrap_or(0))
    }

    /// Shows the view `id`, or the timeline with None. Whether there is one of that id.
    pub fn show(&mut self, id: Option<&str>) -> bool {
        let place = id.map(|id| self.place(id));
        if let Some(shown) = self.shown.take() {
            self.last = Some(shown);
        }
        self.shown = place.flatten().map(|k| self.list[k].table.id.clone());
        place != Some(None)
    }

    /// Shows the view taken at `at`: the one there is, else a new one, whose window is to come.
    /// With `within`, one of that part of the recording. False where a file holds no more.
    pub fn lay(&mut self, holds: &Holds, at: &Anchor, within: Option<(i64, i64)>) -> bool {
        let span = within.map(ticks);
        let there = (self.list.iter())
            .find(|v| v.table.anchor == *at && (span.is_none() || v.table.span == span));
        let id = match there {
            Some(view) => view.table.id.clone(),
            None => {
                let gone = self.gone.iter().map(|(_, v)| &v.table);
                let all = self.list.iter().map(|v| &v.table).chain(gone);
                let taken: Vec<&str> = all.chain(&self.filed).map(|t| t.id.as_str()).collect();
                let room = self.list.len() < super::PERSISTENCES_AT_MOST;
                let Some(mut table) = holds.made(at, Usual::Between(1), &taken).filter(|_| room)
                else {
                    return false;
                };
                table.span = span;
                let id = table.id.clone();
                self.list.push(View::new(table, true));
                id
            }
        };
        self.show(Some(&id))
    }

    /// Takes the view that shows away, for the timeline. It, until `undo` or the next one goes.
    pub fn take_away(&mut self) -> Option<&View> {
        let place = self.place(self.shown.as_deref()?)?;
        let view = self.list.remove(place);
        (self.shown, self.last) = (None, None);
        Some(&self.gone.insert((place, view)).1)
    }

    /// Puts the view taken away last back in its place, and shows it.
    pub fn undo(&mut self) {
        let Some((place, view)) = self.gone.take() else {
            return;
        };
        let id = view.table.id.clone();
        if self.place(&id).is_none() {
            self.list.insert(place.min(self.list.len()), view);
        }
        self.show(Some(&id));
    }

    /// Has the views that a change left be as they were before it, `then`: `left` are the ids of those it
    /// left, and any opened since stay. One that comes back, or is as it was again, is shown.
    pub fn put_back(&mut self, then: Vec<View>, left: &[String]) {
        let had = std::mem::replace(&mut self.list, then);
        let back = (self.list.iter()).find(|v| !had.iter().any(|h| h.table == v.table));
        let shown = back.map(|v| v.table.id.clone()).or(self.shown.clone());
        for view in had {
            if self.place(&view.table.id).is_none() && !left.contains(&view.table.id) {
                self.list.push(view);
            }
        }
        self.show(shown.as_deref());
    }

    /// Takes the view that shows at `at` instead: its window is to come, unless it's another edge
    /// of the same wire.
    pub fn take_at(&mut self, holds: &Holds, at: &Anchor) {
        let Some(view) = self.shown_mut().filter(|v| v.table.anchor != *at) else {
            return;
        };
        let wire = |a: &Anchor| match a {
            Anchor::Edge { channel, .. } => Some(channel.clone()),
            _ => None,
        };
        let same = wire(&view.table.anchor).is_some_and(|w| wire(at) == Some(w));
        view.table = holds.taken_at(&view.table, at, Usual::Between(1));
        if !same {
            (view.waits, view.usual) = (true, None);
        }
    }

    /// Changes the table of the view that shows, where `change` gives another.
    pub fn change(&mut self, change: impl FnOnce(&Persistence) -> Option<Persistence>) {
        if let Some(view) = self.shown_mut()
            && let Some(table) = change(&view.table)
        {
            view.table = table;
        }
    }

    /// What is usual of what the view that shows is taken at, which cuts a window still to come.
    pub fn measured(&mut self, usual: Usual) {
        let Some(view) = self.shown_mut() else {
            return;
        };
        view.usual = Some(usual);
        if !std::mem::take(&mut view.waits) {
            return;
        }
        let new = view.opened.as_ref() == Some(&view.table);
        view.table.around = usual.around();
        view.home = view.table.around;
        if new {
            view.opened = Some(view.table.clone());
        }
    }

    /// Moves the window of the view that shows, no further than it may go.
    pub fn look(&mut self, around: (i64, i64)) {
        if let Some(view) = self.shown_mut().filter(|v| !v.waits) {
            let (from, to) = view.reach();
            let around = (around.0.clamp(from, 0), around.1.clamp(1, to));
            view.table.around = around;
        }
    }

    /// Has the view that shows look at the ticks `within` alone, or at the whole recording. A span
    /// the file gives by an annotation's id goes.
    pub fn look_at(&mut self, within: Option<(i64, i64)>) {
        self.change(|table| {
            let mut table = table.clone();
            table.span = within.map(ticks);
            Some(table)
        });
    }

    /// Whether `view` isn't as the file has it, or as it opened where the file has none.
    pub fn changed(&self, view: &View) -> bool {
        let was = of(&self.filed, &view.table.id).or(view.opened.as_ref());
        was != Some(&view.table)
    }

    /// Whether a file saved now would have other views than it has.
    pub fn unsaved(&self) -> bool {
        self.written() != self.filed
    }

    /// The views that Save writes: the file's in its order, then others that the reader changed. One
    /// whose window is to come is as the file has it.
    pub fn written(&self) -> Vec<Persistence> {
        let filed = self.filed.iter().filter_map(|t| self.place(&t.id));
        let filed = filed.map(|k| &self.list[k]);
        let new = (self.list.iter())
            .filter(|v| of(&self.filed, &v.table.id).is_none() && self.changed(v));
        let kept = filed.chain(new);
        kept.filter_map(|v| match v.waits {
            true => of(&self.filed, &v.table.id).cloned(),
            false => Some(v.table.clone()),
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Channel, Edge};
    use super::*;

    fn at(channel: &str, edge: Edge) -> Anchor {
        let channel = channel.into();
        Anchor::Edge { channel, edge }
    }

    fn holds() -> Holds {
        let wire = |name: &str| Channel {
            name: name.into(),
            shown: name.into(),
            digital: true,
            ..Channel::default()
        };
        Holds {
            channels: ["C", "D", "E"].map(wire).into(),
            ..Holds::default()
        }
    }

    fn table(channel: &str) -> Persistence {
        let holds = holds();
        let at = at(channel, Edge::Rise);
        holds.made(&at, Usual::Between(100), &[]).unwrap()
    }

    fn ids(views: &Views) -> Vec<&str> {
        views.list().iter().map(|v| v.table.id.as_str()).collect()
    }

    /// Opening a view, and leaving it, is nothing to save; it is still there. Its window is one that
    /// what is usual says, and nothing is written of it before that is known.
    #[test]
    fn a_view_only_opened_is_nothing_to_save() {
        let mut views = Views::default();
        assert!(views.lay(&holds(), &at("C", Edge::Rise), None));
        assert!(views.shown().unwrap().waits());
        views.measured(Usual::Between(1000));
        let view = views.shown().unwrap();
        assert_eq!(
            (view.table.around, view.home()),
            ((-400, 1600), (-400, 1600))
        );
        views.show(None);
        assert!(!views.unsaved() && views.shown().is_none());
        assert_eq!(views.latest().unwrap().table.id, "C-rises");

        views.lay(&holds(), &at("C", Edge::Rise), None);
        assert_eq!(ids(&views), ["C-rises"], "one that is there is gone to");
        views.look((-500, 1600));
        assert!(views.unsaved());
        assert_eq!(views.written()[0].around, (-500, 1600));
        views.look(views.shown().unwrap().home());
        assert!(!views.unsaved(), "as it opened again");

        views.take_at(&holds(), &at("D", Edge::Rise));
        assert!(!views.unsaved(), "its window is to come");
        views.measured(Usual::Between(10));
        assert_eq!(views.written()[0].around, (-4, 16));
        views.take_at(&holds(), &at("D", Edge::Fall));
        assert_eq!(views.written()[0].around, (-4, 16), "another edge of it");
    }

    /// A window goes no further than 12 usual times before and 24 after, and holds what the view is
    /// taken at.
    #[test]
    fn a_window_goes_as_far_as_it_may() {
        let mut views = Views::default();
        views.lay(&holds(), &at("C", Edge::Rise), None);
        views.look((-7, 7));
        assert!(views.shown().unwrap().waits(), "nothing to move yet");
        views.measured(Usual::Between(100));
        for (to, expect) in [
            ((-5000, 5000), (-1200, 2400)),
            ((10, 50), (0, 50)),
            ((-50, -10), (-50, 1)),
        ] {
            views.look(to);
            assert_eq!(views.shown().unwrap().table.around, expect, "{to:?}");
        }
    }

    /// One taken away comes back whole, where it was; and is something to save where the file has it.
    #[test]
    fn undo_puts_a_view_back() {
        let mut views = Views::default();
        views.read(vec![table("C"), table("D"), table("E")]);
        views.show(Some("D-rises"));
        views.look((-3, 9));
        let was = views.shown().unwrap().clone();
        assert_eq!(views.take_away(), Some(&was));
        assert!(views.shown().is_none() && views.unsaved());
        assert_eq!(views.written(), [table("C"), table("E")]);
        views.undo();
        assert_eq!(views.shown(), Some(&was));
        assert_eq!(ids(&views), ["C-rises", "D-rises", "E-rises"]);
    }

    /// A change taken back, and made again: the view it was of is as it was, with the home it had, in its
    /// place, and shows; one opened since stays; the timeline shows where the one that showed goes.
    #[test]
    fn a_change_taken_back_leaves_what_was_opened_since() {
        let mut views = Views::default();
        views.read(vec![table("C"), table("D")]);
        views.show(Some("C-rises"));
        let before = views.list().to_vec();
        views.look((-3, 9));
        let looked = views.list().to_vec();
        views.take_away();
        let after = views.list().to_vec();
        let left = |of: &[View]| of.iter().map(|v| v.table.id.clone()).collect::<Vec<_>>();
        views.lay(&holds(), &at("E", Edge::Rise), None);
        views.measured(Usual::Between(10));

        views.put_back(looked.clone(), &left(&after));
        assert_eq!(ids(&views), ["C-rises", "D-rises", "E-rises"]);
        assert_eq!(views.shown(), Some(&looked[0]));
        views.put_back(before.clone(), &left(&looked));
        assert_eq!(views.shown(), Some(&before[0]));
        assert!(!views.unsaved());

        views.put_back(after, &left(&looked));
        assert_eq!(ids(&views), ["D-rises", "E-rises"]);
        assert!(views.shown().is_none() && views.unsaved());
    }

    /// A file has a view set up later after those it had, whatever the order they were set up in.
    #[test]
    fn views_saved_in_another_order_are_saved() {
        let mut views = Views::default();
        views.lay(&holds(), &at("C", Edge::Rise), None);
        views.measured(Usual::Between(100));
        views.lay(&holds(), &at("D", Edge::Rise), None);
        views.measured(Usual::Between(100));
        views.look((-3, 9));
        let first = views.written();
        views.saved(first.clone());
        views.show(Some("C-rises"));
        views.look((-5, 9));
        let mut c = table("C");
        c.around = (-5, 9);
        assert_eq!(views.written(), [first[0].clone(), c]);
        views.saved(views.written());
        assert!(!views.unsaved());
        assert_eq!(ids(&views), ["C-rises", "D-rises"], "offered as before");
    }

    /// What the reader left goes on over the file as it is now, one they set up as something to save
    /// still; what the file changed since is as it has it. As the file has them, all that stays is
    /// what was only opened.
    #[test]
    fn what_was_left_goes_on() {
        let mut views = Views::default();
        views.read(vec![table("C"), table("D")]);
        views.lay(&holds(), &at("E", Edge::Fall), None);
        views.measured(Usual::Between(10));
        let (mut mine, mut other) = (table("C"), table("D"));
        (mine.around, other.label) = ((-1, 9), Some("eye".into()));
        let set_up = table("E");
        views.read(vec![table("C"), other.clone()]);
        let then = vec![table("C"), table("D")];
        views.resume(then, vec![mine.clone(), table("D"), set_up.clone()]);
        assert_eq!(views.written(), [mine, other.clone(), set_up]);
        assert_eq!(ids(&views).last(), Some(&"E-falls"));
        let filed = views.filed().to_vec();
        views.resume(filed.clone(), filed);
        assert_eq!(views.written(), [table("C"), other]);
        assert_eq!(ids(&views), ["C-rises", "D-rises", "E-falls"]);
        assert!(!views.unsaved());
    }

    /// What changes while Save writes is something to save after it.
    #[test]
    fn a_change_since_the_save_began_stays() {
        let mut views = Views::default();
        views.read(vec![table("C")]);
        views.show(Some("C-rises"));
        views.look((-1, 9));
        let written = views.written();
        views.look((-2, 9));
        views.saved(written.clone());
        assert!(views.unsaved());
        views.look((-1, 9));
        assert!(!views.unsaved());
        assert_eq!(views.filed(), written);
    }

    /// With a stretch it is one of that alone, beside the one of all.
    #[test]
    fn a_stretch_has_a_view_of_its_own() {
        let mut views = Views::default();
        let c = at("C", Edge::Rise);
        for within in [None, Some((5, 9)), Some((5, 9)), None] {
            assert!(views.lay(&holds(), &c, within));
        }
        assert_eq!(ids(&views), ["C-rises", "C-rises-2"]);
        assert_eq!(views.list()[1].table.span, Some(ticks((5, 9))));
    }

    /// Over a file that changed: the reader's changes stay, but for what the file changed as well.
    #[test]
    fn a_file_that_changed_since_has_its_say() {
        let mut views = Views::default();
        views.read(vec![table("C"), table("D")]);
        views.show(Some("C-rises"));
        views.look((-1, 9));
        views.lay(&holds(), &at("E", Edge::Rise), None);
        views.measured(Usual::Between(10));
        views.show(Some("D-rises"));
        views.take_away();
        let mut other = table("D");
        views.read(vec![table("C"), other.clone()]);
        assert_eq!(ids(&views), ["C-rises", "E-rises"]);
        other.label = Some("eye".into());
        views.read(vec![other.clone()]);
        assert_eq!(ids(&views), ["D-rises", "C-rises", "E-rises"]);
        assert_eq!(views.list()[0].table, other);
        assert_eq!(views.list()[1].table.around, (-1, 9));
        views.show(Some("D-rises"));
        views.look((-2, 9));
        other.label = Some("ear".into());
        views.read(vec![other.clone()]);
        assert_eq!(views.list()[0].table, other, "both changed it");
        views.read(views.written());
        assert!(!views.unsaved(), "saved");
        views.read(vec![]);
        assert_eq!(
            ids(&views),
            ["E-rises"],
            "what nobody changed goes with the file's"
        );
    }
}
