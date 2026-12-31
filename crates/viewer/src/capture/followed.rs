//! A recording that another program is still writing, shown as far as it goes: what came of it each
//! frame, and the finished recording in its place once there is one.

mod notes;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect};
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::{Viewer, Window};
use escapement_tickwave_words::tr;

use self::notes::{Kept, StandIn};
use super::{Capture, Opened, Stage};
use crate::annotation_edit::Editing;
use crate::explain::Failure;
use crate::following::{Following, Stands, Started};
use crate::keys;
use crate::repairing::unrepairable;
use crate::source::{Hand, Source};

/// How often, at most, the list takes in the annotations that come.
const LIST: Duration = Duration::from_secs(1);

pub struct Followed {
    following: Following,
    stands: Stands,
    /// When something last came of it.
    grew: Instant,
    /// The sidecar it was opened with, which the finished recording is read with.
    hand: Option<Hand>,
    /// The viewer may still have to take in the last that came.
    fresh: bool,
    /// How many annotations it had the last two times the list was read, and when that was.
    listed: [usize; 2],
    listed_at: Instant,
    /// Where the finished recording is: at its own path, or a repaired copy's.
    finished: Option<Source>,
    opening: Option<Opening>,
    /// What the reader's notes are edited over, once they're read.
    stand_in: Option<StandIn>,
}

/// The finished recording on its way, with what the reader had as it began.
struct Opening {
    result: Pending<Result<Capture, Failure>>,
    kept: Kept,
}

impl Followed {
    /// Why it isn't followed any more, where it isn't.
    pub fn stopped(&self) -> Option<&str> {
        match &self.stands {
            Stands::Stopped { why, .. } => Some(why),
            _ => None,
        }
    }

    /// The files in the folder for scratch files it has.
    pub fn spools(&self) -> impl Iterator<Item = &Path> {
        let noted = self.stand_in.as_ref().and_then(StandIn::spool);
        noted.into_iter().chain([self.following.copy().path()])
    }

    /// The file of the sidecar the finished recording is read with, or where one would be.
    pub fn sidecar(&self, source: &Source) -> Option<PathBuf> {
        match &self.hand {
            Some(Hand::Path(path)) => Some(path.clone()),
            Some(Hand::Read(_) | Hand::Unread { .. }) => None,
            None => source.beside(),
        }
    }

    /// A repair can write what there is of it.
    fn repairs(&self) -> bool {
        match self.stands {
            _ if self.finished.is_some() => false,
            Stands::Quiet => true,
            Stands::Stopped { damaged, .. } => damaged,
            Stands::Growing | Stands::Finished => false,
        }
    }

    fn stop(&mut self, why: String) {
        self.finished = None;
        self.opening = None;
        self.stands = Stands::Stopped {
            why,
            damaged: false,
        };
    }
}

impl Capture {
    /// As `open_source`, but a file that another program is still writing is followed, its copy in
    /// `spools`.
    pub fn open_or_follow(
        ctx: &egui::Context,
        source: Source,
        hand: Option<Hand>,
        spools: &Path,
    ) -> Result<Self, Failure> {
        let failure = match Self::open_source(ctx, source.clone(), hand.clone()) {
            Err(failure @ Failure::Unfinished { .. }) => failure,
            opened => return opened,
        };
        let Some(path) = source.file() else {
            return Err(failure);
        };
        let (following, first) = match Following::start(ctx, path, spools) {
            Ok(Started::Following(following, first)) => (following, first),
            Ok(Started::Finished) => return Self::open_source(ctx, source, hand),
            Ok(Started::Nothing) => {
                return Err(match unrepairable(path) {
                    Some(message) => Failure::Unrepairable {
                        name: source.name(),
                        message,
                    },
                    None => failure,
                });
            }
            Err(_) => return Err(failure),
        };
        let viewer = Viewer::live(ctx, following.copy().path(), *first)
            .map_err(|error| Failure::of_open(&error, &source.name()))?;
        let opened = Opened {
            size: path.metadata().ok().map(|m| m.len()),
            ..Opened::new(source, viewer)
        };
        let mut capture = Self::of(ctx, opened);
        (capture.decoding).follow(Arc::clone(following.copy()));
        capture.stage = Stage::Followed(Box::new(Followed {
            following,
            stands: Stands::Growing,
            grew: Instant::now(),
            hand,
            fresh: false,
            listed: [0; 2],
            listed_at: Instant::now(),
            finished: None,
            opening: None,
            stand_in: None,
        }));
        Ok(capture)
    }

    /// The file followed, where one is.
    pub fn follows(&self) -> Option<&Path> {
        self.stage.followed().and_then(|_| self.source.file())
    }

