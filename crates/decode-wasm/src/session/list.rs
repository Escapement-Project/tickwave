//! The list that a page's shelf has of one analysis's items, or of its text. It has all of its rows
//! where they are few enough to decode at once, else a part of them, those around the ones in sight
//! (`Running::rows_next`), and from the counts how many there are and about when each is.
//!
//! Each part has a number. The page names it with what it asks of the rows, so that an answer is
//! never of others than it has.

use super::{Key, STRETCH_ROWS, Session, joined, row_json, spans};
use escapement_tickwave_decode::{Item, KindId, Schema, Store};
use escapement_tickwave_present::decoding::{Had, Listing, NO_SUCH_ANALYSIS, rows_in};
use escapement_tickwave_present::find::RowsOf;
use escapement_tickwave_present::{Index, Line, Lines, Row, Shown, wrapped};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::cell::OnceCell;
use std::ops::Range;

/// What a list is of, and where in it the reader is.
#[derive(Clone, Debug, Deserialize)]
pub struct Ask {
    pub analysis: usize,
    pub shows: Shows,
    /// All that it is kept to, on the axis.
    pub of: (i64, i64),
    pub near: Near,
    /// How many rows are in sight, and of text how many bytes.
    pub seen: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shows {
    /// The items of every kind but these.
    But(Vec<u16>),
    /// The lines of this kind's text.
    Text(u16),
}

/// What is the first in sight.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Near {
    /// The row with so many before it, by the counts.
    Row(u64),
    /// The first from this tick of the axis on.
    Time(i64),
}

/// The rows a list has, or is to have once they are decoded.
pub(super) struct Part {
    n: u64,
    rows: RowsOf,
    hidden: Vec<KindId>,
    /// It is of lines of text.
    lines: bool,
    of: Range<i64>,
    at: Range<i64>,
    /// It has all rows of the list.
    whole: bool,
    /// The numbers of the rows in sight as it was last asked for.
    sight: Range<u64>,
    pub index: Index,
    /// What the small traces reach over: a list's every part has its first one's.
    stretch: OnceCell<[i64; 2]>,
}

/// All of a list's rows, being read for a file of them. It writes every one as it began to: a change of
/// how values are written leaves it.
pub(super) struct Whole {
    lane: usize,
    schema: Schema,
    hidden: Vec<KindId>,
    kinds: bool,
    lines: Option<Lines<'static>>,
}

impl Part {
    pub fn lane(&self) -> usize {
        self.rows.lane
    }

    /// Whether its rows say what kind each is.
    fn kinds(&self) -> bool {
        self.rows.kinds.len() > 1
    }
}

impl Session {
    /// The rows that `ask` asks for, and whether the part there is, or is being decoded, will do.
    fn part_asked(&self, ask: &Ask) -> Result<(Part, bool), String> {
        let (r, lane) = (&self.running, ask.analysis);
        let schema = &r.lanes.get(lane).ok_or(NO_SUCH_ANALYSIS)?.schema;
        let mut rows = RowsOf::every(lane, schema.kinds.len());
        let (hidden, lines) = match &ask.shows {
            Shows::But(hidden) => (hidden.iter().map(|&k| KindId(k)).collect(), false),
            Shows::Text(kind) => {
                rows.kinds.retain(|k| k.0 == *kind);
                (vec![], true)
            }
        };
        rows.kinds.retain(|k| !hidden.contains(k));
        let of = ask.of.0..ask.of.1;
        let whole = r.rows_whole(&rows, &of);
        let mut part = Part {
            n: 0,
            sight: self.in_sight(&rows, &of, ask),
            rows,
            hidden,
            lines,
            at: of.clone(),
            of,
            whole,
            index: Index::default(),
            stretch: OnceCell::new(),
        };
        let had = self.listed.as_ref().filter(|had| {
            let is = |p: &Part| (p.whole, p.lines, p.lane());
            r.listed().is_some() && is(had) == is(&part)
        });
        let serves = if whole {
            // A chain decoded whole has the rows of every kind.
            had.is_some_and(|had| had.at == part.at && (had.rows == part.rows || !r.list_sifts()))
        } else {
            let had = had.filter(|had| had.rows == part.rows);
            let next = self.part_next(&part, had);
            part.at = (next.clone().or_else(|| Some(had?.at.clone()))).unwrap_or(part.at);
            next.is_none()
        };
        Ok((part, serves))
    }

