//! What a tab may lose, and asks about first; and where the reader left off in it.

use std::path::PathBuf;

use eframe::egui::{self, Context};
use escapement_tickwave_words::tr;

use super::Tab;
use crate::capture::Capture;
use crate::command::Next;
use crate::examples::EXAMPLES;
use crate::handed::Given;
use crate::leaving::{Leave, Unsaved};
use crate::navigation::OpenAt;
use crate::question;
use crate::recent::Recent;
use crate::shared::Shared;
use crate::source::{Files, items};

impl Tab {
    /// Asks before what loses the annotations' unsaved changes: the window's close, cancelled
    /// meanwhile, or another capture. Close without saving or Open without saving goes on;
    /// Keep editing, Escape or a click off the ask stays. Of a note being written it asks first.
    pub fn ask_to_leave(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        frame: &eframe::Frame,
        theme: usize,
    ) {
        let Some(leave) = &self.leaving else {
            return;
        };
        if let Some(capture) = self.capture.as_mut().filter(|c| c.unfinished()) {
            match capture.ask_to_leave(ctx, &shared.palettes[theme], leave.adds()) {
                Some(true) => self.leave_again(shared, ctx, frame),
                Some(false) => self.leaving = None,
                None => {}
            }
            return;
        }
        let (words, go) = leave.asks(self.capture.as_ref());
        let answer = question::ask(
            ctx,
            &shared.palettes[theme],
            &words,
            &[go, tr!("Keep editing")],
            1,
        );
        let Some(answer) = answer else {
            return;
        };
        match self.leaving.take().filter(|_| answer == 0) {
            Some(Leave::Close) => {
                shared.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(Leave::Shut) => self.gone = true,
            Some(Leave::Open(next)) => self.go(shared, ctx, frame, next),
            Some(Leave::Place { opened, over, .. }) => self.place(shared, ctx, *opened, over),
            None => {}
        }
    }

    /// What the reader asked for, asked for again now that no note is being written: that may lose
    /// other changes.
    pub fn leave_again(&mut self, shared: &mut Shared, ctx: &Context, frame: &eframe::Frame) {
        match self.leaving.take() {
            Some(Leave::Close) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Some(Leave::Shut) => {
                self.gone = self.may_go(shared);
            }
            Some(Leave::Open(next)) => self.open_next(shared, ctx, frame, next),
            Some(Leave::Place {
                opened,
                over,
                unsaved,
            }) => self.place_or_ask(shared, ctx, (opened, over), unsaved),
            None => {}
        }
    }

    /// Keeps where the reader left off in the recording open, for it to open so again. Whether the
    /// file has it, with the decoders, the persistence views and the rows that channels share.
    pub fn keep_left(&mut self, shared: &mut Shared) -> bool {
        shared.written.extend(shared.left.wait());
        self.told(shared);
        let Some(capture) = &mut self.capture else {
            return false;
        };
        let Some(open) = capture.leaving() else {
            return false;
        };
        let Some(left) = shared.left.keep(&open) else {
            return false;
        };
        capture.kept_as(&open.id, left);
        true
    }

    /// Whether the window's close, or another opened in its place, would lose changes: not the
    /// decoders', the persistence views' or the shared rows', which the recording opens with again once
    /// they're kept.
    pub fn loses(&mut self, shared: &mut Shared) -> bool {
        let kept = self.keep_left(shared);
        Unsaved::of(self.capture.as_ref(), kept).any
    }

    /// Whether the window's close would lose something, which it then asks about first.
    pub fn asks_to_close(&mut self, shared: &mut Shared) -> bool {
        let shown = |of: fn(&Capture) -> bool| self.capture.as_ref().is_some_and(of);
        shown(Capture::unfinished) || shown(Capture::unsaved) && self.loses(shared)
    }

    /// Whether the tab may go now. Where it would lose something it asks first.
    pub fn may_go(&mut self, shared: &mut Shared) -> bool {
        let asks = self.asks_to_close(shared);
        if asks {
            self.leaving = Some(Leave::Shut);
        }
        !asks
    }

    /// Takes in what the file has of its recording since it was written.
    fn told(&mut self, shared: &mut Shared) {
        let Some(capture) = &mut self.capture else {
            return;
        };
        let own = self.id;
        (shared.written)
            .retain(|wrote| wrote.by != own || !capture.kept_as(&wrote.id, wrote.left.clone()));
    }

    /// Clears the list of recent ones, and where the reader left off in each recording: the one open
    /// is kept again once it's opened again.
    pub fn forget(&mut self, shared: &mut Shared) {
        self.kept(shared, Recent::clear);
        shared.left.wait();
        if let Some(problem) = shared.left.clear() {
            self.error = Some(problem);
        }
        if let Some(capture) = &mut self.capture {
            capture.forget();
        }
    }

    /// Opens what the reader asked for, or asks first where that would lose changes. Another recording
    /// of the set, or annotations in place of these, loses what isn't saved; taking one out of a merge,
    /// what was on it alone; and each, as an Add does, a note being written. Annotations that don't go
    /// with this one lose nothing: why is said at once.
    pub fn open_next(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        frame: &eframe::Frame,
        next: Next,
    ) {
        if self.busy(shared).is_some() && !matches!(next, Next::ShapeAgain) {
            return;
        }
        if let Next::Dropped(paths, folder) = &next
            && let Some((name, say)) = self.refused(paths, folder.as_deref())
        {
            return self.unopen(name, say.into());
        }
        let shown = |of: fn(&Capture) -> bool| self.capture.as_ref().is_some_and(of);
        let loses = match &next {
            // Each opens in a tab of its own, where this one has something in it.
            Next::Pick
            | Next::Folder
            | Next::Dropped(..)
            | Next::Recent(_)
            | Next::Example(_)
            | Next::Address { .. } => false,
            _ if shown(Capture::unfinished) => true,
            Next::Add { .. } => false,
            Next::Remove(k) => {
                (self.capture.as_ref()).is_some_and(|c| c.asks_without(*k).is_some())
            }
            Next::ShapeAgain => shown(Capture::unsaved) || shown(Capture::sidecar_since),
            _ => shown(Capture::unsaved) && self.loses(shared),
        };
        match loses {
            true => self.leaving = Some(Leave::Open(next)),
            false => self.go(shared, ctx, frame, next),
        }
    }

    pub fn go(&mut self, shared: &mut Shared, ctx: &Context, frame: &eframe::Frame, next: Next) {
        match next {
            Next::Pick => self.pick_files(ctx, frame, false),
            Next::Folder => self.pick_folder(ctx, frame, false),
            Next::Add { folder: false } => self.pick_files(ctx, frame, true),
            Next::Add { folder: true } => self.pick_folder(ctx, frame, true),
            Next::Annotations => self.pick_annotations(ctx, frame),
            Next::Dropped(paths, folder) => {
                self.ask_for(shared, Files::of(items(paths), folder));
            }
            Next::Member(place) => self.open_member(shared, ctx, place),
            Next::Recent(place) => self.open_recent(shared, place),
            Next::Example(k) => self.open_example(shared, ctx, &EXAMPLES[k]),
            Next::Remove(k) => self.remove(shared, ctx, k),
            Next::Address { recording, sidecar } => {
                let sidecar = sidecar.map(PathBuf::from);
                let given = Given::new(recording.into(), sidecar, OpenAt::default());
                self.ask_to_open(shared, given);
            }
            Next::ShapeAgain => self.shape_again(shared),
            Next::Repair => {
                if let Some(from) = self.to_repair() {
                    self.pick_repair(ctx, frame, from);
                }
            }
        }
    }
}
