//! The module's bindings for the decode worker. Shapes go both ways as JSON text, which the
//! worker's `web/src/decode/protocol.ts` names. A read the worker hasn't fetched ahead goes to
//! its `tickwaveDecodeRead`, a synchronous range request or a local file's synchronous read,
//! and a failure there comes back as the call's error.

use crate::bytes::{Fetch, Held, KEEP_AT_LEAST, KEEP_AT_MOST};
use crate::persist::Persist;
use crate::session::list::Ask;
use crate::session::{BindWith, Key, Narrowed, Placed, Session, Shaped, Window};
use escapement_tickwave_decode::Notation;
use escapement_tickwave_decode::recipe::Registry;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_external::put;
use escapement_tickwave_present::decoding::{LIST_ITEMS_AT_MOST, SearchFor};
use escapement_tickwave_present::find::{self, Query};
use escapement_tickwave_view::Cache;
use escapement_tickwave_view::format::annotations::Pending;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_words::Language;
use js_sys::{Uint8Array, Uint8ClampedArray};
use serde::Deserialize;
use std::io;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// Bytes `from..to` of file `file`, read synchronously; none where they can't be for now, and
    /// the worker reads them ahead before it asks again.
    #[wasm_bindgen(catch, js_namespace = globalThis, js_name = tickwaveDecodeRead)]
    fn read(file: u32, from: f64, to: f64) -> Result<Option<Uint8Array>, JsValue>;
    /// A panic's message, before the module traps.
    #[wasm_bindgen(js_namespace = globalThis, js_name = tickwaveDecodePanicked)]
    fn panicked(message: &str);
    #[wasm_bindgen(js_namespace = performance)]
    fn now() -> f64;
}

/// A panic is a bug: the worker hears of it before the module traps, and answers every later
/// request with it.
#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|info| panicked(&info.to_string())));
}

/// A file the worker reads, by its number there.
struct Worker(u32);

impl Fetch for Worker {
    fn fetch(&self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let end = offset as f64 + len as f64;
        let got = read(self.0, offset as f64, end).map_err(|e| {
            let why = (e.as_string())
                .or_else(|| js_sys::Error::from(e).message().as_string())
                .unwrap_or_else(|| "a read failed".into());
            io::Error::other(why)
        })?;
        let not_yet = || io::Error::new(io::ErrorKind::WouldBlock, "these bytes are not here yet");
        Ok(got.ok_or_else(not_yet)?.to_vec())
    }
}