    /// What a long list is to have the rows of next, where the part it `had` won't do for those in
    /// sight of `part`.
    fn part_next(&self, part: &Part, had: Option<&Part>) -> Option<Range<i64>> {
        let r = &self.running;
        let shown = |at: i64| self.behind.as_ref().is_some_and(|p| p.at.contains(&at));
        let place = |n: u64| r.row_place(&part.rows, &part.of, n).start;
        let had = had.map(|had| {
            let ready = r.listed() == Some(Listing::Listed) && had.index.current();
            let last = part.sight.end.saturating_sub(1).max(part.sight.start);
            Had {
                at: &had.at,
                ready,
                away: !ready && !(shown(place(part.sight.start)) && shown(place(last))),
            }
        });
        r.rows_next(&part.rows, &part.of, (&part.sight, part.lines), had)
    }

    /// The numbers of the rows in sight.
    fn in_sight(&self, rows: &RowsOf, of: &Range<i64>, ask: &Ask) -> Range<u64> {
        let r = &self.running;
        let first = match ask.near {
            Near::Row(n) => n,
            Near::Time(at) => r.rows_before(rows, of, at),
        };
        let first = first.min(r.rows_held(rows, of).saturating_sub(ask.seen));
        first..first + ask.seen
    }

    /// Has a list hold so many items at most from now on. One that may hold too many then is let go, and
    /// the page asks for it again.
    pub fn set_list_at_most(&mut self, items: u64) {
        self.with.list_at_most = items;
        self.running.set_list_at_most(items);
        if self.running.listed().is_none() {
            (self.listed, self.behind) = (None, None);
        }
    }

    /// What stays decoded of the list of the analysis `id` while `window` is in sight, or without one of
    /// that with the most rows: `{analysis, all, rows, at, columns}`, as `Keeps` has them. Null with no
    /// analysis to list.
    pub fn list_keeps(&self, id: Option<&str>, window: &Range<i64>, columns: usize) -> Json {
        let r = &self.running;
        let longest = || (0..r.lanes.len()).max_by_key(|&k| r.list_keeps(k, window, 0).all);
        let Some(k) = id.and_then(|id| self.place(id)).or_else(longest) else {
            return Json::Null;
        };
        let keeps = r.list_keeps(k, window, columns);
        json!({
            "analysis": k,
            "all": keeps.all,
            "rows": keeps.rows,
            "at": [keeps.at.start, keeps.at.end],
            "columns": keeps.columns,
        })
    }

    /// The bytes decoding what `ask` asks for reads that the file doesn't hold yet, as `plan` gives
    /// a window's. What keeps its rows alone reads them as a search does (`search_plan`).
    pub fn list_plan(&self, ask: &Ask) -> Result<Json, String> {
        self.to_fetch(|| {
            let (part, serves) = self.part_asked(ask)?;
            match part.whole && !serves {
                true => self.running.plan_list(part.lane(), &part.at),
                false => Ok(vec![]),
            }
        })
    }

