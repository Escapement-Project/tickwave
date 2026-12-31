//! A view for reading: a recording among an app's own words, which link to it and show parts of it, as
//! a web page has it with `<tickwave-view>`, `<tickwave-ref>` and `<tickwave-inset>`.

use std::borrow::Cow;
use std::io;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_view::format::annotations::{Included, View};
use escapement_tickwave_view::readouts::format_brief;
use escapement_tickwave_view::{Bytes, Cache, ChannelKind, Error, Recording};
use escapement_tickwave_words::tr_n;

use crate::decode::{Decode, DecodeOptions, DecodeState, Expected};
use crate::shelf::alone::Alone;
use crate::{Cursors, Palette, TraceState, ViewState, Viewer, ViewerOptions, Window, Y};

mod elsewhere;
mod figure;
mod link;
mod menu;
mod notes;
pub(crate) mod reads;
mod sight;
mod stands;
mod view;

pub use link::Linked;

use elsewhere::Elsewhere;
use figure::Figures;
use link::Links;
use notes::Notes;
use reads::Reads;
use sight::Sight;
use stands::{Going, Stands};

/// What the recording's own thread and the decode's keep read of it, each.
const CACHE_BYTES: usize = 64 << 20;

/// A recording to read in a page of an app's own: what an app keeps for as long as it shows it. `show`
/// draws it, with the rows and the stretch that its sidecar opens it with and the card of what is
/// selected.
///
/// Its citations are the ids of the sidecar's notes and of its aliases, and decoded items by their own,
/// `swd/transfer/377095057`: the app's Copy its citation gives one. One that names nothing is said where
/// it is asked for.
///
/// Dropped, it lets go of the file at once.
pub struct Article {
    /// What it is called, and the file's name where that is another.
    name: [String; 2],
    viewer: Viewer,
    problems: Vec<String>,
    /// None where the sidecar has no decoders.
    pub(crate) decoded: Option<(Decode, DecodeState)>,
    state: ViewState,
    pub(crate) rows: Rows,
    cursors: Cursors,
    /// None takes the app's own colours.
    palette: Option<Arc<Palette>>,
    height: Option<f32>,
    elsewhere: Elsewhere,
    pub(crate) reads: Reads,
    figures: Figures,
    links: Links,
    notes: Notes,
    stands: Stands,
    /// What it is on its way to.
    pub(crate) going: Option<Going>,
    /// What it came to is being brought into sight.
    sight: Option<Sight>,
    /// The last pass that `show` drew it in.
    shown: Option<u64>,
    /// What the graph is to frame next.
    framing: Option<Range<i64>>,
    pub(crate) trail: escapement_tickwave_present::trail::Trail,
    card: Alone,
    menu: Option<menu::Menu>,
}

/// The rows as the recording opens with them.
pub(crate) struct Rows {
    pub traces: Vec<TraceState>,
    lanes: Vec<usize>,
    pub order: Vec<usize>,
}

type Opener = Arc<dyn Fn() -> io::Result<Arc<dyn Bytes>> + Send + Sync>;

impl Article {
    /// The finished recording at `path`, with the annotations bundled in it. `Error::Unfinished` for one
    /// that is still being written, or was cut off: an error's `Display` says so in words for a reader.
    pub fn open(ctx: &egui::Context, path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref().to_owned();
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy().into_owned();
        let file = std::path::absolute(&path).ok();
        let open = move || Ok(Arc::new(std::fs::File::open(&path)?) as Arc<dyn Bytes>);
        let mut article = Self::with(ctx, name, Arc::new(open), None)?;
        article.elsewhere.file = file;
        Ok(article)
    }

    /// `open`, of the recording that `bytes` hold, called `name`. A `sidecar` is a TOML of annotations
    /// that takes the place of those bundled.
    pub fn of_bytes(
        ctx: &egui::Context,
        name: impl Into<String>,
        bytes: impl Into<Cow<'static, [u8]>>,
        sidecar: Option<&str>,
    ) -> Result<Self, Error> {
        let bytes: Arc<[u8]> = bytes.into().into();
        let open = move || Ok(Arc::new(Arc::clone(&bytes)) as Arc<dyn Bytes>);
        Self::with(ctx, name.into(), Arc::new(open), sidecar)
    }

