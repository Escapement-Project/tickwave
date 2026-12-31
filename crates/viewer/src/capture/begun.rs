//! What a merge goes on with of what was shown as another recording was added to it. What is on its
//! recordings it has itself (`import::merge`); what the reader changed on the merge shown before goes
//! on over that. Taking the others out again gives the recording back as it was.

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::view::format::annotations::Persistence;
use escapement_tickwave_egui::view::format::annotations::persistence::SpanOf;
use escapement_tickwave_egui::{Expected, NoteMoves};
use escapement_tickwave_present::persistence::renamed;
use escapement_tickwave_words::tr;

use super::Capture;
use crate::carry::{self, Axis, Decoders, Laid, On, Opens, Redone};
use crate::leaving::Lost;
use crate::merge::Input;

#[derive(Default)]
pub(super) struct Begun {
    /// The recording it began with, while it is the first of those merged. A capture is moved about by
    /// value.
    pub(super) first: Option<Box<First>>,
    /// The decoders it opened with: others are changes made on it.
    brought: Recipe,
    /// The persistence views it opened with, each by its id with the recording it came with, and how
    /// far those views have been moved with each recording.
    came: Vec<(usize, String)>,
    moved: Vec<i64>,
}

pub(super) struct First {
    pub(super) capture: Capture,
    /// The decoders and the persistence views on it are kept for it to open with again.
    kept: bool,
}

impl Capture {
    /// What is on it as the reader has it, for a merge to bring along.
    pub(super) fn on(&self) -> On {
        let hidden = self.hidden_decoders();
        let otherwise = hidden != self.stored.hidden;
        let lays = &self.folding.lays;
        let on = (self.viewer).recording(|r| Axis::of(r.timebase(), r.sources()));
        On {
            sidecar: self.annotating.read_sidecar(),
            opens: Opens {
                hidden: otherwise.then_some(hidden),
                laid: lays.unsaved().then(|| Laid {
                    tables: lays.written(),
                    on,
                    left_out: 0,
                }),
                ..Opens::default()
            },
        }
    }

    /// The recordings this merge is to be made of again, where it was made of `shown` as that was
    /// before the reader changed what is on it.
    pub fn outdated(&self, shown: &Capture) -> Option<Vec<Input>> {
        let mut inputs = self.stage.merging()?.inputs.clone();
        let now = shown.merged_so_far().swap_remove(0);
        let first = inputs.first_mut().filter(|first| first.name == now.name)?;
        let was = std::mem::replace(&mut first.on, now.on);
        (was != first.on).then_some(inputs)
    }

    /// Begins this merge from `shown`, which it has taken in: held whole where it is the first of those
    /// merged. `kept` where the file of where the reader left off has its decoders and views.
    pub fn begin_from(&mut self, ctx: &egui::Context, mut shown: Capture, kept: bool) {
        self.go_on_from(ctx, &mut shown);
        if shown.stage.merging().is_none() && self.is_first(&shown.merged_so_far()[0].name) {
            // Nothing of it is drawn until it's given back.
            shown.give_room(0);
            let capture = shown;
            self.begun.first = Some(Box::new(First { capture, kept }));
        }
    }

    /// Goes on with the recording that `shown` began with, and with what the reader changed on that,
    /// where it's a merge.
    pub fn go_on_from(&mut self, ctx: &egui::Context, shown: &mut Capture) {
        let first = shown.begun.first.take();
        self.begun.first = first.filter(|f| self.is_first(&f.capture.merged_so_far()[0].name));
        self.begun.brought = self.decoding.running();
        self.begun.came = self.come_with();
        self.decoding.take_registry(&shown.decoding.registry());
        self.decoding.open(shown.decoding.open_still());
        if shown.stage.merging().is_none() {
            return;
        }
        let tables =
            |recipe: &Recipe| carry::decoders(&recipe.to_tables(), |c| self.taken_as(shown, c));
        let [mine, was] = [&shown.decoding.running(), &shown.begun.brought].map(tables);
        let decoders = Decoders::over(&mine, &was, &self.begun.brought.to_tables());
        self.lay_over(shown, &decoders);
        let named =
            |ids: &[String]| -> Vec<String> { ids.iter().map(|id| decoders.named(id)).collect() };
        let (saved, now) = (named(&shown.stored.hidden), named(shown.decoding.hidden()));
        self.decoding.carry_hidden(&saved, &now);
        let open = shown.decoding.open_still();
        self.decoding.open(open.map(|ids| named(&ids)));
        if shown.decoding.expects_otherwise() {
            let mut expected = decoders.expected(shown.decoding.expected());
            let had = decoders.expected(&shown.decoding.expect_saved);
            let new = |e: &&Expected| !had.contains(e) && !expected.contains(e);
            let new: Vec<Expected> = self
                .decoding
                .expected()
                .iter()
                .filter(new)
                .cloned()
                .collect();
            expected.extend(new);
            self.decoding.expect(expected.clone());
            self.decoding.expect_written = expected;
        }
        if mine != was
            && let Ok(recipe) = Recipe::from_tables(&decoders.tables)
        {
            self.decode(ctx, recipe);
        }
    }

