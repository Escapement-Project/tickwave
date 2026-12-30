//! What the window does with its tabs: which one opens what, and what it asks before one goes or
//! all of them do.

use std::path::PathBuf;

use eframe::egui::{Context, ViewportCommand};

use crate::files::{Taken, only_sidecars};
use crate::handed::Given;
use crate::leaving::Leave;
use crate::navigation::OpenAt;
use crate::question;
use crate::reopened::{Kept, Row};
use crate::shared::{Asked, What};
use crate::source::{At, Files, Item};
use crate::tab::Tab;
use crate::tabs::{Do, TabId};
use crate::{App, TITLE};

/// The bytes of decoded data that the recording in front keeps, and that all those behind do.
const ROOM: usize = 256 << 20;

impl App {
    pub(crate) fn tabs_do(&mut self, ctx: &Context, what: Do) {
        // A dialog is about the tab in front.
        if self.tab.asked(&self.shared).is_some() {
            return;
        }
        // For the window to go by another name.
        ctx.request_repaint();
        let (front, count) = (self.behind.place(), self.behind.count());
        match what {
            Do::New => self.behind.add(&mut self.tab, Box::default()),
            Do::Show(place) if place != front && place < count => {
                self.behind.show(&mut self.tab, place);
            }
            Do::Move(from, to) => self.behind.move_to(&mut self.tab, from, to),
            Do::Shut(place) => self.shut(ctx, place),
            Do::Show(_) => {}
        }
    }

