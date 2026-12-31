//! What opens in a tab's place: a recording, a capture to convert, several to merge; and how what has
//! opened takes the place of the one shown.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui::Context;
use escapement_tickwave_desktop::Stopped;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_words::tr;

use super::Tab;
use crate::capture::{Capture, made, places};
use crate::convert::{self, Converting, Progress};
use crate::examples::Example;
use crate::explain::Failure;
use crate::files::{self, SIDECAR_ALONE, Taken};
use crate::folders::filename;
use crate::handed::Given;
use crate::http::{self, Http, is_address};
use crate::jobs::start;
use crate::leaving::{Leave, Unsaved};
use crate::navigation::OpenAt;
use crate::opening::{Opening, Opens, Received, open_at, sidecar_at, takes_place};
use crate::recent::{self, Recent};
use crate::shared::{Asked, Shared, What};
use crate::source::{Files, Hand, Item, Source, items};
use crate::{capture_words, merge};

impl Tab {
    pub fn open(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        path: PathBuf,
        annotations: Option<PathBuf>,
        target: OpenAt,
    ) {
        self.open_source(
            shared,
            ctx,
            Source::File(path),
            annotations.map(Hand::Path),
            target,
        );
    }

    /// Opens what the command line gave, at `target`: a file or an address, with a sidecar that is
    /// either; without a sidecar, a folder, a capture or a zip as Open… takes it. Any other file opens
    /// as a recording, whatever its name.
    pub fn open_given(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        capture: PathBuf,
        annotations: Option<PathBuf>,
        target: OpenAt,
    ) {
        let text = |p: &PathBuf| p.to_string_lossy().into_owned();
        let sidecar = annotations.as_ref().map(text);
        if sidecar.is_none() && !is_address(&text(&capture)) {
            if capture.is_dir() {
                if let Some((paths, folder)) = self.read_folder(&capture) {
                    let items = items(paths);
                    let files = Files {
                        items,
                        folder,
                        target,
                    };
                    self.take(shared, ctx, files);
                }
                return;
            }
            let taken = files::taken(&[filename(&capture)], Err(SIDECAR_ALONE));
            match taken {
                Taken::Convert | Taken::Unzip { .. } => {
                    let files = Files {
                        items: vec![Item::path(capture)],
                        folder: None,
                        target,
                    };
                    return self.take(shared, ctx, files);
                }
                _ => {
                    if let Some(why) = files::unread_own(&[filename(&capture)]) {
                        return self.unopen(filename(&capture), why.into());
                    }
                }
            }
        }
        match (is_address(&text(&capture)), &sidecar) {
            (true, _) => self.open_address(shared, ctx, text(&capture), sidecar, target),
            (false, Some(sidecar)) if is_address(sidecar) => {
                let (sidecar, options) = (sidecar.clone(), shared.reading());
                let source = Source::File(capture);
                let what = Opens {
                    address: true,
                    ..Opens::of(&source)
                };
                let left = shared.left_off();
                let spools = shared.spools.clone();
                self.begin(shared, ctx, what, move |ctx, _, _| {
                    let hand = sidecar_at(&sidecar, &options);
                    open_at(ctx, source, Some(hand), left, target, &spools)
                });
            }
            (false, _) => self.open(shared, ctx, capture, annotations, target),
        }
    }

    /// Opens the recording `source` holds on a worker, with the sidecar `hand` or the one beside
    /// it, at `target`.
    pub fn open_source(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        source: Source,
        hand: Option<Hand>,
        target: OpenAt,
    ) {
        let what = Opens {
            over: self.capture.is_some() && hand.is_some(),
            ..Opens::of(&source)
        };
        self.open_as(shared, ctx, what, (source, hand), target);
    }