    /// Has the list as `ask` says, in place of the one there was, or with none lets it go. Whether
    /// that changed what is decoded, or what of it are its rows.
    pub fn list_on(&mut self, ask: Option<&Ask>) -> Result<bool, String> {
        let Some(ask) = ask else {
            self.running.drop_list();
            (self.listed, self.behind) = (None, None);
            return Ok(true);
        };
        let (mut part, serves) = self.part_asked(ask)?;
        self.parts += 1;
        part.n = self.parts;
        if serves && let Some(had) = self.listed.as_mut() {
            (had.of, had.sight) = (part.of, part.sight);
            if had.rows == part.rows {
                return Ok(false);
            }
            (had.n, had.rows, had.hidden) = (part.n, part.rows, part.hidden);
            had.stretch = OnceCell::new();
            return Ok(true);
        }
        let there = self.running.listed() == Some(Listing::Listed);
        let was = self.listed.take();
        if let Some(was) = was.as_ref().filter(|was| was.rows == part.rows) {
            part.stretch = was.stretch.clone();
        }
        let rows = (part.rows.clone(), (!part.whole).then(|| part.of.clone()));
        (self.running).list_rows(rows, part.at.clone())?;
        // The decode keeps one that was there until this one is.
        if there {
            self.behind = was.filter(|was| was.index.read());
        }
        self.listed = Some(part);
        Ok(true)
    }

    /// Reads on in the part that is decoded, `budget` ids at most, and lets the one before it go
    /// once it is read.
    pub(super) fn read_list(&mut self, budget: usize) {
        let r = &self.running;
        // One with few rows reaches further than it was asked to.
        if let (Some(part), Some(at)) = (&mut self.listed, r.list_reaches())
            && part.at != *at
        {
            part.at = at.clone();
        }
        if let Some(part) = &mut self.listed
            && let (Some(lane), Some(store)) =
                (r.lanes.get(part.lane()), r.listed_store(part.lane()))
        {
            (part.index).step(store, &lane.schema, lane.reads.is_some(), budget);
            if self.behind.is_some() && r.listed() == Some(Listing::Listed) && part.index.current()
            {
                self.behind = None;
                self.running.drop_behind();
            }
        }
    }

    /// Whether the part's rows are still to be read once they are all decoded.
    pub(super) fn list_reads(&self) -> bool {
        self.running.listed() == Some(Listing::Listed)
            && self.listed.as_ref().is_some_and(|p| !p.index.current())
    }

    /// Where the list stands: `{n, state, done, whole, more, at, total, first, end, exact, apart}`. `n` is the
    /// number of the part it has, or is to have once its `state` is "listed", and `done` the share
    /// decoded of it before. `more` says that it would have more rows around those in sight once it is
    /// asked for them again. The part has the rows that start in the stretch `at` of the axis. By the
    /// counts the list has `total` rows in all, and `first` and `end` say how
    /// many of those come before the part's first and before what follows its last; `exact` where
    /// that is so to the row. `apart` says whether it is its rows alone that are counted, not other
    /// kinds' beside them, nor the bytes of its text. Null where there is no list.
    pub fn listing(&self) -> Json {
        let r = &self.running;
        let (Some(part), Some(state)) = (&self.listed, r.listed()) else {
            return Json::Null;
        };
        let read = part.index.current();
        let (state, done) = match state {
            Listing::Waiting => ("waiting", None),
            Listing::TooMany(_) => ("too many", None),
            Listing::Decoding(d) => ("decoding", Some(d)),
            Listing::Listed if !read => ("decoding", Some(1.0)),
            Listing::Listed => ("listed", None),
        };
        let at = match state {
            "listed" => self.there(part).map_or(part.at.clone(), |(_, at)| at),
            _ => part.at.clone(),
        };
        let (total, before) = (r.rows_held(&part.rows, &part.of), |at: i64| {
            r.rows_before(&part.rows, &part.of, at)
        });
        let all = part.of == (0..r.recording.length());
        json!({
            "n": part.n,
            "state": state,
            "done": done,
            "whole": part.whole,
            "more": state == "listed" && !part.whole && self.part_next(part, Some(part)).is_some(),
            "at": [at.start, at.end],
            "total": total,
            "first": before(at.start),
            "end": if at.end >= part.of.end { total } else { before(at.end) },
            "exact": all && !part.lines && r.rows_exact(&part.rows),
            "apart": !part.lines && r.rows_apart(&part.rows),
        })
    }