    /// Its place in the list of those opened before and what holds it, once it is all there and its
    /// plot has what it waits for.
    pub fn to_sketch(&self) -> Option<(&str, &Source)> {
        let changes = self.follows().is_some() || self.stage.reworked().is_some();
        let settled = !changes && !self.viewer.busy();
        let place = self.place.as_deref().filter(|_| settled)?;
        Some((place, &self.source))
    }

    /// Whether its finished recording is being opened.
    #[cfg(test)]
    pub fn finishing(&self) -> bool {
        (self.stage.followed()).is_some_and(|followed| followed.opening.is_some())
    }

    /// The file followed, where nothing more comes of it and a repair can write what there is.
    pub fn repairable(&self) -> Option<PathBuf> {
        let followed = self.stage.followed()?;
        (followed.repairs()).then(|| self.source.file().map(Path::to_owned))?
    }

    /// Opens `copy`, a repaired one, as the finished recording.
    pub fn finish_as(&mut self, copy: PathBuf) {
        if let Stage::Followed(followed) = &mut self.stage {
            followed.finished = Some(Source::File(copy));
            followed.opening = None;
        }
    }

    /// Where the link stands that repairs a copy of it, at the strip's end.
    pub fn repair_at(&self) -> Option<Rect> {
        self.repairable().and(self.beside()?.quiet)
    }

    /// How long nothing has come of the file followed, once that is worth saying.
    pub fn quiet(&self) -> Option<Duration> {
        let followed = self.stage.followed()?;
        let quiet = matches!(followed.stands, Stands::Quiet | Stands::Stopped { .. });
        quiet.then(|| followed.grew.elapsed())
    }

    /// Takes in what came of a recording followed, called every frame, whether anything is drawn;
    /// once it's finished, that takes its place, but not while `held`. Whether it just did.
    pub fn keep_following(&mut self, ctx: &egui::Context, held: bool) -> bool {
        self.take_news(ctx);
        let finished = self.open_finished(ctx, held);
        self.decoding.keep_up(ctx);
        finished
    }

    fn take_news(&mut self, ctx: &egui::Context) {
        let Stage::Followed(followed) = &mut self.stage else {
            return;
        };
        let news = followed.following.take();
        if followed.stopped().is_none() {
            (followed.stands, followed.grew) = (news.stands, news.grew);
            if followed.stands == Stands::Finished {
                (followed.finished).get_or_insert_with(|| self.source.clone());
            }
        }
        if let Some(snapshot) = news.snapshot {
            self.viewer.update(snapshot);
            self.length = news.length;
            (self.described.length, self.described.bytes) = (news.length, Some(news.read));
            followed.fresh = true;
            // Now too: a viewer that is never done between two snapshots leaves them no other time.
            self.annotating.grew();
            self.decoding.grew();
        }
        // What was read before the viewer took it in is read again.
        if followed.fresh && !self.viewer.busy() {
            followed.fresh = false;
            self.annotating.grew();
        }
        // The viewer takes a snapshot in its own time: the last of them are read a second time.
        if followed.listed != [news.annotations; 2] {
            let since = followed.listed_at.elapsed();
            if since >= LIST {
                followed.listed = [news.annotations, followed.listed[0]];
                followed.listed_at = Instant::now();
                self.read_list(ctx);
            }
            ctx.request_repaint_after(LIST.saturating_sub(since));
        }
    }

    /// Opens the finished recording, where there is one, and once it's open, takes it in.
    fn open_finished(&mut self, ctx: &egui::Context, held: bool) -> bool {
        let kept = self.kept();
        let Stage::Followed(followed) = &mut self.stage else {
            return false;
        };
        let Some(source) = followed.finished.clone().filter(|_| !held) else {
            return false;
        };
        let name = source.name();
        let stopped = |why: &dyn std::fmt::Display| tr!("Could not open {name}: {why}", name, why);
        let Some(kept) = kept else {
            return false;
        };
        // A note since it began isn't in it.
        let opening = (followed.opening.take()).filter(|opening| opening.kept == kept);
        let Some(opening) = opening else {
            let (hand, brought) = (followed.hand.clone(), kept.clone());
            let job = {
                let ctx = ctx.clone();
                move || Self::open_source(&ctx, source, hand)?.bringing(&brought)
            };
            match Pending::spawn(ctx, "tickwave open", job) {
                Ok(result) => followed.opening = Some(Opening { result, kept }),
                Err(why) => followed.stop(stopped(&why)),
            }
            return false;
        };
        let opened = match opening.result.poll() {
            None => {
                followed.opening = Some(opening);
                return false;
            }
            Some(Ok(Ok(opened))) => opened,
            Some(Ok(Err(failure))) => {
                followed.stop(failure.words());
                return false;
            }
            Some(Err(why)) => {
                followed.stop(stopped(&why));
                return false;
            }
        };
        if opened.channels != self.channels || opened.timebase != self.timebase {
            followed.stop(stopped(&tr!("another recording took its place")));
            return false;
        }
        self.become_finished(ctx, opened, &opening.kept);
        true
    }