    /// Opens `what`, whose recording and sidecar's hand-written file are `from`.
    pub fn open_as(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        what: Opens,
        (source, hand): (Source, Option<Hand>),
        target: OpenAt,
    ) {
        let left = shared.left_off();
        let spools = shared.spools.clone();
        self.begin(shared, ctx, what, move |ctx, _, _| {
            open_at(ctx, source, hand, left, target, &spools)
        });
    }

    /// Opens the recording at the address `url` on a worker, with the sidecar `sidecar` gives,
    /// an address or a path, at `target`.
    pub fn open_address(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        url: String,
        sidecar: Option<String>,
        target: OpenAt,
    ) {
        let options = shared.reading();
        let what = Opens {
            name: http::name_of_address(&url),
            place: recent::address(&url),
            address: true,
            over: self.capture.is_some() && sidecar.is_some(),
            ..Opens::default()
        };
        let left = shared.left_off();
        self.begin(shared, ctx, what, move |ctx, stop, received| {
            let mut heard = |got, of| {
                received.hear(got, of);
                ctx.request_repaint();
            };
            let http = Http::open(&url, options.clone(), stop, &mut heard)
                .map_err(|e| Failure::of_http(&e))?;
            let hand = (sidecar.as_ref()).map(|sidecar| sidecar_at(sidecar, &options));
            let source = Source::Url(Arc::new(http));
            let mut capture = open_at(ctx, source, hand, left, target, &options.spools)?;
            capture.sidecar_from(sidecar.filter(|sidecar| is_address(sidecar)));
            Ok(capture)
        });
    }

    /// Opens `example`, which the list of recent ones doesn't have: it is always there.
    pub fn open_example(&mut self, shared: &mut Shared, ctx: &Context, example: &'static Example) {
        let what = Opens {
            name: example.name(),
            ..Opens::default()
        };
        let left = shared.left_off();
        let spools = shared.spools.clone();
        self.begin(shared, ctx, what, move |ctx, _, _| {
            let opened = example.open(&spools).map_err(|why| Failure::Other {
                message: tr!("Could not open {name}: {why}", name = example.name(), why),
            });
            open_at(ctx, opened?, None, left, OpenAt::default(), &spools)
        });
    }

    /// Asks for a tab to open `given` in.
    pub fn ask_to_open(&self, shared: &mut Shared, given: Given) {
        let (by, what) = (self.id, What::Given(Box::new(given)));
        shared.asked.push(Asked { by, what });
    }

    /// Asks for a tab to open `files` in.
    pub fn ask_for(&self, shared: &mut Shared, files: Files) {
        let (by, what) = (self.id, What::Files(files));
        shared.asked.push(Asked { by, what });
    }

    /// Opens one of the recent ones again.
    pub fn open_recent(&mut self, shared: &mut Shared, place: String) {
        if !is_address(&place) && matches!(Path::new(&place).try_exists(), Ok(false)) {
            return self.gone(
                shared,
                &place,
                tr!("There's nothing at {place} any more.", place),
            );
        }
        self.ask_to_open(shared, Given::new(place.into(), None, OpenAt::default()));
    }

    /// Says `why` nothing is at `place`, which leaves the list where it was on it.
    pub fn gone(&mut self, shared: &mut Shared, place: &str, why: String) {
        let listed = shared.recent.has(place);
        self.kept(shared, |recent| recent.remove(place));
        let name = match is_address(place) {
            true => http::name_of_address(place),
            false => filename(Path::new(place)),
        };
        let why = match listed {
            true => format!("{why} {}", tr!("It's off the list now.")),
            false => why,
        };
        self.unopen(name, why);
    }

    /// Changes the list of recent ones, and says where it can't be kept.
    pub fn kept(
        &mut self,
        shared: &mut Shared,
        change: impl FnOnce(&mut Recent) -> Option<String>,
    ) {
        if let Some(problem) = change(&mut shared.recent) {
            self.error = Some(problem);
        }
    }