    /// The recording `name` is the first of those merged here.
    fn is_first(&self, name: &str) -> bool {
        let merging = self.stage.merging();
        merging.is_some_and(|m| m.inputs.first().is_some_and(|i| i.name == name))
    }

    /// What this merge calls `channel` of `shown`, which it has taken in.
    fn taken_as(&self, shown: &Capture, channel: &str) -> Option<String> {
        let of = shown.merged_so_far();
        let (input, own) = match shown.stage.merging() {
            None => (&of[0].name, channel),
            Some(was) => {
                let c = was.channels.iter().find(|c| c.name == channel)?;
                (&of[c.input].name, c.own.as_str())
            }
        };
        let merging = self.stage.merging()?;
        let mut channels = merging.channels.iter();
        let same = channels.find(|c| c.own == own && merging.inputs[c.input].name == *input)?;
        Some(same.name.clone())
    }

    /// Goes on with the persistence views as the reader had them on `shown`, a merge that this one has
    /// taken in, whose decoders go by `decoders` here.
    fn lay_over(&mut self, shown: &Capture, decoders: &Decoders) {
        let reads = |id: &str| (decoders.tables.iter()).any(|d| d.id == decoders.named(id));
        let over = |view: &Persistence| {
            let on = &view.traces.first()?.channel;
            let align = shown.aligned(on)?;
            // One that came with its recording is moved with it again.
            let came = shown.begun.came.iter().any(|(_, id)| *id == view.id);
            let stays = match came {
                true => 0,
                false => carry::rescale(align, shown.timebase, self.timebase),
            };
            let mut named = renamed(view, |c| self.taken_as(shown, c), reads)?;
            decoders.lay(&mut named);
            let laid = Laid {
                tables: vec![named],
                on: shown.axis_by(on, align)?,
                left_out: 0,
            };
            let to = self.axis_by(&self.taken_as(shown, on)?, stays)?;
            laid.over(to, self.length).pop()
        };
        let was = &shown.folding.lays;
        let (then, now) = (was.filed(), self.folding.lays.filed().to_vec());
        let own = |id: &str| now.iter().find(|v| v.id == id).cloned();
        let mine = was.written();
        let mine = mine.iter().filter_map(|view| match then.contains(view) {
            true => own(&view.id),
            false => over(view),
        });
        let new = |v: &&Persistence| then.iter().all(|t| t.id != v.id);
        let mine = mine.chain(now.iter().filter(new).cloned()).collect();
        let opened = was.opened().iter().filter_map(over).collect();
        let lays = &mut self.folding.lays;
        lays.resume(now, mine);
        lays.open(opened);
        lays.show(shown.folding.shown());
    }

    /// The persistence views that came with the recordings merged here.
    fn come_with(&self) -> Vec<(usize, String)> {
        let views = self.folding.lays.filed().iter();
        let with = |v: &Persistence| Some((self.input(&v.traces.first()?.channel)?, v.id.clone()));
        views.filter_map(with).collect()
    }

    /// Has the persistence views that came along move with their recordings, where the shape has the
    /// notes by `moves`, as Save has them do: as one on no channel. One set up on the merge stays where
    /// it shows.
    pub(super) fn move_views(&mut self, moves: &NoteMoves) {
        let Some(merging) = self.stage.merging() else {
            return;
        };
        let by = |k: usize| {
            let own = merging.channels.iter().filter(|c| c.input == k);
            moves.of(&own.map(|c| c.name.clone()).collect::<Vec<_>>(), None)
        };
        let now: Vec<i64> = (0..merging.inputs.len()).map(by).collect();
        let was = std::mem::replace(&mut self.begun.moved, now.clone());
        if was == now || self.begun.came.is_empty() {
            return;
        }
        let moved = |mut view: Persistence| {
            let came = self.begun.came.iter().find(|(_, id)| *id == view.id);
            if let (Some((k, _)), Some(SpanOf::Ticks { start, end })) = (came, &mut view.span) {
                let by = now[*k] - was.get(*k).copied().unwrap_or(0);
                (*start, *end) = (*start + by, *end + by);
            }
            view
        };
        let lays = &mut self.folding.lays;
        let filed: Vec<_> = lays.filed().iter().cloned().map(moved).collect();
        let mine = lays.written().into_iter().map(moved).collect();
        lays.saved(filed.clone());
        lays.resume(filed, mine);
    }