fn err(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

/// Has the module say its texts in the language whose file is `json`.
#[wasm_bindgen]
pub fn speak(json: &str) -> Result<(), JsError> {
    let language = Language::read(json).map_err(|why| JsError::new(&why))?;
    escapement_tickwave_words::speak(Some(language));
    Ok(())
}

/// A recording's bytes in the worker: those it fetched ahead, and its synchronous read for the
/// rest; and the blocks and index pages decoded from them, which its sessions share.
#[wasm_bindgen]
pub struct DecodeFile {
    held: Arc<Held>,
    cache: Cache,
}

#[wasm_bindgen]
impl DecodeFile {
    /// File `file` of the worker's, `size` bytes long, keeping at most `keep` bytes besides its
    /// decode record's (64 MiB where 0, and `KEEP_AT_LEAST` at least).
    #[wasm_bindgen(constructor)]
    pub fn new(file: u32, size: f64, keep: f64) -> DecodeFile {
        let keep = match keep as usize {
            0 => KEEP_AT_MOST,
            k => k.max(KEEP_AT_LEAST),
        };
        DecodeFile {
            held: Arc::new(Held::new(size as u64, Box::new(Worker(file)), keep)),
            cache: Cache::new(crate::session::CACHE),
        }
    }

    /// Holds `bytes` from `offset`.
    pub fn add(&self, offset: f64, bytes: Vec<u8>) {
        self.held.add(offset as u64, bytes);
    }

    /// Holds the whole file, as a server that ignores ranges sends it.
    pub fn whole(&self, bytes: Vec<u8>) {
        self.held.whole(bytes);
    }

    /// The ranges to fetch before a session binds over the file, as [offset, length, ...]: the
    /// rest of its footer where the tail held isn't all of it, else its decode record's head, and
    /// the block index pages of `channels`, the channels the session's tables read. Empty once
    /// it holds them.
    #[wasm_bindgen(js_name = openRanges)]
    pub fn open_ranges(&self, channels: Vec<String>) -> Result<Vec<f64>, JsError> {
        let ranges = crate::session::open_ranges(&self.held, &channels).map_err(err)?;
        Ok(ranges
            .iter()
            .flat_map(|&(o, l)| [o as f64, f64::from(l)])
            .collect())
    }

    /// The reads its synchronous read served: [count, bytes].
    pub fn fetched(&self) -> Vec<f64> {
        let (n, b) = self.held.fetched();
        vec![n as f64, b as f64]
    }

    /// About the bytes of the blocks and index pages its sessions decoded and hold.
    pub fn decoded(&self) -> f64 {
        self.cache.bytes() as f64
    }
}

/// `choices`, a JSON array of strings, ranked against `typed` as a filtered list does
/// (`present::rank`): `{order, matched}`, the places of those that match, best first, and the
/// places of each one's characters that matched.
#[wasm_bindgen]
pub fn rank(typed: &str, choices: &str) -> Result<String, JsError> {
    let choices: Vec<String> = serde_json::from_str(choices).map_err(err)?;
    let ranked = escapement_tickwave_present::rank(typed, &choices);
    let (order, matched): (Vec<usize>, Vec<Vec<u32>>) = ranked.into_iter().unzip();
    Ok(serde_json::json!({"order": order, "matched": matched}).to_string())
}

/// Whether `text`, a note's words or a channel's name, holds what `typed` spells
/// (`Query::matches`).
#[wasm_bindgen]
pub fn matches(typed: &str, text: &str) -> bool {
    Query::parse(typed).is_some_and(|query| query.matches(text))
}

/// The tick a find goes to where `typed` is a time with its unit, in a recording `length` ticks
/// long whose timebase is `num`/`den` (`find::typed_time`); undefined where it is text to look for.
#[wasm_bindgen(js_name = typedTime)]
pub fn typed_time(typed: &str, num: f64, den: f64, length: f64) -> Option<f64> {
    let timebase = Ratio::new(num as u64, den as u64)?;
    find::typed_time(typed, timebase, length as i64).map(|t| t as f64)
}

fn which(errors: bool) -> SearchFor {
    match errors {
        true => SearchFor::Errors,
        false => SearchFor::Find,
    }
}

/// `span`, a JSON `[start, end]` of ticks on the axis.
fn read_span(span: &str) -> Result<std::ops::Range<i64>, JsError> {
    let [a, b]: [f64; 2] = serde_json::from_str(span).map_err(err)?;
    Ok(a as i64..b as i64)
}

fn read_notation(values: &str) -> Result<Notation, JsError> {
    Ok(match values {
        "hex" => Notation::Hex,
        "decimal" => Notation::Decimal,
        "binary" => Notation::Binary,
        _ => return Err(err(format!("no way to write values is called {values}"))),
    })
}

/// `shape`, a JSON array of `{channel, by, keep}` (`Shaped`).
fn read_shape(shape: &str) -> Result<Vec<Shaped>, JsError> {
    serde_json::from_str(shape).map_err(|e| err(format!("the shape: {e}")))
}

/// An alias of a decoded item and its place in sidecar order, as the viewer's sidecar read gives
/// them.
#[derive(Deserialize)]
struct Waiting {
    place: usize,
    alias: Pending,
}

/// The decoders that a session's tables may name: those built in, and those added.
#[wasm_bindgen]
pub struct Decoders {
    registry: Registry,
}

#[wasm_bindgen]
impl Decoders {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Decoders {
        Decoders {
            registry: registry(),
        }
    }

    /// Adds the decoders of the WASM module that `bytes` hold, each in place of one of its name
    /// from an earlier module, or none where it isn't a module that decoders come in. Their names,
    /// as a JSON array.
    pub fn load(&mut self, bytes: &[u8]) -> Result<String, JsError> {
        let decoders = crate::external::load(bytes).map_err(err)?;
        let names: Vec<_> = (decoders.iter())
            .map(|e| e.definition().name.to_string())
            .collect();
        put(&mut self.registry, decoders);
        Ok(serde_json::json!(names).to_string())
    }
}

/// A recording's analyses bound in the worker (`Session`).
#[wasm_bindgen]
pub struct DecodeSession {
    s: Session,
}

#[wasm_bindgen]
impl DecodeSession {
    /// Binds `tables`, the sidecar's `[[decode]]` tables as JSON, with `aliases`, its aliases of
    /// decoded items and their places, over `file`: the record's density overviews as ladders
    /// where `ladders`, else their finest levels alone. `generators`, a JSON array, are the
    /// sidecar's generators' names, which an analysis a reader adds doesn't take. `shape` reads the
    /// recording with channels moved and trimmed, as `setShape` takes it. The tables may name any
    /// of `decoders`. `expected` are the errors a reader expects, as another session's `expected`
    /// gave them. Values are written as `setValues` takes it, and a list holds `list_at_most` items at
    /// most, or as many as it does where nobody says.
    pub fn bind(
        file: &DecodeFile,
        tables: &str,
        aliases: &str,
        ladders: bool,
        generators: &str,
        shape: &str,
        decoders: &Decoders,
        expected: &str,
        values: &str,
        list_at_most: Option<f64>,
    ) -> Result<DecodeSession, JsError> {
        let tables: Vec<escapement_tickwave_view::format::annotations::Analysis> =
            serde_json::from_str(tables).map_err(|e| err(format!("the tables: {e}")))?;
        let waiting: Vec<Waiting> =
            serde_json::from_str(aliases).map_err(|e| err(format!("the aliases: {e}")))?;
        let aliases = waiting.into_iter().map(|w| (w.place, w.alias)).collect();
        let generators: Vec<String> =
            serde_json::from_str(generators).map_err(|e| err(format!("the generators: {e}")))?;
        let with = BindWith {
            cache: file.cache.clone(),
            ladders,
            generators,
            shape: read_shape(shape)?,
            registry: decoders.registry.clone(),
            expected: serde_json::from_str(expected).map_err(err)?,
            values: read_notation(values)?,
            list_at_most: list_at_most.map_or(LIST_ITEMS_AT_MOST, |items| items as u64),
            ..BindWith::default()
        };
        let s = Session::bind_with(Arc::clone(&file.held), &tables, aliases, with).map_err(err)?;
        Ok(DecodeSession { s })
    }

    pub fn analyses(&self) -> String {
        self.s.analyses().to_string()
    }

    /// Reads the recording with the channels `shape` names moved by `by` ticks and trimmed to
    /// `keep`, `[from, to]` before the move or null for all of one, in place of the shape it had
    /// (`Session::set_shape`): a JSON array of `{channel, by, keep}`. A name the recording hasn't
    /// is refused, the decode left as it was.
    #[wasm_bindgen(js_name = setShape)]
    pub fn set_shape(&mut self, shape: &str) -> Result<(), JsError> {
        self.s.set_shape(read_shape(shape)?).map_err(err)
    }

    /// Has the tables name any of `decoders`, in place of those they could
    /// (`Session::set_registry`).
    #[wasm_bindgen(js_name = setDecoders)]
    pub fn set_decoders(&mut self, decoders: &Decoders) -> Result<(), JsError> {
        self.s.set_registry(decoders.registry.clone()).map_err(err)
    }

    /// How values are written that a decoder says no notation of: "hex", "decimal" or "binary"
    /// (`Session::write_values`).
    #[wasm_bindgen(js_name = setValues)]
    pub fn set_values(&mut self, values: &str) -> Result<(), JsError> {
        self.s.write_values(read_notation(values)?);
        Ok(())
    }

    /// The most items a list holds (`Session::set_list_at_most`).
    #[wasm_bindgen(js_name = setListAtMost)]
    pub fn set_list_at_most(&mut self, items: f64) {
        self.s.set_list_at_most(items as u64);
    }

    /// What stays decoded of the list of `analysis`, by its id, or of the longest, while `from..to` is in
    /// sight (`Session::list_keeps`).
    #[wasm_bindgen(js_name = listKeeps)]
    pub fn list_keeps(
        &self,
        analysis: Option<String>,
        from: f64,
        to: f64,
        columns: usize,
    ) -> String {
        let window = from.floor() as i64..to.ceil() as i64;
        (self.s.list_keeps(analysis.as_deref(), &window, columns)).to_string()
    }

    /// The name the page shows each channel under, a JSON object by recorded name
    /// (`Session::set_names`).
    #[wasm_bindgen(js_name = setNames)]
    pub fn set_names(&mut self, names: &str) -> Result<(), JsError> {
        let names = serde_json::from_str(names).map_err(|e| err(format!("the names: {e}")))?;
        self.s.set_names(names);
        Ok(())
    }

    pub fn progress(&self) -> String {
        self.s.progress().to_string()
    }

    /// Each decoder as a persistence view may be taken at what it decodes (`Running::laid`).
    pub fn laid(&self) -> String {
        serde_json::json!(self.s.running().laid()).to_string()
    }

    #[wasm_bindgen(js_name = recordLine)]
    pub fn record_line(&self) -> String {
        self.s.record_line_said().to_string()
    }

    pub fn aliases(&self) -> String {
        self.s.aliases().to_string()
    }

    #[wasm_bindgen(js_name = aliasesChanged)]
    pub fn aliases_changed(&mut self) -> String {
        self.s.aliases_changed().to_string()
    }

    pub fn tables(&self) -> String {
        serde_json::Value::from(self.s.tables()).to_string()
    }

    /// The bytes window `window` derives from that the file doesn't hold yet (`Session::plan`).
    pub fn plan(&self, window: &str) -> Result<String, JsError> {
        let w: Window = serde_json::from_str(window).map_err(err)?;
        Ok(self.s.plan(&w).map_err(err)?.to_string())
    }

    /// The bytes the aliases' derives read that the file doesn't hold yet (`Session::plan_cites`).
    #[wasm_bindgen(js_name = citePlan)]
    pub fn cite_plan(&self) -> Result<String, JsError> {
        Ok(self.s.plan_cites().map_err(err)?.to_string())
    }

    pub fn window(&mut self, window: &str) -> Result<(), JsError> {
        let w: Window = serde_json::from_str(window).map_err(err)?;
        self.s.window(&w).map_err(err)
    }

    /// Whether a chain is still deriving the window last asked for (`Session::deriving`).
    pub fn deriving(&self) -> bool {
        self.s.deriving()
    }

    pub fn answer(&mut self) -> String {
        self.s.answer().to_string()
    }

    /// `answer` for the analyses at the places `only` lists, a JSON array (`Session::answer_of`).
    #[wasm_bindgen(js_name = answerOf)]
    pub fn answer_of(&mut self, only: &str) -> Result<String, JsError> {
        let only: Vec<usize> = serde_json::from_str(only).map_err(err)?;
        Ok(self.s.answer_of(&only).to_string())
    }

    /// The analyses that no longer derive the window last asked for (`Session::taken`).
    pub fn taken(&self) -> String {
        self.s.taken().to_string()
    }

    /// Steps the host for at most `ms` milliseconds (`Session::step`).
    pub fn step(&mut self, ms: f64) -> Result<String, JsError> {
        let until = now() + ms;
        let mut more = || now() < until;
        Ok(self.s.step(&mut more).map_err(err)?.to_string())
    }

    pub fn select(&self, analysis: usize, key: &str) -> Result<String, JsError> {
        let key: Key = serde_json::from_str(key).map_err(err)?;
        Ok(self.s.select(analysis, key).to_string())
    }

    /// What happened over ticks [`start`, `end`), a note's on `channels` (`Session::note_moment`).
    #[wasm_bindgen(js_name = noteMoment)]
    pub fn note_moment(&self, start: f64, end: f64, channels: Vec<String>) -> String {
        let span = start as i64..end as i64;
        self.s.note_moment(span, &channels).to_string()
    }

    /// The item `citation` names (`Session::cite`), its window narrowed from `shown`, the
    /// window the view shows as `window` takes one, where given.
    pub fn cite(&self, citation: &str, shown: Option<String>) -> Result<String, JsError> {
        let shown: Option<Window> = match shown {
            Some(w) => Some(serde_json::from_str(&w).map_err(err)?),
            None => None,
        };
        Ok(self.s.cite(citation, shown.as_ref()).to_string())
    }

    /// The window in which analysis `analysis` draws its items about axis tick `at` apart
    /// (`Session::apart`), narrowed from `shown`, the window the view shows as `window` takes one.
    pub fn apart(&self, analysis: usize, at: f64, shown: &str) -> Result<String, JsError> {
        let shown: Window = serde_json::from_str(shown).map_err(err)?;
        Ok(self.s.apart(analysis, at as i64, &shown).to_string())
    }

    /// The nearest stretch past axis tick `at`, or before it where not `next`, where analysis
    /// `analysis`'s row of kind `kind` counts items (`Session::stretch`).
    pub fn stretch(&self, analysis: usize, kind: u16, at: f64, next: bool) -> String {
        self.s.stretch(analysis, kind, at as i64, next).to_string()
    }

    /// The items of analysis `analysis` that meet the window, those of kinds `hidden` left out
    /// (`Session::items`).
    pub fn items(&self, analysis: usize, hidden: &[u16]) -> String {
        serde_json::Value::from(self.s.items(analysis, hidden)).to_string()
    }

    /// Where alias `id` stands in this view, and whether its chain's settings differ from the
    /// recording's (`Session::alias_state`).
    #[wasm_bindgen(js_name = aliasState)]
    pub fn alias_state(&self, id: &str) -> String {
        self.s.alias_state(id).to_string()
    }

    /// Resolves a citation a page cites directly as an alias, drawn nowhere (`Session::watch`).
    /// Whether it was new.
    pub fn watch(&mut self, citation: &str) -> bool {
        self.s.watch(citation)
    }

    /// Takes the settings `text`'s `[[decode]]` tables give (`Session::set_recipe`).
    #[wasm_bindgen(js_name = setRecipe)]
    pub fn set_recipe(&mut self, text: &str) -> Result<(), JsError> {
        self.s.set_recipe(text).map_err(err)
    }

    /// The chain alias `id` cites on the recording's settings, or back on the reader's
    /// (`Session::use_recording`).
    #[wasm_bindgen(js_name = useRecording)]
    pub fn use_recording(&mut self, id: &str, on: bool) -> Result<(), JsError> {
        self.s.use_recording(id, on).map_err(err)
    }

    /// Every analysis on the recording's settings and as its tables bound them, or back on the
    /// reader's (`Session::use_recording_all`).
    #[wasm_bindgen(js_name = useRecordingAll)]
    pub fn use_recording_all(&mut self, on: bool) -> Result<(), JsError> {
        self.s.use_recording_all(on).map_err(err)
    }

    /// The bytes decoding what a list `asks` for reads that the file doesn't hold yet
    /// (`Session::list_plan`).
    #[wasm_bindgen(js_name = listPlan)]
    pub fn list_plan(&self, asks: &str) -> Result<String, JsError> {
        let ask: Ask = serde_json::from_str(asks).map_err(err)?;
        Ok(self.s.list_plan(&ask).map_err(err)?.to_string())
    }

    /// Has the list as it `asks`, or with none lets it go (`Session::list_on`). Whether that
    /// changed anything.
    #[wasm_bindgen(js_name = listOn)]
    pub fn list_on(&mut self, asks: Option<String>) -> Result<bool, JsError> {
        let ask = asks.map(|asks| serde_json::from_str::<Ask>(&asks));
        let ask = ask.transpose().map_err(err)?;
        self.s.list_on(ask.as_ref()).map_err(err)
    }

    /// Where the list stands (`Session::listing`).
    pub fn listing(&self) -> String {
        self.s.listing().to_string()
    }

    /// How many rows it has before each edge of `columns` of the recording (`Session::list_counts`).
    #[wasm_bindgen(js_name = listCounts)]
    pub fn list_counts(&self, columns: usize) -> Vec<f64> {
        self.s.list_counts(columns)
    }

    /// Rows `from..to` of the part numbered `n` of the list, and the row of `item`, a key or null
    /// (`Session::list`).
    pub fn list(&self, n: f64, from: usize, to: usize, item: &str) -> Result<String, JsError> {
        let item: Option<Key> = serde_json::from_str(item).map_err(err)?;
        Ok(self.s.list(n as u64, from..to, item).to_string())
    }

    /// Where each row of that part starts and ends (`Session::list_spans`).
    #[wasm_bindgen(js_name = listSpans)]
    pub fn list_spans(&self, n: f64, columns: usize) -> Vec<f64> {
        self.s.list_spans(n as u64, columns)
    }

    /// Rows `from..to` of its text, each line as rows of `columns` characters at most, or 0 for a row
    /// a line (`Session::text`).
    pub fn text(&self, n: f64, from: usize, to: usize, columns: usize) -> String {
        self.s.text(n as u64, from..to, columns).to_string()
    }

    /// Reads all rows of the list through (`Session::read_all`).
    #[wasm_bindgen(js_name = readAll)]
    pub fn read_all(&mut self) {
        self.s.read_all();
    }

    /// Reads no further (`Session::drop_all`).
    #[wasm_bindgen(js_name = dropAll)]
    pub fn drop_all(&mut self) {
        self.s.drop_all();
    }

    /// The rows read since the last call (`Session::take_all`).
    #[wasm_bindgen(js_name = takeAll)]
    pub fn take_all(&mut self) -> String {
        self.s.take_all().to_string()
    }

    /// Finds what `typed` spells among the items of analysis `analysis`, by its id, or of every one,
    /// over `span`, `[start, end]` on the axis, or the whole capture; `notes` is where each note
    /// that it matches starts and ends, one after another (`matches`, `Session::find`). Whether it
    /// looks for anything.
    pub fn find(
        &mut self,
        analysis: Option<String>,
        span: Option<String>,
        typed: &str,
        notes: Vec<f64>,
    ) -> Result<bool, JsError> {
        let span = span.as_deref().map(read_span).transpose()?;
        let notes = notes.as_chunks::<2>().0.iter();
        let notes = notes.map(|&[from, to]| (from as i64, to as i64)).collect();
        Ok(self.s.find(analysis.as_deref(), span, typed, notes))
    }

    /// Finds every error of the capture (`Session::find_errors`).
    #[wasm_bindgen(js_name = findErrors)]
    pub fn find_errors(&mut self) {
        self.s.find_errors();
    }

    /// A reader `expects` the errors of group `of`, as `found` gives one, or does no longer
    /// (`Session::expect`).
    pub fn expect(&mut self, of: &str, expects: bool) -> Result<(), JsError> {
        self.s
            .expect(serde_json::from_str(of).map_err(err)?, expects);
        Ok(())
    }

    /// A reader expects `named`, as `expected` gives them, and no others (`Session::expect_only`).
    #[wasm_bindgen(js_name = expectOnly)]
    pub fn expect_only(&mut self, named: &str) -> Result<(), JsError> {
        self.s
            .expect_only(serde_json::from_str(named).map_err(err)?);
        Ok(())
    }

    /// The errors a reader expects, for `bind` (`Session::expected`).
    pub fn expected(&self) -> String {
        self.s.expected().to_string()
    }

    /// Whether a search waits for the bytes its next piece reads (`Session::search_waits`).
    #[wasm_bindgen(js_name = searchWaits)]
    pub fn search_waits(&self) -> bool {
        self.s.search_waits()
    }

    /// The bytes that piece reads that the file doesn't hold yet, and what `search_on` takes
    /// (`Session::search_plan`).
    #[wasm_bindgen(js_name = searchPlan)]
    pub fn search_plan(&self) -> Result<String, JsError> {
        Ok(self.s.search_plan().map_err(err)?.to_string())
    }

    /// The search numbered `search` reads its piece of analysis `analysis`'s chain that ends at
    /// `to` on the axis, now fetched (`Session::search_on`).
    #[wasm_bindgen(js_name = searchOn)]
    pub fn search_on(&mut self, search: f64, analysis: usize, to: f64) {
        self.s.search_on(search as u64, analysis, to as i64);
    }

    /// Where the find stands, or with `errors` the search for those (`Session::search`).
    pub fn search(&self, errors: bool) -> String {
        self.s.search(which(errors)).to_string()
    }

    /// Where each error of analysis `analysis` starts (`Session::error_ticks`).
    #[wasm_bindgen(js_name = errorTicks)]
    pub fn error_ticks(&self, analysis: usize) -> Vec<f64> {
        self.s.error_ticks(analysis)
    }

    /// Rows `from..to` of what it has found, as `narrowed` leaves them, and the row of `item`, a
    /// key, with the place of its `analysis` where several may have it, or null (`Session::found`).
    pub fn found(
        &self,
        errors: bool,
        narrowed: &str,
        from: usize,
        to: usize,
        item: &str,
    ) -> Result<String, JsError> {
        let narrowed: Narrowed = serde_json::from_str(narrowed).map_err(err)?;
        let item: Option<Placed> = serde_json::from_str(item).map_err(err)?;
        let page = self.s.found(which(errors), narrowed, from..to, item);
        Ok(page.to_string())
    }

    /// Where each of those rows starts, and where each ends (`Session::found_spans`).
    #[wasm_bindgen(js_name = foundSpans)]
    pub fn found_spans(&self, errors: bool, narrowed: &str) -> Result<Vec<f64>, JsError> {
        let narrowed: Narrowed = serde_json::from_str(narrowed).map_err(err)?;
        Ok(self.s.found_spans(which(errors), &narrowed))
    }

    /// The entries of the view's foot (`Session::foot`).
    pub fn foot(&mut self, notes: usize, may_write: bool) -> String {
        self.s.foot(notes, may_write).to_string()
    }
    /// Makes a reader's change; false where its analysis is no longer held (`Session::change`).
    pub fn change(&mut self, change: &str) -> Result<bool, JsError> {
        let change = serde_json::from_str(change).map_err(err)?;
        self.s.change(&change).map_err(err)
    }
}

/// A persistence view's fold over a recording the worker holds (`persist::Persist`).
#[wasm_bindgen]
pub struct PersistSession {
    p: Persist,
}

#[wasm_bindgen]
impl PersistSession {
    /// `table` as the sidecar's answer's `persistences` gives it, folded over `file` into `grid`
    /// and shaded in `colours`, each trace's `{rgb, dash}` on the page's face, each a JSON.
    #[wasm_bindgen(constructor)]
    pub fn new(
        file: &DecodeFile,
        table: &str,
        grid: &str,
        colours: &str,
    ) -> Result<PersistSession, JsError> {
        let held = Arc::clone(&file.held);
        let p = Persist::new(held, file.cache.clone(), table, grid, colours).map_err(err)?;
        Ok(PersistSession { p })
    }

    /// What the page resolved (`Persist::give`), as JSON.
    pub fn give(&mut self, given: &str) -> Result<(), JsError> {
        self.p.give(given).map_err(err)
    }

    /// Takes what the view's decode session has walked since the last call, starting its walk on
    /// the first (`Persist::feed`).
    pub fn feed(&mut self, decode: &mut DecodeSession) -> Result<(), JsError> {
        self.p.feed(&mut decode.s);
        Ok(())
    }

    /// The bytes the fold's next stretch reads that the file doesn't hold yet, as [offset,
    /// length, ...] (`Persist::plan`); empty once there are none to fetch.
    pub fn plan(&mut self) -> Result<Vec<f64>, JsError> {
        let planned = self.p.plan().map_err(err)?;
        let ranges = planned["ranges"].as_array().cloned().unwrap_or_default();
        Ok(ranges
            .iter()
            .filter_map(|r| Some([r[0].as_f64()?, r[1].as_f64()?]))
            .flatten()
            .collect())
    }

    /// Folds for at most `ms` milliseconds; where it stands, as JSON (`Persist::step`).
    pub fn step(&mut self, ms: f64) -> Result<String, JsError> {
        let until = now() + ms;
        let mut more = || now() < until;
        Ok(self.p.step(&mut more).map_err(err)?.to_string())
    }

    /// The shaded raster, RGBA, the grid's columns wide and to the foot of its lowest row high,
    /// for `createImageBitmap`.
    pub fn image(&self) -> Uint8ClampedArray {
        Uint8ClampedArray::from(&self.p.image()[..])
    }

    /// The traces' looks on another face, the counts shaded again with no refold.
    #[wasm_bindgen(js_name = setColours)]
    pub fn set_colours(&mut self, colours: &str) -> Result<(), JsError> {
        self.p.set_looks(colours).map_err(err)
    }

    /// Each trace's count at device pixel (`x`, `y`) of the grid, as JSON (`Persist::count_at`).
    #[wasm_bindgen(js_name = countAt)]
    pub fn count_at(&self, x: u32, y: u32) -> String {
        self.p.count_at(x, y).to_string()
    }
}