    /// Runs `job`, which opens `what`, on a worker as the open under way, in place of any other:
    /// the one it replaces is dropped, which stops it, and what it was reading goes with it, a
    /// spool file included.
    pub fn begin(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        what: Opens,
        job: impl FnOnce(&Context, &AtomicBool, &Received) -> Result<Capture, Failure> + Send + 'static,
    ) {
        // The recording open may be the one that opens.
        let kept = self.keep_left(shared);
        self.opening = None;
        self.repairable = None;
        let unsaved = match what.unasked {
            true => Unsaved::default(),
            false => Unsaved::of(self.capture.as_ref(), kept),
        };
        self.error = start(&mut self.opening, Opening::start(ctx, what, unsaved, job));
    }

    /// Converts the capture `chosen` names among `items` on a worker as the open under way, and
    /// opens it at `target`, saying how far each pass has got.
    pub fn convert(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        (chosen, items): (files::CaptureFiles, Vec<Item>),
        target: OpenAt,
    ) {
        let first = chosen.files.first().map_or("", |&i| items[i].name.as_str());
        let (spools, progress) = (shared.spools.clone(), Progress::new(ctx));
        let what = Opens {
            name: capture_words::capture_name(chosen.kind, &chosen.stem, first),
            place: recent::capture(&chosen, &items),
            converting: Some(Converting(Arc::clone(&progress))),
            ..Opens::default()
        };
        self.begin(shared, ctx, what, move |ctx, cancelled, _| {
            let mut made = made::converted(ctx, &chosen, &items, &spools, &progress, cancelled)?;
            made.open_at(target);
            Ok(made)
        });
    }

    /// Converts the shown capture again with `adding`'s channels, worked out from its own, as the
    /// open under way; Cancel leaves what is shown.
    pub fn add_channel(&mut self, shared: &mut Shared, ctx: &Context, adding: convert::Adding) {
        self.convert_again(shared, ctx, adding, false);
    }

    fn convert_again(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        adding: convert::Adding,
        goes_on: bool,
    ) {
        let Some(again) = self.capture.as_ref().and_then(|c| c.again(adding)) else {
            return;
        };
        let (spools, progress) = (shared.spools.clone(), Progress::new(ctx));
        let what = Opens {
            name: again.first.name.clone(),
            converting: Some(Converting(Arc::clone(&progress))),
            again: Some(again.carrying.as_ref().map(|c| c.hand.clone())),
            goes_on,
            ..Opens::default()
        };
        self.begin(shared, ctx, what, move |ctx, _, _| {
            made::again(ctx, again, &spools, &progress)
        });
    }

    /// Shows `opened`, the shown capture converted again to add a channel, or that or the shown merge made
    /// again to go `on` as it is, as the shown one stands, unless Save has been done with that since. Where
    /// its notes or decoders changed since the conversion began with `hand`, it is opened again with those
    /// first.
    pub fn place_again(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        mut opened: Capture,
        (hand, on): (Option<String>, bool),
    ) {
        let shown = self.capture.as_mut();
        let Some(shown) = shown.filter(|c| c.stage.shaping().is_some()) else {
            return;
        };
        let carrying = shown.carried();
        let now = carrying.as_ref().map(|c| c.hand.clone());
        if now != hand
            && let Some(first) = opened.stage.shaping().and_then(|s| s.first()).cloned()
        {
            let what = Opens {
                name: first.name.clone(),
                again: Some(now),
                goes_on: on,
                ..Opens::default()
            };
            let source = opened.source.clone();
            drop(opened);
            return self.begin(shared, ctx, what, move |ctx, _, _| {
                made::reopened(ctx, source, first, carrying)
            });
        }
        opened.place = shown.place.take();
        opened.works.sheet = shown.works.sheet.carried();
        if opened.stage.merging().is_some() {
            opened.go_on_from(ctx, shown);
        }
        opened.take_over(ctx, shown, on);
        self.seat(shared, opened);
    }

