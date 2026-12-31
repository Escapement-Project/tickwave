//! What a tab says of what it has open.

use eframe::egui::{Context, Id, Rect};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::tr;

use super::Tab;
use crate::capture::Capture;
use crate::command::Command;
use crate::empty::Unopened;
use crate::files::Refusal;
use crate::said::{Said, Way};
use crate::shared::Shared;
use crate::told::{self, Told};

impl Tab {
    /// All there is to say at input time `now`, what comes first of it first: a repair, an unzip and
    /// an open under way before what went wrong, and that before what the capture says.
    fn says(&self, now: f64) -> Vec<Said> {
        let repairing = self.repairing.as_ref().map(|r| r.line());
        let names = self.unzipping.as_ref().map(|u| &u.names);
        let unzipping = names.map(|names| tr!("Unzipping {name}…", name = names));
        let opening = self.opening.as_ref().map(|o| o.line(now));
        let under_way = [repairing, unzipping, opening].into_iter().flatten();
        let shown = self.capture.iter().filter(|_| !self.lists());
        (under_way.map(Said::UnderWay))
            .chain(self.error.clone().map(Said::Problem))
            .chain(shown.flat_map(|c| c.says(now)))
            .collect()
    }

    /// Says `why` what goes by `name` doesn't open.
    pub fn unopen(&mut self, name: String, why: impl Into<Refusal>) {
        let why = why.into();
        self.error = Some(why.says.to_string());
        self.unopened = Some((name, why));
    }

    /// What didn't open, while that is what is wrong.
    pub fn unopened(&self) -> Option<Unopened> {
        let (name, why) = self.unopened.as_ref()?;
        (self.error.as_deref() == Some(&why.says)).then(|| Unopened {
            name: name.clone(),
            logic2: why.logic2,
        })
    }

    /// What it says in this frame, and what the reader can do about that.
    pub fn heard(&mut self, shared: &Shared, ctx: &Context) -> Option<(Said, Option<Way>)> {
        let all = self.says(ctx.input(|i| i.time));
        let said = self.heard.first(ctx, all)?;
        let way = self.way(shared, &said);
        Some((said, way))
    }

    /// Says it, with the problems of the sidecar, beside the recording's name, which with what has
    /// dropped down from it `takes` that much. What was pressed goes in `pressed`.
    pub fn tell(
        &mut self,
        shared: &Shared,
        ctx: &Context,
        palette: &Palette,
        (takes, name): (Rect, Id),
        pressed: &mut Vec<Command>,
    ) {
        let heard = self.heard(shared, ctx);
        let capture = self.capture.as_ref();
        // A picture is of the plot, which they lie over.
        if capture.is_some_and(|c| c.picture.next()) {
            return;
        }
        let told = Told {
            said: heard.as_ref().map(|(said, _)| said),
            way: heard.as_ref().and_then(|(_, way)| *way),
            listed: capture.and_then(Capture::sidecar_problems),
        };
        let mut does = told::show(ctx, palette, takes, name, &told);
        pressed.append(&mut does.pressed);
        if does.shut_listed
            && let Some(capture) = &mut self.capture
        {
            capture.put_problems_away();
        }
        if let Some((said, _)) = heard.filter(|_| does.shut) {
            self.put_away(said);
        }
    }

    /// What the reader can do about what is `said`.
    fn way(&self, shared: &Shared, said: &Said) -> Option<Way> {
        if !matches!(said, Said::UnderWay(_)) {
            // One followed has that at its strip's end.
            let cut = self.repairable.is_some() && self.error.as_deref() == Some(said.words());
            return cut.then(|| Way::Repair(self.busy(shared)));
        }
        if self.repairing.is_some() {
            return Some(Way::StopRepair);
        }
        if self.unzipping.is_some() {
            return None;
        }
        match self.opening.as_ref().map(|o| &o.what) {
            Some(opens) if opens.converting.is_some() => Some(Way::Cancel),
            Some(opens) if opens.address => Some(Way::Stop),
            Some(_) => None,
            None => {
                let saves = (self.capture.as_ref()).is_some_and(|c| c.saving() || c.writes());
                saves.then_some(Way::CancelSave)
            }
        }
    }

    /// Puts away what it `said`, with the repair that a problem offers.
    fn put_away(&mut self, said: Said) {
        match said {
            Said::Problem(words) if self.error.as_ref() == Some(&words) => {
                self.error = None;
                self.repairable = None;
            }
            said => self.heard.put_away(said.words().to_owned()),
        }
    }
}