    /// Shuts the tab at `place`, which comes to the front to ask first where it would lose
    /// something. An empty one that is all there is takes the window with it.
    fn shut(&mut self, ctx: &Context, place: usize) {
        if self.behind.count() == 1 && self.tab.empty() {
            return ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let Some(tab) = self.behind.row_mut(&mut self.tab).nth(place) else {
            return;
        };
        match tab.may_go(&mut self.shared) {
            true => self.take_away(place),
            false => self.behind.show(&mut self.tab, place),
        }
    }

    fn take_away(&mut self, place: usize) {
        if let Some(mut tab) = self.behind.take(&mut self.tab, place) {
            tab.stop(&mut self.shared);
        }
    }

    /// Takes the tab in front away once the reader has let what it asked about go.
    pub(crate) fn let_go(&mut self) {
        if self.tab.gone {
            self.take_away(self.behind.place());
        }
    }

    /// Takes the tab in front away where it was made for what has just been stopped from opening, or
    /// didn't open, and goes back to the one that asked for it.
    pub(crate) fn stopped(&mut self) {
        let Some(by) = self.tab.by.filter(|_| self.tab.empty()) else {
            return;
        };
        self.take_away(self.behind.place());
        let place = self.place_of(by);
        self.behind.show(&mut self.tab, place);
    }

    /// Whether the window's close waits on what the reader says of what it would lose: one tab asks
    /// about itself, in front, and several are asked about at once.
    pub(crate) fn asks_to_close(&mut self) -> bool {
        let mut losing = Vec::new();
        for (place, tab) in self.behind.row_mut(&mut self.tab).enumerate() {
            if tab.asks_to_close(&mut self.shared) {
                losing.push((place, tab.name()));
            }
        }
        match &losing[..] {
            [] => return false,
            [(place, _)] => {
                self.behind.show(&mut self.tab, *place);
                self.tab.leaving = Some(Leave::Close);
            }
            _ => {
                let names: Vec<&str> = losing.iter().map(|(_, name)| name.as_str()).collect();
                self.shared.over_all = Some(over_all(&names));
            }
        }
        true
    }

    /// Asks about all that the window's close would lose, where several tabs have something.
    pub(crate) fn ask_over_all(&mut self, ctx: &Context, theme: usize) {
        let Some(words) = &self.shared.over_all else {
            return;
        };
        let answers = ["Close without saving", "Keep editing"];
        let palette = &self.shared.palettes[theme];
        let Some(answer) = question::ask(ctx, palette, words, &answers, 1) else {
            return;
        };
        self.shared.over_all = None;
        if answer == 0 {
            self.shared.closing = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// Gives what tabs were asked to open a tab: the one that has it open already, the one it was
    /// asked in where that is empty, else one of its own, as what can't be opened has. What goes with
    /// the recording shown stays with the tab it was asked in.
    pub(crate) fn open_asked(&mut self, ctx: &Context) {
        for Asked { by, what } in std::mem::take(&mut self.shared.asked) {
            let by = self.place_of(by);
            let place = match self.whose(by, &what) {
                Whose::Its => by,
                Whose::Open(place) => {
                    self.behind.show(&mut self.tab, place);
                    if let What::Given(given) = what {
                        self.tab.go_to(*given);
                    }
                    continue;
                }
                Whose::Nobodys => self.room(by),
            };
            let Some(tab) = self.behind.row_mut(&mut self.tab).nth(place) else {
                continue;
            };
            let shared = &mut self.shared;
            match what {
                What::Given(given) => {
                    let Given {
                        recording,
                        sidecar,
                        target,
                        ..
                    } = *given;
                    tab.open_given(shared, ctx, recording, sidecar, target);
                }
                What::Files(files) => tab.take(shared, ctx, files),
                What::Unopened(name, why) => tab.unopen(name, why),
            }
        }
    }

    fn whose(&self, by: usize, what: &What) -> Whose {
        let open = |given: &Given| self.having(given).map_or(Whose::Nobodys, Whose::Open);
        match what {
            What::Given(given) => open(given),
            What::Unopened(..) => Whose::Nobodys,
            What::Files(Files { items, .. }) => {
                let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
                let tab = self.behind.row(&self.tab).nth(by);
                match tab.map(|tab| tab.taken(&names)) {
                    Some(Taken::Open { recording, sidecar }) => {
                        (on_disk(items, recording, &sidecar).as_ref()).map_or(Whose::Nobodys, open)
                    }
                    Some(Taken::Pick { .. } | Taken::Convert) => Whose::Nobodys,
                    Some(Taken::Refuse(_)) if !only_sidecars(&names) => Whose::Nobodys,
                    _ => Whose::Its,
                }
            }
        }
    }

    /// The place of the first tab that has what `given` names open, or is opening it.
    pub(crate) fn having(&self, given: &Given) -> Option<usize> {
        self.behind.row(&self.tab).position(|tab| tab.has(given))
    }

    /// The name of the tab that the one in front was made from, where that is there and nothing but
    /// what is opening keeps this one.
    pub(crate) fn asker(&self) -> Option<String> {
        let by = self.tab.by.filter(|_| self.tab.set.is_none())?;
        let tab = self.behind.row(&self.tab).find(|tab| tab.id == by)?;
        Some(tab.name())
    }

    fn place_of(&self, tab: TabId) -> usize {
        let place = self.behind.row(&self.tab).position(|t| t.id == tab);
        place.unwrap_or(self.behind.place())
    }

    /// The place of a tab to open something in that was asked for in the one at `by`: that one where
    /// it's empty, else a new one, in front where that one is.
    pub(crate) fn room(&mut self, by: usize) -> usize {
        let front = self.behind.place();
        let asks = match self.behind.row(&self.tab).nth(by) {
            Some(tab) if tab.empty() => return by,
            tab => tab.map(|tab| tab.id),
        };
        let mut tab = Box::<Tab>::default();
        tab.by = asks;
        match by == front {
            true => self.behind.add(&mut self.tab, tab),
            false => self.behind.add_behind(tab),
        }
        self.behind.count() - 1
    }

    /// Has where the reader left off kept, for each recording open, and tells the tab that wrote it what
    /// the file has.
    pub(crate) fn keep_up(&mut self, ctx: &Context) {
        let mut written = std::mem::take(&mut self.shared.written);
        written.extend(self.shared.left.written());
        for wrote in written {
            let tab = (self.behind.row_mut(&mut self.tab)).find(|tab| tab.id == wrote.by);
            if let Some(capture) = tab.and_then(|tab| tab.capture.as_mut()) {
                capture.kept_as(&wrote.id, wrote.left);
            }
        }
        let (behind, front) = (&self.behind, &self.tab);
        self.shared.left.keep_up(ctx, |last| {
            let row: Vec<_> = behind.row(front).collect();
            // One whose write is refused each time leaves the others their turn.
            let last = row.iter().position(|tab| Some(tab.id) == last);
            let (before, after) = row.split_at(last.map_or(0, |k| k + 1));
            after.iter().chain(before).find_map(|tab| {
                let leaving = tab.capture.as_ref()?.leaving()?;
                (leaving.now != leaving.had).then_some((tab.id, leaving))
            })
        });
    }

    /// Opens the tabs that the last window had, the one that was in front first and each other as it
    /// comes there.
    pub(crate) fn reopen(&mut self) {
        let Row { tabs, front } = self.reopened.row();
        for Kept { at, sidecar } in tabs {
            let sidecar = sidecar.map(PathBuf::from);
            let mut tab = Box::<Tab>::default();
            tab.waits = Some(Given::new(at.into(), sidecar, OpenAt::default()));
            match self.tab.empty() {
                true => self.tab = tab,
                false => self.behind.add(&mut self.tab, tab),
            }
        }
        let front = front.min(self.behind.count() - 1);
        self.behind.show(&mut self.tab, front);
    }

    /// The tabs as the next start opens them.
    pub(crate) fn as_kept(&self) -> Row {
        let mut row = Row::default();
        for (k, tab) in self.behind.row(&self.tab).enumerate() {
            if k == self.behind.place() {
                row.front = row.tabs.len();
            }
            row.tabs.extend(tab.as_kept());
        }
        row
    }

    /// Shares out the memory for decoded data: the tab in front has as much as all those behind.
    pub(crate) fn give_room(&mut self) {
        let behind = self.behind.count() - 1;
        let front = self.tab.id;
        for tab in self.behind.row_mut(&mut self.tab) {
            if let Some(capture) = &mut tab.capture {
                capture.give_room(match tab.id == front {
                    true => ROOM,
                    false => ROOM / behind,
                });
            }
        }
    }

    /// Has the window go by the name of the recording in front.
    pub(crate) fn name_window(&mut self, ctx: &Context) {
        let title = match &self.tab.capture {
            Some(capture) => format!("{} · {TITLE}", capture.title()),
            None => TITLE.into(),
        };
        if self.title != title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

/// Whose something to open is.
enum Whose {
    /// The tab's it was asked in.
    Its,
    /// The tab's at this place, which has it open.
    Open(usize),
    Nobodys,
}

/// The recording at `recording` among `items`, with the first of its `sidecar`'s files, where they
/// are files on disk.
fn on_disk(items: &[Item], recording: usize, sidecar: &[usize]) -> Option<Given> {
    let path = |k: usize| match &items.get(k)?.at {
        At::Path(path) => Some(path.clone()),
        At::Zipped(_) | At::Text(_) => None,
    };
    let sidecar = match sidecar.first() {
        Some(&hand) => Some(path(hand)?),
        None => None,
    };
    Some(Given::new(path(recording)?, sidecar, OpenAt::default()))
}

fn over_all(names: &[&str]) -> String {
    let names = match names {
        [] => String::new(),
        [one] => (*one).into(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    };
    format!("{names} have changes that aren't saved. Close the window and lose them?")
}
