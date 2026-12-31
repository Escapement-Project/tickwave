//! The persistence views of a recording as its reader has them (`present::persistence`), for the
//! Open page: what it asks of them, how they then stand, and the tables Save writes, as JSON.

use std::collections::HashMap;

use escapement_tickwave_format::annotations::hand_keys;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_present::persistence::{
    Anchor, By, Filed, Holds, Usual, View, Views, renamed, written,
};
use escapement_tickwave_view::format::annotations::persistence::Persistence;
use escapement_tickwave_words::in_english;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use super::js;

type Ticks = (i64, i64);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Renamed {
    tables: Vec<Persistence>,
    left_out: usize,
}

/// The persistence views `tables` for a recording that has only some of theirs' channels and
/// decoders: `channels` its names by theirs, and `decoders` the ids. And how many it can't have.
#[wasm_bindgen(js_name = "renamedPersistences")]
pub fn renamed_persistences(
    tables: &str,
    channels: &str,
    decoders: &str,
) -> Result<String, JsError> {
    let all: Vec<Persistence> = serde_json::from_str(tables).map_err(js)?;
    let channels: HashMap<String, String> = serde_json::from_str(channels).map_err(js)?;
    let decoders: Vec<String> = serde_json::from_str(decoders).map_err(js)?;
    let channel = |name: &str| channels.get(name).cloned();
    let decoder = |id: &str| decoders.iter().any(|d| d == id);
    let tables: Vec<Persistence> = (all.iter())
        .filter_map(|table| renamed(table, channel, decoder))
        .collect();
    let left_out = all.len() - tables.len();
    serde_json::to_string(&Renamed { tables, left_out }).map_err(js)
}

/// A call of `Views`, but for `Holds`, which says what the recording holds from now on.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Ask {
    Holds(Holds),
    Read(Vec<Persistence>),
    Saved(Vec<Persistence>),
    Resume(Vec<Persistence>, Vec<Persistence>),
    /// As the file has them, but for those only opened.
    Discard,
    /// Nothing but how they stand.
    Stand,
    Show(Option<String>),
    Lay(Anchor, Option<Ticks>),
    TakeAway,
    /// A change's views before it, and the ids of those it left.
    PutBack(Vec<View>, Vec<String>),
    TakeAt(Anchor),
    WithRow(String),
    WithoutRow(Vec<usize>),
    Measured(Usual),
    Look(Ticks),
    LookAt(Option<Ticks>),
}

/// A view as the page's Undo keeps it, `Kept` in web/src/elements/laying.ts.
#[derive(Serialize)]
struct Kept<'a> {
    name: String,
    changed: bool,
    view: &'a View,
}

#[derive(Serialize)]
struct Stood<'a> {
    table: &'a Persistence,
    name: String,
    waits: bool,
    unmeasured: bool,
    home: Ticks,
    reach: Ticks,
}

/// How the views stand, which `Stand` in web/src/elements/laying.ts describes.
#[derive(Serialize)]
struct Stand<'a> {
    did: bool,
    views: Vec<Stood<'a>>,
    shown: Option<&'a str>,
    latest: Option<&'a str>,
    first: Option<Anchor>,
    besides: Option<String>,
    wires: Vec<&'a str>,
    kinds: Vec<Anchor>,
    unsaved: bool,
}

#[wasm_bindgen]
#[derive(Default)]
pub struct Persistences {
    views: Views,
    holds: Holds,
}

#[wasm_bindgen]
impl Persistences {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Does what `asked` says, one of `Ask`, and says how the views then stand.
    pub fn ask(&mut self, asked: &str) -> Result<String, JsError> {
        let did = self.act(serde_json::from_str(asked).map_err(js)?);
        serde_json::to_string(&self.stand(did)).map_err(js)
    }

    /// The views, each to be kept for `Ask::PutBack`.
    pub fn kept(&self) -> Result<String, JsError> {
        let Self { views, holds } = self;
        let kept = views.list().iter().map(|view| Kept {
            name: holds.named(&view.table, By::Shown),
            changed: views.changed(view),
            view,
        });
        serde_json::to_string(&kept.collect::<Vec<_>>()).map_err(js)
    }

