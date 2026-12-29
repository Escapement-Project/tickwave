//! The window's tabs, but for the one in front, which `App` holds.

use crate::tab::Tab;
use crate::tabs::Shown;

/// The tabs behind the one in front: those before it in the row, and those after. Boxed, as each is
/// tens of kB, which would go over the stack with every step along the row.
#[derive(Default)]
pub struct Behind {
    before: Vec<Box<Tab>>,
    after: Vec<Box<Tab>>,
}

impl Behind {
    /// Where the tab in front stands in the row.
    pub fn place(&self) -> usize {
        self.before.len()
    }

    /// How many tabs there are, the one in front included.
    pub fn count(&self) -> usize {
        self.before.len() + 1 + self.after.len()
    }

    /// Every tab in the row's order, `front` in its place.
    pub fn row<'a>(&'a self, front: &'a Tab) -> impl Iterator<Item = &'a Tab> {
        let boxed = |tabs: &'a [Box<Tab>]| tabs.iter().map(|tab| &**tab);
        boxed(&self.before)
            .chain(std::iter::once(front))
            .chain(boxed(&self.after))
    }

    pub fn row_mut<'a>(&'a mut self, front: &'a mut Tab) -> impl Iterator<Item = &'a mut Tab> {
        (self.before.iter_mut().map(|tab| &mut **tab))
            .chain(std::iter::once(front))
            .chain(self.after.iter_mut().map(|tab| &mut **tab))
    }

    /// Has the tab at `place` in front.
    pub fn show(&mut self, front: &mut Box<Tab>, place: usize) {
        self.arrange(front, |_, _| place);
    }

    /// Puts `tab` at the row's end, in front.
    pub fn add(&mut self, front: &mut Box<Tab>, tab: Box<Tab>) {
        self.arrange(front, |row, _| {
            row.push(tab);
            row.len() - 1
        });
    }

    /// Puts `tab` at the row's end, behind.
    pub fn add_behind(&mut self, tab: Box<Tab>) {
        self.after.push(tab);
    }

    /// Takes the tab at `place` out of the row. Of the one in front, the one after it then is, else
    /// the one before it, else an empty one.
    pub fn take(&mut self, front: &mut Box<Tab>, place: usize) -> Option<Box<Tab>> {
        let mut taken = None;
        self.arrange(front, |row, at| {
            if place < row.len() {
                taken = Some(row.remove(place));
            }
            at - usize::from(place < at)
        });
        taken
    }

    /// Moves the tab at `from` to the place `to`.
    pub fn move_to(&mut self, front: &mut Box<Tab>, from: usize, to: usize) {
        self.arrange(front, |row, at| {
            if from >= row.len() {
                return at;
            }
            let tab = row.remove(from);
            row.insert(to.min(row.len()), tab);
            match at {
                at if at == from => to,
                at if from < at && at <= to => at - 1,
                at if to <= at && at < from => at + 1,
                at => at,
            }
        });
    }

    /// Lays all tabs out as one row for `by`, which is given it with the place of the one in front,
    /// and gives the place of the one to be in front.
    fn arrange(
        &mut self,
        front: &mut Box<Tab>,
        by: impl FnOnce(&mut Vec<Box<Tab>>, usize) -> usize,
    ) {
        let at = self.before.len();
        let mut row = std::mem::take(&mut self.before);
        row.push(std::mem::take(front));
        row.append(&mut self.after);
        let to = by(&mut row, at);
        self.after = row.split_off(row.len().min(to + 1));
        *front = row.pop().unwrap_or_default();
        self.before = row;
    }
    /// What the row shows of each.
    pub fn shown(&self, front: &Tab) -> Vec<Shown> {
        (self.row(front))
            .map(|tab| Shown {
                id: tab.id,
                name: tab.name(),
                place: tab.at(),
                unsaved: tab.unsaved(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever is done with the tabs, in any row of up to five, leaves each of the others in its
    /// order and one in front: the one shown, or beside the one that went.
    #[test]
    fn the_row_keeps_its_order() {
        for count in 1..=5 {
            for at in 0..count {
                let made = || {
                    let (mut front, mut behind) = (Box::<Tab>::default(), Behind::default());
                    let mut ids = vec![front.id];
                    for _ in 1..count {
                        behind.add(&mut front, Box::default());
                        ids.push(front.id);
                    }
                    behind.show(&mut front, at);
                    (front, behind, ids)
                };
                let row = |behind: &Behind, front: &Tab| {
                    behind.row(front).map(|tab| tab.id).collect::<Vec<_>>()
                };
                let (front, behind, ids) = made();
                assert_eq!((row(&behind, &front), front.id), (ids.clone(), ids[at]));
                assert_eq!((behind.place(), behind.count()), (at, count));

                for k in 0..count {
                    let (mut front, mut behind, mut ids) = made();
                    let was = front.id;
                    let gone = behind.take(&mut front, k).unwrap();
                    assert_eq!(gone.id, ids.remove(k));
                    match (&ids[..], k == at) {
                        ([], _) => assert!(front.id != gone.id && behind.count() == 1),
                        (ids, true) => {
                            assert_eq!(row(&behind, &front), ids);
                            assert_eq!(front.id, ids[at.min(ids.len() - 1)]);
                        }
                        (ids, false) => {
                            assert_eq!((&row(&behind, &front)[..], front.id), (ids, was));
                        }
                    }
                    for to in 0..count {
                        let (mut front, mut behind, mut ids) = made();
                        let was = front.id;
                        behind.move_to(&mut front, k, to);
                        let moved = ids.remove(k);
                        ids.insert(to, moved);
                        assert_eq!((row(&behind, &front), front.id), (ids, was));
                    }
                }
            }
        }
    }
}