    /// What reads the view and what decodes each open it for themselves.
    pub(crate) fn with(
        ctx: &egui::Context,
        name: String,
        open: Opener,
        sidecar: Option<&str>,
    ) -> Result<Self, Error> {
        let opens = Arc::clone(&open);
        let given: Option<(&str, &[Included<'_>])> = sidecar.map(|s| (s, [].as_slice()));
        let viewer = Viewer::open_bytes(ctx, move || opens(), ViewerOptions::default(), given)?;
        let title = viewer.recording(|r| r.title().map(str::to_owned));
        let (recipe, mut problems) = viewer.recording(recipe_of);
        let stored = viewer.recording(Recording::stored_view);
        let stored = stored.unwrap_or_else(|why| {
            problems.push(why.to_string());
            None
        });
        let stored = stored.unwrap_or_default();
        let (rows, stretch) = viewer.recording(|r| Rows::of(r, &stored));
        let decoded = (!recipe.analyses.is_empty()).then(|| {
            let sidecar = sidecar.map(str::to_owned);
            let registry = escapement_tickwave_decoders::recipe::registry();
            let again = move || {
                let recording = Recording::open(open()?, Cache::new(CACHE_BYTES))?;
                Ok(Arc::new(match &sidecar {
                    Some(sidecar) => recording.with_sidecar(sidecar, &[])?,
                    None => recording,
                }))
            };
            let mut state = DecodeState::default();
            state.expect(expected(&stored));
            state.hide(stored.hidden_decoders);
            state.reading.on = true;
            let decode = Decode::start(ctx, DecodeOptions::default(), registry, recipe, again);
            (decode, state)
        });
        let mut state = ViewState::default();
        if let Some(stretch) = stretch {
            state.window = Window::At(stretch);
        }
        Ok(Self {
            name: [title.unwrap_or_else(|| name.clone()), name],
            viewer,
            problems,
            decoded,
            state,
            rows,
            cursors: Cursors::default(),
            palette: None,
            height: None,
            elsewhere: Elsewhere::default(),
            reads: Reads::default(),
            figures: Figures::default(),
            links: Links::default(),
            notes: Notes::default(),
            stands: Stands::default(),
            going: None,
            sight: None,
            shown: None,
            framing: None,
            trail: Default::default(),
            card: Alone::default(),
            menu: None,
        })
    }

    /// Decodes with the decoders of `registry` in place of the reference ones.
    pub fn decoders(&mut self, registry: Registry) {
        if let Some((decode, state)) = &mut self.decoded {
            decode.set_registry(state, registry);
        }
    }

    /// Draws with `palette`, as the app's own graphs have it; without one, with the colours and fonts
    /// of the `Ui` it is shown in (`Palette::from_visuals`). An app that turns to its other face gives
    /// it again.
    pub fn palette(&mut self, palette: impl Into<Arc<Palette>>) {
        self.palette = Some(palette.into());
    }

    /// Makes it `height` tall, in which its rows scroll; with None, the default, it is as tall as what
    /// it shows.
    pub fn height(&mut self, height: Option<f32>) {
        self.height = height;
    }

    /// Where the recording is on the web, and its sidecar where that isn't bundled in it. Open in tickwave
    /// then has a button where there is no file of it or no app here: tickwave's Open page reads one at
    /// an `https://` address.
    pub fn address(&mut self, recording: impl Into<String>, sidecar: Option<&str>) {
        self.elsewhere.address = Some((recording.into(), sidecar.map(str::to_owned)));
    }

    /// Whether it has a button that opens the recording in tickwave, at the stretch on screen with the
    /// cursors and what is selected: in the app, tickwave-viewer, where that is beside this program or
    /// on PATH, and else on tickwave's Open page. It has by default, where either can open it.
    pub fn open_in_tickwave(&mut self, on: bool) {
        self.elsewhere.left_out = !on;
    }

    /// Goes to the note or the decoded item that `citation` names, as a press on a link to it does:
    /// selects it, its card under the rows, and shows its surroundings. An item is gone to once it is
    /// decoded. The app's page stays where it is: `Response::scroll_to_me` of what `show` returns brings
    /// this into sight.
    pub fn go_to(&mut self, citation: impl Into<String>) {
        self.going = Some(Going::to(citation.into()));
    }

    /// The ticks that the plot shows.
    pub fn window(&self) -> Range<i64> {
        let whole = 0..self.viewer.facts().length;
        self.state.window.resolve(Some(&whole), None)
    }

    pub fn set_window(&mut self, window: Range<i64>) {
        self.state.window = Window::At(window);
    }

    /// The ticks that cursors A and B are at, where they are placed.
    pub fn cursors(&self) -> [Option<i64>; 2] {
        self.cursors.resolved_ticks()
    }

    /// Places cursors A and B, or takes them away; one alone is A.
    pub fn set_cursors(&mut self, at: [Option<i64>; 2]) {
        self.cursors.clear();
        let placed = at.into_iter().flatten().enumerate();
        placed.for_each(|(which, tick)| self.cursors.put_at(which, tick));
    }

    /// What of the sidecar isn't shown, and why, for whoever wrote it: a decoder left out, or a stored
    /// view that doesn't hold.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// What reads the recording, as for a `Graph` of the app's own of the same one.
    pub fn viewer(&self) -> &Viewer {
        &self.viewer
    }

    /// The window, the rows' heights and the note in focus, as the graph has them.
    pub fn state_mut(&mut self) -> &mut ViewState {
        &mut self.state
    }

    /// What it is drawn with in `ui`.
    fn face(&self, ui: &egui::Ui) -> Arc<Palette> {
        let own = self.palette.clone();
        own.unwrap_or_else(|| Palette::from_visuals(ui.visuals()).into())
    }

    /// What it is of, on one line: how long, the channels it shows, and how many notes it has.
    fn facts(&self) -> String {
        let facts = self.viewer.facts();
        let order = &self.rows.order;
        let named = order.iter().map(|&c| facts.channels[c].name.as_str());
        let names = named.collect::<Vec<_>>().join(", ");
        let long = format_brief(facts.length, facts.timebase, facts.step);
        let count = order.len();
        let mut says = tr_n!(
            count,
            "{time}; {n} channel: {names}",
            "{time}; {n} channels: {names}",
            time = long,
            n = count,
            names
        );
        if let Some(n @ 1..) = self.notes.count() {
            says += &tr_n!(n, "; {n} note", "; {n} notes", n);
        }
        says
    }
}

impl Drop for Article {
    fn drop(&mut self) {
        // The decode's worker opened the file for itself.
        if let Some((decode, _)) = &self.decoded {
            decode.release();
        }
        self.viewer.release();
    }
}

impl Rows {
    /// Those that `stored`, the view that `recording` stores, shows, in its order, else every
    /// channel's; and the stretch it opens at, where that isn't all of it.
    fn of(recording: &Recording, stored: &View) -> (Self, Option<Range<i64>>) {
        let channels = recording.channels();
        let named = |name: &String| recording.channel(name);
        let order: Vec<usize> = match &stored.channels {
            Some(names) => names.iter().filter_map(named).collect(),
            None => (0..channels.len()).collect(),
        };
        let traced = |c: &usize| {
            let kind = channels[*c].kind;
            matches!(kind, ChannelKind::Analog | ChannelKind::Derived { .. })
        };
        let (traces, lanes): (Vec<usize>, Vec<usize>) = order.iter().partition(|c| traced(c));
        let trace = |channel| TraceState {
            channel,
            y: Y::Whole,
        };
        let rows = Self {
            traces: traces.into_iter().map(trace).collect(),
            lanes,
            order,
        };
        let length = recording.length();
        let stretch = stored.start.unwrap_or(0)..stored.end.unwrap_or(length);
        (rows, Some(stretch).filter(|s| *s != (0..length)))
    }
}

/// The errors that a reader of `stored` expects.
fn expected(stored: &View) -> Vec<Expected> {
    let kind = |(analysis, kind): &(String, String)| Expected::Kind {
        analysis: analysis.clone(),
        kind: kind.clone(),
    };
    let words = stored.expected.iter().cloned().map(Expected::Words);
    words
        .chain(stored.expected_kinds.iter().map(kind))
        .collect()
}

/// The recipe of the sidecar's decoders, and why those that aren't in it were left out.
fn recipe_of(recording: &Recording) -> (Recipe, Vec<String>) {
    let (tables, mut problems) = match recording.analyses() {
        Ok(read) => read,
        Err(why) => return (Recipe::default(), vec![why.to_string()]),
    };
    let recipe = Recipe::from_tables(&tables).unwrap_or_else(|why| {
        problems.push(why.to_string());
        Recipe::default()
    });
    (recipe, problems)
}