    /// By the counts, how many of the list's rows come before each edge of so many equal `columns`
    /// of the recording: one more than there are columns, and the last is all of them.
    pub fn list_counts(&self, columns: usize) -> Vec<f64> {
        let r = &self.running;
        let Some(part) = &self.listed else {
            return vec![];
        };
        let (long, n) = (i128::from(r.recording.length()), columns.max(1) as i128);
        let before = |k| r.rows_before(&part.rows, &part.of, (long * k / n) as i64);
        let all = r.rows_held(&part.rows, &part.of);
        (0..n)
            .map(before)
            .chain([all])
            .map(|count| count as f64)
            .collect()
    }

    /// The part numbered `n`, once its rows are there, and the items they are of.
    fn part(&self, n: u64) -> Option<(&Part, &Store)> {
        let r = &self.running;
        let there = r.listed() == Some(Listing::Listed);
        let listed = (self.listed.as_ref()).filter(|p| p.n == n && there && p.index.current());
        let behind = self.behind.as_ref().filter(|p| p.n == n);
        match (listed, behind) {
            (Some(p), _) => Some((p, r.listed_store(p.lane())?)),
            (None, Some(p)) => Some((p, r.behind_store(p.lane())?)),
            _ => None,
        }
    }

    /// Which of the rows decoded for `part` it has, and the span they are all of (`rows_in`).
    fn there(&self, part: &Part) -> Option<(Range<usize>, Range<i64>)> {
        let map = &self.running.lanes[part.lane()].map;
        let axis = |t| map.axis_saturating(t);
        let lines = self.lines_of(part);
        let shown = part.index.shown(&part.hidden, false);
        let len = if part.lines { lines.len() } else { shown.len() };
        if part.whole {
            return Some((0..len, part.at.clone()));
        }
        let store = match self.running.listed_store(part.lane()) {
            Some(store) if self.listed.as_ref().is_some_and(|p| p.n == part.n) => store,
            _ => self.running.behind_store(part.lane())?,
        };
        let item = |k: usize| store.items().get(shown.rows(k..k + 1).first()?);
        rows_in(
            (part.at.clone(), &part.of),
            len,
            (part.lines, true),
            |k| match part.lines {
                true => axis(lines[k].start),
                false => item(k).map_or(i64::MAX, |item| axis(item.start)),
            },
            |k| !part.lines && item(k).is_none_or(|item| item.status.is_none()),
        )
    }