    /// Which of the recordings merged here `channel` came from.
    fn input(&self, channel: &str) -> Option<usize> {
        let mut channels = self.stage.merging()?.channels.iter();
        Some(channels.find(|c| c.name == channel)?.input)
    }

    /// How far what came with the recording of `channel` is moved here.
    fn aligned(&self, channel: &str) -> Option<i64> {
        let moved = self.begun.moved.get(self.input(channel)?);
        Some(moved.copied().unwrap_or(0))
    }

    /// The axis this merge shows, by where the source of `channel` lies on it with its recording
    /// aligned by `align`.
    fn axis_by(&self, channel: &str, align: i64) -> Option<Axis> {
        let c = self.channels.iter().position(|c| c.name == channel)?;
        let mapping = (self.viewer).recording(|r| r.moved(&[])?.mapping(c)).ok()?;
        Some(Axis {
            timebase: self.timebase,
            origin: mapping.origin() + align,
            begin_s: 0.0,
        })
    }

    /// What the reader made of the decoders this merge opened with, where they're others now.
    pub(super) fn redone(&self) -> Option<Redone> {
        let (was, now) = (&self.begun.brought, &self.decoding.recipe);
        let [before, mine] = [was, now].map(|recipe| self.by_saved_channels(recipe));
        let own = |id: &String| was.analyses.iter().all(|a| a.id != *id);
        let own = now.analyses.iter().filter(|a| own(&a.id));
        let left_out = own.filter(|a| mine.iter().all(|m| m.id != a.id)).count();
        (was != now).then_some(Redone {
            was: before,
            mine,
            left_out,
        })
    }

    /// What is on this merge has changes that aren't saved.
    pub(super) fn merge_changed(&self) -> bool {
        let changed = |f: &First| f.capture.editing_lost(f.kept);
        self.begun.first.as_deref().is_some_and(changed) || self.set_up_here() != (false, false)
    }

    /// Whether decoders, and persistence views, were set up on this merge and aren't saved.
    fn set_up_here(&self) -> (bool, bool) {
        let decoders = self.decoding.recipe != self.begun.brought;
        (decoders, self.folding.lays.unsaved())
    }

    /// The question before recording `k` is taken out of this merge, where something that isn't saved
    /// goes with it.
    pub fn asks_without(&self, k: usize) -> Option<String> {
        let inputs = &self.stage.merging()?.inputs;
        let name = &inputs.get(k)?.name;
        let first = self.begun.first.as_deref().filter(|_| k == 0);
        let words = match first.filter(|f| f.capture.editing_lost(f.kept)) {
            Some(first) => match first.capture.changed() {
                Lost::Annotations => tr!(
                    "The annotations have changes that aren't saved. Take {name} out and lose them?",
                    name
                ),
                Lost::Channels => tr!(
                    "The channels have changes that aren't saved. Take {name} out and lose them?",
                    name
                ),
                Lost::Both => tr!(
                    "The channels and the annotations have changes that aren't saved. Take {name} out \
                     and lose them?",
                    name
                ),
            },
            // One left alone is as it was before.
            None if inputs.len() == 2 => match self.set_up_here() {
                (true, false) => tr!(
                    "The decoders have changes that aren't saved. Take {name} out and lose them?",
                    name
                ),
                (false, true) => tr!(
                    "The persistence views have changes that aren't saved. Take {name} out and lose \
                     them?",
                    name
                ),
                (true, true) => tr!(
                    "The decoders and the persistence views have changes that aren't saved. Take \
                     {name} out and lose them?",
                    name
                ),
                (false, false) => return None,
            },
            None => return None,
        };
        Some(words)
    }

    /// The recording this merge began with, as it was then, for where the others are taken out.
    pub fn take_first(&mut self) -> Option<Capture> {
        Some(self.begun.first.take()?.capture)
    }
}