    /// Takes recording `k` out of the merge shown, its list's fields kept: with two or more left,
    /// merges them again as Add does; with one, shows it alone: the one the merge began with as it was
    /// then, another capture shaped again from its first conversion, a recording with its sidecar.
    pub fn remove(&mut self, shared: &mut Shared, ctx: &Context, k: usize) {
        let Some(shown) = &self.capture else { return };
        let Some(merging) = shown.stage.merging() else {
            return;
        };
        let mut inputs = merging.inputs.clone();
        if k >= inputs.len() {
            return;
        }
        inputs.remove(k);
        if inputs.len() >= 2 {
            return self.merge(shared, ctx, merge::Adding::of(inputs));
        }
        let Some(last) = inputs.pop() else { return };
        let fields = shown.table_fields();
        let first = self.capture.as_mut().filter(|_| k > 0);
        if let Some(mut first) = first.and_then(Capture::take_first) {
            if let Some(mut fields) = fields {
                fields.add(&last.added);
                first.restore_fields(fields);
            }
            (self.opening, self.error) = (None, None);
            return self.seat(shared, first);
        }
        let what = Opens {
            name: last.name.clone(),
            file: last.source.file().map(Path::to_path_buf),
            left: Some(last.added.clone()),
            ..Opens::default()
        };
        self.begin(shared, ctx, what, move |ctx, _, _| made::alone(ctx, last));
    }

    /// Makes what is shown again, to stand as it does: the merge, each of its recordings stretched as its
    /// clock is held, or the capture, in the units typed.
    pub fn make_again(&mut self, shared: &mut Shared, ctx: &Context) {
        let Some(shaping) = self.capture.as_ref().and_then(|c| c.stage.shaping()) else {
            return;
        };
        if let Some((adding, goes_on)) = shaping.in_units() {
            return self.convert_again(shared, ctx, adding, goes_on);
        }
        let Some(merging) = shaping.merged() else {
            return;
        };
        let adding = merge::Adding::of(merging.inputs.clone());
        let what = Opens {
            again: Some(None),
            goes_on: true,
            ..Opens::default()
        };
        self.merge_as(shared, ctx, what, adding);
    }

    /// Merges what `adding` merges on a worker as the open under way, saying how far each pass has got;
    /// Cancel puts it away and leaves what is shown.
    pub fn merge(&mut self, shared: &mut Shared, ctx: &Context, adding: merge::Adding) {
        self.merge_as(shared, ctx, Opens::default(), adding);
    }

    fn merge_as(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        what: Opens,
        mut adding: merge::Adding,
    ) {
        // Each stretched as the list has it held.
        let fields = self.capture.as_ref().and_then(Capture::table_fields);
        for input in &mut adding.inputs {
            let stretch = fields.as_ref().map(|f| f.stretch(&input.name));
            input.stretch = stretch.unwrap_or(Ratio::ONE);
        }
        let (spools, progress) = (shared.spools.clone(), Progress::new(ctx));
        let what = Opens {
            name: format!("{}.tickwave", adding.name()),
            converting: Some(Converting(Arc::clone(&progress))),
            ..what
        };
        self.begin(shared, ctx, what, move |ctx, cancelled, _| {
            made::merged(ctx, adding, &spools, &progress, cancelled)
        });
    }

    /// Opens the list's recording at `place`.
    pub fn open_member(&mut self, shared: &mut Shared, ctx: &Context, place: usize) {
        let member = self.set.as_ref().and_then(|set| set.members.get(place));
        let Some(member) = member.cloned() else {
            return;
        };
        let target = self.set.as_mut().map(|set| std::mem::take(&mut set.target));
        let target = target.unwrap_or_default();
        self.open_source(shared, ctx, member.source, member.hand, target);
    }