    fn lines_of<'a>(&self, part: &'a Part) -> &'a [Line] {
        match part.rows.kinds.first() {
            Some(&kind) if part.lines => part.index.lines(kind),
            _ => &[],
        }
    }

    /// The items the part numbered `n` has rows of, and the store they are in.
    fn items_of(&self, n: u64) -> Option<(&Part, Shown<'_>, &Store)> {
        let (part, store) = self.part(n).filter(|(p, _)| !p.lines)?;
        let shown = part.index.shown(&part.hidden, false);
        Some((part, shown.part(self.there(part)?.0), store))
    }

    /// Rows `rows` of the part numbered `n`, and the row of `item` where it has one; null where the
    /// list has no such part, or no more.
    pub fn list(&self, n: u64, rows: Range<usize>, item: Option<Key>) -> Json {
        let Some((part, shown, store)) = self.items_of(n) else {
            return Json::Null;
        };
        let lane = &self.running.lanes[part.lane()];
        let (items, tb) = (store.items(), self.running.recording.timebase());
        let row = |item: &Item| {
            let (schema, labels, map) = (&lane.schema, &lane.labels, &lane.map);
            Row::of(schema, labels, items, item, map, tb, part.kinds())
        };
        let out = shown.rows(rows).into_iter().filter_map(|id| {
            let item = items.get(&id)?;
            Some(row_json(id, &row(item), &lane.map, item.start, item.end))
        });
        let out = Json::Array(out.collect());
        let stretch = part.stretch.get_or_init(|| {
            let first = shown.rows(0..STRETCH_ROWS).into_iter();
            let ends = first.map(|id| items.get(&id).and_then(|i| Some((i.start, i.end?))));
            self.stretch_of(lane, ends)
        });
        let page = json!({
            "row": item.and_then(|k| shown.row(k.id())),
            "header": Row::header(part.kinds()),
            "stretch": stretch,
        });
        joined(page, [("rows", out)])
    }

    /// Where each row of the part numbered `n` starts on the axis and where each ends, as
    /// `found_spans` gives them; of text, whose lines take rows of `columns` characters at most (0: a
    /// row a line), where the line of each does.
    pub fn list_spans(&self, n: u64, columns: usize) -> Vec<f64> {
        let Some((part, store)) = self.part(n) else {
            return vec![];
        };
        let map = &self.running.lanes[part.lane()].map;
        let axis = |t| map.axis_saturating(t);
        if part.lines {
            let lines = self.lines_there(part);
            return spans(rows_of(lines, columns).into_iter().map(|(k, _)| {
                let l = &lines[k];
                (axis(l.start), axis(line_end(l, store).unwrap_or(l.start)))
            }));
        }
        let Some((_, shown, _)) = self.items_of(n) else {
            return vec![];
        };
        spans((shown.rows(0..shown.len()).iter()).filter_map(|id| {
            let item = store.items().get(id)?;
            Some((axis(item.start), axis(item.end.unwrap_or(item.start))))
        }))
    }

    fn lines_there<'a>(&self, part: &'a Part) -> &'a [Line] {
        let there = self.there(part).map_or(0..0, |(rows, _)| rows);
        self.lines_of(part).get(there).unwrap_or(&[])
    }

    /// Rows `rows` of the lines of text of the part numbered `n`, `columns` characters at most to
    /// each (0: a row a line): each with its start on the axis and as a time, and the item each of
    /// its characters came from. Null as `list` is.
    pub fn text(&self, n: u64, rows: Range<usize>, columns: usize) -> Json {
        let Some((part, store)) = self.part(n).filter(|(p, _)| p.lines) else {
            return Json::Null;
        };
        let lane = &self.running.lanes[part.lane()];
        let (lines, tb) = (self.lines_there(part), self.running.recording.timebase());
        let all = rows_of(lines, columns);
        // Asked past the end, or backwards, it answers no lines, as `list` answers no rows.
        let from = rows.start.min(all.len());
        let columns = if columns == 0 { usize::MAX } else { columns };
        let axis = |t| lane.map.axis_saturating(t) as f64;
        let out = (all[from..rows.end.clamp(from, all.len())].iter()).map(|&(k, at)| {
            let l = &lines[k];
            let (items, from) = l.items();
            let text: String = l.text.chars().skip(at).take(columns).collect();
            let from = &from[at.min(from.len())..(at.saturating_add(columns)).min(from.len())];
            let items = items.into_iter().map(|id| {
                let item = store.items().get(&id);
                let end = item.and_then(|i| i.end);
                json!({
                    "key": Key::from(id),
                    "start": item.map(|i| axis(i.start)),
                    "end": item.and_then(|i| i.recorded_end()).map(axis),
                    "frameEnd": item.map(|i| axis(end.unwrap_or(i.start))),
                    "doubted": l.doubted.contains(&id),
                })
            });
            // A line's later rows carry no time: they go on from the row above.
            let time = match at {
                0 => escapement_tickwave_present::time(&lane.map, tb, l.start),
                _ => String::new(),
            };
            json!({
                "start": axis(l.start), "from": from, "time": time, "text": text,
                "items": items.collect::<Vec<_>>(),
            })
        });
        let out = Json::Array(out.collect());
        let stretch = part.stretch.get_or_init(|| {
            let first = lines.iter().take(STRETCH_ROWS);
            self.stretch_of(lane, first.map(|l| Some((l.start, line_end(l, store)?))))
        });
        joined(json!({ "stretch": stretch }), [("lines", out)])
    }

    /// Reads all rows of the list through for a file of them, whatever part it has; `take_all` hands
    /// them over as they come, and `drop_all` reads no further.
    pub fn read_all(&mut self) {
        let Some(part) = &self.listed else { return };
        let schema = &self.running.lanes[part.lane()].schema;
        let kind = part.rows.kinds.first().filter(|_| part.lines);
        self.whole = Some(Whole {
            lane: part.lane(),
            schema: schema.clone(),
            hidden: part.hidden.clone(),
            kinds: part.kinds(),
            lines: kind.and_then(|&kind| Lines::held(schema, kind)),
        });
        let (rows, of) = (part.rows.clone(), part.of.clone());
        self.running.read_rows(&rows, of);
    }

    pub fn drop_all(&mut self) {
        self.whole = None;
        self.running.drop_rows();
    }

    /// The rows read since the last call as a file has them, `{text, rows, spans, share}`, where
    /// `share` is the part of them all that is read, and 1 where these are the last; null where none
    /// are being read, as once a change of the decode let them go. A line each: of an item its
    /// columns as `Row::header` names them, with where on the axis it starts and ends in `spans`;
    /// and of text when it starts, what it says, and "!" where some of it is in doubt.
    pub fn take_all(&mut self) -> Json {
        let taken = self.running.take_rows();
        let Some(((store, share), whole)) = taken.zip(self.whole.as_mut()) else {
            self.whole = None;
            return Json::Null;
        };
        let r = &self.running;
        let Some(lane) = r.lanes.get(whole.lane) else {
            return Json::Null;
        };
        let tb = r.recording.timebase();
        let over = share == 1.0;
        let mut spans: Vec<i64> = vec![];
        let out: Vec<String> = if let Some(lines) = &mut whole.lines {
            let of = store.items().values().filter(|i| i.id.kind == lines.kind());
            let of: Vec<&Item> = of.collect();
            let mut ended: Vec<Line> = of.into_iter().flat_map(|i| lines.push(i)).collect();
            ended.extend(over.then(|| lines.finish()).into_iter().flatten());
            let line = |l: &Line| {
                let time = escapement_tickwave_present::time(&lane.map, tb, l.start);
                let mark = if l.doubted.is_empty() { "" } else { "\t!" };
                format!("{time}\t{}{mark}\n", l.text)
            };
            ended.iter().map(line).collect()
        } else {
            let mut index = Index::default();
            index.step(&store, &whole.schema, lane.reads.is_some(), usize::MAX);
            let shown = index.shown(&whole.hidden, false);
            let items = store.items();
            let row = |id| {
                let (schema, labels, map) = (&whole.schema, &lane.labels, &lane.map);
                let item = items.get(id)?;
                let ends = [item.start, item.end.unwrap_or(item.start)];
                spans.extend(ends.map(|t| map.axis_saturating(t)));
                let row = Row::of(schema, labels, items, item, map, tb, whole.kinds);
                Some(row.tabbed() + "\n")
            };
            shown.rows(0..shown.len()).iter().filter_map(row).collect()
        };
        if over {
            self.whole = None;
        }
        json!({"text": out.concat(), "rows": out.len(), "spans": spans, "share": share})
    }
}

/// `lines` as rows of `columns` characters at most, or 0 for a row each (`wrapped`).
fn rows_of(lines: &[Line], columns: usize) -> Vec<(usize, usize)> {
    wrapped(lines, if columns == 0 { usize::MAX } else { columns })
}

/// Where the last item of line `l` ends, on its timeline.
fn line_end(l: &Line, store: &Store) -> Option<i64> {
    store.items().get(l.from.last()?)?.end
}