    pub fn rows(&self, at: &str) -> Result<Vec<String>, JsError> {
        Ok(self.holds.rows(&serde_json::from_str(at).map_err(js)?))
    }

    /// With each channel's `whole` name, or as it shows.
    pub fn every(&self, at: &str, whole: bool) -> Result<String, JsError> {
        let by = if whole { By::Whole } else { By::Shown };
        let at = serde_json::from_str(at).map_err(js)?;
        Ok(self.holds.every(&at, by))
    }

    /// What the view that shows is, for a picture or a print, where nothing can be pressed; in English
    /// for a file.
    pub fn said(&self, english: bool) -> Option<String> {
        let table = &self.views.shown()?.table;
        Some(match english {
            true => in_english(|| self.holds.said(table, By::Shown)),
            false => self.holds.said(table, By::Shown),
        })
    }

    pub fn many(&self, at: &str, n: f64) -> Result<String, JsError> {
        let at = serde_json::from_str(at).map_err(js)?;
        Ok(self.holds.many(&at, n as u64, By::Shown))
    }

    /// What is usual of `spans`, the first occurrences' starts and lengths, in a recording `length`
    /// ticks long.
    pub fn usual(&self, spans: &str, length: f64) -> Result<String, JsError> {
        let spans: Vec<Ticks> = serde_json::from_str(spans).map_err(js)?;
        serde_json::to_string(&Usual::of(&spans, length as i64)).map_err(js)
    }

    /// The tables that leave `hand`, the recording's own sidecar file, with the views as they are,
    /// for `editAnnotations`' `persistence`: none where nothing changes. `num / den` is the
    /// recording's timebase. Throws where the file can't be left whole.
    pub fn written(&self, hand: &str, num: f64, den: f64) -> Result<Option<String>, JsError> {
        let timebase =
            Ratio::new(num as u64, den as u64).ok_or_else(|| js("a timebase of nothing"))?;
        let filed = Filed::of(
            &hand_keys(hand).unwrap_or_default(),
            self.views.filed().to_vec(),
        );
        let tables = written(&self.views.written(), &filed, timebase).map_err(js)?;
        (tables.map(|t| serde_json::to_string(&t).map_err(js))).transpose()
    }
}

impl Persistences {
    /// Whether it could be done.
    fn act(&mut self, asked: Ask) -> bool {
        let Self { views, holds } = self;
        match asked {
            Ask::Holds(now) => *holds = now,
            Ask::Read(filed) => views.read(filed),
            Ask::Saved(filed) => views.saved(filed),
            Ask::Resume(then, mine) => views.resume(then, mine),
            Ask::Discard => {
                let filed = views.filed().to_vec();
                views.resume(filed.clone(), filed);
            }
            Ask::Stand => {}
            Ask::Show(id) => return views.show(id.as_deref()),
            Ask::Lay(at, within) => return views.lay(holds, &at, within),
            Ask::TakeAway => return views.take_away(),
            Ask::PutBack(then, left) => views.put_back(then, &left),
            Ask::TakeAt(at) => views.take_at(holds, &at),
            Ask::WithRow(channel) => views.change(|t| holds.with_row(t, &channel)),
            Ask::WithoutRow(gone) => views.change(|t| holds.without_row(t, &gone)),
            Ask::Measured(usual) => views.measured(usual),
            Ask::Look(around) => views.look(around),
            Ask::LookAt(within) => views.look_at(within),
        }
        true
    }

    fn stand(&self, did: bool) -> Stand<'_> {
        let Self { views, holds } = self;
        let stood = views.list().iter().map(|v| Stood {
            table: &v.table,
            name: holds.named(&v.table, By::Shown),
            waits: v.waits(),
            unmeasured: v.unmeasured(),
            home: v.home(),
            reach: v.reach(),
        });
        Stand {
            did,
            views: stood.collect(),
            shown: views.shown().map(|v| v.table.id.as_str()),
            latest: views.latest().map(|v| v.table.id.as_str()),
            first: holds.first(),
            besides: (views.shown()).and_then(|v| holds.besides(&v.table, By::Shown)),
            wires: holds.wires().map(|w| w.name.as_str()).collect(),
            kinds: holds.kinds(),
            unsaved: views.unsaved(),
        }
    }
}