    /// Shows what `opening` opened, or says why it didn't open.
    pub fn land(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        opening: Opening,
        done: Result<Result<Capture, Failure>, Stopped>,
    ) {
        let Opening { what, unsaved, .. } = opening;
        let result = done.unwrap_or_else(|Stopped| {
            Err(Failure::Other {
                message: tr!(
                    "Could not open {name}: {why}",
                    name = what.name,
                    why = tr!("The file reader stopped")
                ),
            })
        });
        if let Some(rework) = what.rework {
            return match result {
                Ok(opened) => self.place_rework(shared, ctx, opened, rework),
                Err(failure) => self.not_remade(rework.change(), failure.words()),
            };
        }
        let mut opened = match (result, what.again) {
            (Ok(opened), Some(hand)) => {
                return self.place_again(shared, ctx, opened, (hand, what.goes_on));
            }
            (Ok(opened), None) => opened,
            (Err(failure), Some(_)) => return self.not_remade(None, failure.words()),
            (Err(failure), None) => {
                if matches!(failure, Failure::Unfinished { .. }) {
                    self.repairable = what.file;
                }
                match &what.place {
                    Some(place) if failure.gone() => self.gone(shared, place, failure.words()),
                    _ => self.unopen(what.name, failure.words()),
                }
                return;
            }
        };
        if !takes_place(self.capture.as_mut(), &mut opened, what.over) {
            return;
        }
        let shown = || self.capture.as_ref()?.table_fields();
        if let Some((added, mut fields)) = what.left.and_then(|left| Some((left, shown()?))) {
            fields.add(&added);
            opened.restore_fields(fields);
        }
        if let Some(place) = &what.place {
            self.kept(shared, |recent| recent.add(place));
        }
        opened.place = what.place;
        self.place_or_ask(shared, ctx, (Box::new(opened), what.over), unsaved);
    }

    /// Shows `opened`, or asks first where the capture shown has changes that it didn't have as that
    /// began to open, `unsaved`: into a merge they go along, but for a note being written.
    pub fn place_or_ask(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        (opened, over): (Box<Capture>, bool),
        unsaved: Unsaved,
    ) {
        let kept = self.keep_left(shared);
        let mut now = Unsaved::of(self.capture.as_ref(), kept);
        if opened.stage.merging().is_some() {
            (now.annotations, now.any) = (false, false);
        }
        match now.more_than(unsaved) {
            true => {
                self.leaving = Some(Leave::Place {
                    opened,
                    over,
                    unsaved,
                });
            }
            false => self.place(shared, ctx, *opened, over),
        }
    }

    /// Shows `opened` in the shown capture's place: `over` where it is the same one, with another
    /// sidecar. A merge goes on from it.
    pub fn place(&mut self, shared: &mut Shared, ctx: &Context, mut opened: Capture, over: bool) {
        let kept = self.keep_left(shared);
        // Another capture starts at the rows, as it opens; the same with another sidecar keeps its
        // persistence views and what is open.
        if let Some(shown) = self.capture.as_ref().filter(|_| over) {
            opened.carry_views(shown);
            opened.carry_view(shown, &places(&shown.own_names(), &opened.own_names()));
            opened.place = opened.place.or_else(|| shown.place.clone());
        }
        let outdated = self.capture.as_ref().and_then(|c| opened.outdated(c));
        if let Some(inputs) = outdated {
            return self.merge(shared, ctx, merge::Adding::of(inputs));
        }
        if opened.stage.merging().is_some()
            && let Some(shown) = self.capture.take()
        {
            // As the list stands by now: the reader could go on with it as the merge was made.
            if let Some(fields) = shown.table_fields() {
                opened.restore_fields(fields);
            }
            opened.begin_from(ctx, shown, kept);
        }
        self.seat(shared, opened);
    }

    fn seat(&mut self, shared: &Shared, mut opened: Capture) {
        opened.heed(&shared.settings);
        opened.works.spools.clone_from(&shared.spools);
        for (file, decoders) in shared.modules() {
            opened.module_loaded(&file, Ok(decoders));
        }
        self.capture = Some(opened);
        if let Some(set) = &mut self.set {
            set.listed = false;
        }
    }
}