    /// Takes in `opened`, what this one followed, finished, with what was `kept`: everything the
    /// reader set stays.
    fn become_finished(&mut self, ctx: &egui::Context, opened: Self, kept: &Kept) {
        self.length = opened.length;
        if let Window::Follow { span } = self.state.window
            && span < self.length
        {
            self.state.window = Window::At(self.length - span..self.length);
        }
        (self.source, self.read_at, self.stage) = (opened.source, opened.read_at, opened.stage);
        opened.viewer.take_place_of(&self.viewer);
        (self.viewer, self.room, self.busy_since) = (opened.viewer, None, None);
        let hidden = (self.stored.hidden.clone(), self.decoding.hidden().to_vec());
        (self.stored, self.described) = (opened.stored, opened.described);
        self.folding.finish(opened.folding);
        let was = std::mem::replace(&mut self.annotating, opened.annotating);
        (self.annotating.writing, self.annotating.wants) = (was.writing, was.wants);
        self.annotating.measures = was.measures;
        self.annotating.grew();
        self.sidecar_from(was.address.map(|(url, _)| url));
        if let (Editing::Ready(was), Some(now)) =
            (was.editing, self.annotating.editing.document_mut())
        {
            let navigation = &mut self.navigating.navigation;
            let chosen = navigation.selected_id();
            if let Some(id) = chosen.and_then(|id| now.renamed(&was, &id)) {
                navigation.select_id(id);
            }
            if let Some(writing) = &mut self.annotating.writing {
                writing.renamed(|id| now.renamed(&was, id));
            }
        }
        let left = kept.left();
        let theirs = !opened.decoding.saved_recipe().analyses.is_empty();
        match (theirs, &left.decoders) {
            (true, Some(_)) => {
                self.decoding = opened.decoding;
                self.decode_as(ctx, &left);
            }
            // The reader's go on where the recording has none.
            (false, Some(_)) => {
                self.decoding.finish(&self.source, opened.decoding);
                self.annotating.viewed = was.viewed;
                *self.annotating.viewed() = self.annotating.read_sidecar();
            }
            (_, None) => self.decoding = opened.decoding,
        }
        self.decoding.carry_hidden(&hidden.0, &hidden.1);
        self.undoing.refiled();
        self.read_list(ctx);
    }

    /// End goes back to following, the window as wide as it is: called after the capture is drawn,
    /// as `home` is.
    pub fn end(&mut self, ctx: &egui::Context) {
        if self.stage.followed().is_none() || ctx.text_edit_focused() {
            return;
        }
        if keys::APP.take(ctx, keys::ANYWHERE, keys::FOLLOW)
            && let Window::At(window) = &self.state.window
        {
            let whole = window.start <= 0 && window.end >= self.length;
            let span = match whole {
                true => i64::MAX,
                false => window.end - window.start,
            };
            self.state.window = Window::Follow { span };
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
impl Capture {
    pub fn details(&self) -> Vec<(String, String)> {
        crate::facts::rows(&self.described)
            .into_iter()
            .map(|(label, value)| (label.said().to_owned(), value))
            .collect()
    }

    /// How many annotations the list has.
    pub fn annotations(&self) -> usize {
        self.navigating.navigation.notes().len()
    }

    /// Whether the list's notes are still being read.
    pub fn reading_notes(&self) -> bool {
        self.navigating.navigation.reading()
    }

    /// The foot's lists, and the shelf that shows them.
    pub fn shelf_mut(&mut self) -> &mut escapement_tickwave_egui::shelf::ShelfState {
        &mut self.shelf
    }

    /// How long the recording is, once the viewer has drawn it.
    pub fn length(&self) -> Option<i64> {
        self.seen().map(|_| self.length)
    }

    /// The stretch in view, once the viewer has drawn it: to a column, by which one that follows
    /// moves.
    pub fn seen(&self) -> Option<std::ops::Range<i64>> {
        let window = (self.state.window).resolve(Some(&(0..self.length)), None);
        let drawn = self.viewer.answer()?.window.clone();
        let column = (window.end - window.start) / 200;
        let near = |a: i64, b: i64| (a - b).abs() <= column;
        let there = near(drawn.start, window.start) && near(drawn.end, window.end);
        (there && !self.viewer.busy()).then_some(window)
    }

    /// The recording's id.
    pub fn id(&self) -> String {
        self.viewer
            .recording(|r| r.content_id())
            .unwrap()
            .to_string()
    }
}
