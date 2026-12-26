//! Decoded items as columns: `present::pass` decodes, as it does for `tickwave decode`, and each
//! item it hands on is a row here.

use std::path::PathBuf;
use std::sync::Arc;

use escapement_tickwave_decode::recipe::{Analysis, Recipe, RecipeError, Registry};
use escapement_tickwave_decode::{
    FieldId, FieldType, HostOptions, Item, KindDecl, ReadError, Value, citation,
};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_present::decoding::given;
use escapement_tickwave_present::pass::{self, Asking, Closed, Pass, Run, Wanted};
use escapement_tickwave_view::{ChannelKind, Error, Recording};
use numpy::{IntoPyArray, PyArray1, PyArrayMethods};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{IntoPyDict, PyString};

use crate::error::{Failed, NotFound, no_memory, tell, warn};
use crate::held::look;

impl From<RecipeError> for Failed {
    fn from(e: RecipeError) -> Self {
        Self::Said(e.to_string())
    }
}

impl From<ReadError> for Failed {
    fn from(e: ReadError) -> Self {
        // The host keeps the recording's error to itself. A file's own is still told by its code.
        let code = match e.why.inner().downcast_ref() {
            Some(Error::Io(e)) => e.raw_os_error(),
            _ => None,
        };
        let e = code.map_or_else(
            || std::io::Error::other(e.to_string()),
            std::io::Error::from_raw_os_error,
        );
        Self::Read(e.into())
    }
}

/// What a script gives as `recipe`.
pub enum Given {
    /// Nothing: the recording's own `[[decode]]` tables.
    Own,
    /// Each what a `-d` of the commands takes.
    Decoders(Vec<String>),
    File(PathBuf),
}

impl Given {
    pub fn of(recipe: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let Some(recipe) = recipe else {
            return Ok(Self::Own);
        };
        if let Ok(text) = recipe.cast::<PyString>() {
            let text = text.to_str()?.to_owned();
            // No decoder's name has a dot in it.
            return Ok(match text.ends_with(".toml") {
                true => Self::File(text.into()),
                false => Self::Decoders(vec![text]),
            });
        }
        if let Ok(path) = recipe.extract() {
            return Ok(Self::File(path));
        }
        recipe.extract().map(Self::Decoders).map_err(|_| {
            PyTypeError::new_err(
                "recipe: a decoder as `tickwave decode -d` takes it, a list of them, or the path of \
                 a file of [[decode]] tables",
            )
        })
    }
}

/// The recipe, and what a script is told of it.
struct Told {
    recipe: Recipe,
    /// The recording's tables that can't be used, and why.
    left_out: Vec<String>,
    /// The channels chosen for ports that were given none.
    chose: Vec<String>,
}

fn recipe(view: &Arc<Recording>, registry: &Registry, given: &Given) -> Result<Told, Failed> {
    let of = |recipe| Told {
        recipe,
        left_out: vec![],
        chose: vec![],
    };
    match given {
        Given::Own => own(view, registry),
        Given::File(path) => {
            let read = std::fs::read_to_string(path);
            let text = read.map_err(|e| Failed::File(path.clone(), e))?;
            let recipe = Recipe::parse(&text);
            recipe
                .map(of)
                .map_err(|e| Failed::Said(format!("{}: {e}", path.display())))
        }
        Given::Decoders(given) => {
            let digital: Vec<String> = (view.channels().iter())
                .filter(|c| c.unavailable.is_none() && c.kind == ChannelKind::Digital)
                .map(|c| c.name.clone())
                .collect();
            let edges = |c: &str| view.edge_total(view.channel(c)?);
            let (recipe, chose) =
                given::recipe(registry, &digital, edges, given).map_err(|e| match e {
                    given::Refused::NoChannel(why) => Failed::NotFound(why),
                    given::Refused::Other(why) => Failed::Said(why),
                })?;
            Ok(Told {
                chose,
                ..of(recipe)
            })
        }
    }
}

/// The recording's own recipe: the `[[decode]]` tables of its annotations, without those that don't
/// bind to it.
fn own(view: &Arc<Recording>, registry: &Registry) -> Result<Told, Failed> {
    let (tables, mut left_out) = view.analyses()?;
    if tables.is_empty() && left_out.is_empty() {
        return Err(Failed::Said(
            "the recording's annotations have no [[decode]] table to say what to decode: give a \
             recipe, such as recipe=\"uart\""
                .into(),
        ));
    }
    let bound =
        Recipe::from_tables(&tables)?.bind_rest(registry, view, &[], HostOptions::default());
    left_out.extend(bound.left_out.into_iter().map(|(_, why)| why));
    Ok(Told {
        recipe: bound.recipe,
        left_out,
        chose: vec![],
    })
}

/// Text after text in one string: a numpy array of them takes four bytes for each letter of the
/// longest, so one is made only of what a script asks for.
#[derive(Default)]
struct Texts {
    all: String,
    /// Where each ends.
    ends: Vec<usize>,
}

impl Texts {
    fn push(&mut self, text: &str) -> Result<(), Error> {
        self.all.try_reserve(text.len()).map_err(no_memory)?;
        self.all.push_str(text);
        push(&mut self.ends, self.all.len())
    }

    fn get(&self, k: usize) -> &str {
        let from = k.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.all[from..self.ends[k]]
    }

    /// Those at `order`, in it.
    fn at(&self, order: &[usize]) -> Result<Self, Error> {
        let mut out = Self::default();
        out.all
            .try_reserve_exact(self.all.len())
            .map_err(no_memory)?;
        order.iter().try_for_each(|&k| out.push(self.get(k)))?;
        Ok(out)
    }

    fn array<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let letters = (0..self.ends.len()).map(|k| self.get(k).chars().count());
        let wide = letters.max().unwrap_or(0).max(1);
        let numpy = py.import("numpy")?;
        // Made by numpy, which says where there's no memory for it.
        let made = numpy.call_method1("zeros", (self.ends.len() * wide, "uint32"))?;
        let made = made.cast_into::<PyArray1<u32>>()?;
        {
            let mut write = made.readwrite();
            let all = write.as_slice_mut()?;
            py.detach(|| {
                for (k, row) in all.chunks_exact_mut(wide).enumerate() {
                    for (to, letter) in row.iter_mut().zip(self.get(k).chars()) {
                        *to = letter.into();
                    }
                }
            });
        }
        made.call_method1("view", (format!("U{wide}"),))
    }
}

fn push<T>(to: &mut Vec<T>, value: T) -> Result<(), Error> {
    to.try_reserve(1).map_err(no_memory)?;
    to.push(value);
    Ok(())
}

/// `from`'s values at `order`, in it.
fn at<T: Copy>(from: &[T], order: &[usize]) -> Result<Vec<T>, Error> {
    let mut out = Vec::new();
    out.try_reserve_exact(order.len()).map_err(no_memory)?;
    out.extend(order.iter().map(|&k| from[k]));
    Ok(out)
}

/// A field's value of each item.
enum Values {
    Flags(Vec<bool>),
    Whole(Vec<i64>),
    /// Of a field of 64 bits, whose largest values an int64 doesn't hold.
    Long(Vec<u64>),
    Text(Texts),
}

/// A field of every item, `lacks` saying which have no value there, or none that is known.
struct Column {
    name: String,
    field: FieldId,
    values: Values,
    lacks: Vec<bool>,
}

impl Column {
    /// For field `k` of `kind`. None for a part that never has a value, such as a turnaround.
    fn of(kind: &KindDecl, k: usize) -> Option<Self> {
        let decl = &kind.fields[k];
        let values = match decl.ty {
            FieldType::Bool => Values::Flags(vec![]),
            FieldType::Word { bits: ..64 } => Values::Whole(vec![]),
            FieldType::Word { .. } => Values::Long(vec![]),
            FieldType::Name(_) | FieldType::Text { .. } | FieldType::Bits { .. } => {
                Values::Text(Texts::default())
            }
            _ => return None,
        };
        Some(Self {
            name: decl.name.to_string(),
            field: FieldId(u16::try_from(k).ok()?),
            values,
            lacks: vec![],
        })
    }

    fn push(&mut self, run: &Run, item: &Item) -> Result<(), Error> {
        let value = item.field(self.field).map(|f| &f.value);
        let has = match (&mut self.values, value) {
            (Values::Flags(to), Some(&Value::Bool(b))) => push(to, b).map(|()| true),
            (Values::Whole(to), Some(&Value::Word { value, .. })) => {
                push(to, value as i64).map(|()| true)
            }
            (Values::Long(to), Some(&Value::Word { value, .. })) => push(to, value).map(|()| true),
            (
                Values::Text(to),
                Some(v @ (Value::Name(_) | Value::Text(_) | Value::Bits { .. })),
            ) => to
                .push(&run.schema.value_text(item.id.kind, self.field, v))
                .map(|()| true),
            (Values::Flags(to), _) => push(to, false).map(|()| false),
            (Values::Whole(to), _) => push(to, 0).map(|()| false),
            (Values::Long(to), _) => push(to, 0).map(|()| false),
            (Values::Text(to), _) => to.push("").map(|()| false),
        }?;
        push(&mut self.lacks, !has)
    }

    fn at(self, order: &[usize]) -> Result<Self, Error> {
        let values = match self.values {
            Values::Flags(v) => Values::Flags(at(&v, order)?),
            Values::Whole(v) => Values::Whole(at(&v, order)?),
            Values::Long(v) => Values::Long(at(&v, order)?),
            Values::Text(v) => Values::Text(v.at(order)?),
        };
        Ok(Self {
            values,
            lacks: at(&self.lacks, order)?,
            ..self
        })
    }
}

/// The items read, a row each, and what a script is told of them.
pub struct Rows {
    kind: String,
    starts: Vec<i64>,
    ends: Vec<i64>,
    items: Texts,
    labels: Texts,
    columns: Vec<Column>,
    warnings: Vec<String>,
    chose: Vec<String>,
}

impl Rows {
    fn new(kind: &str, decl: &KindDecl) -> Self {
        Self {
            kind: kind.to_owned(),
            starts: vec![],
            ends: vec![],
            items: Texts::default(),
            labels: Texts::default(),
            columns: (0..decl.fields.len())
                .filter_map(|k| Column::of(decl, k))
                .collect(),
            warnings: vec![],
            chose: vec![],
        }
    }

    fn push(&mut self, run: &Run, item: &Item) -> Result<(), Error> {
        push(&mut self.starts, run.map.axis_saturating(item.start))?;
        let end = item.end.unwrap_or(item.start);
        push(&mut self.ends, run.map.axis_saturating(end))?;
        self.items
            .push(&citation(&run.name, &run.schema, &item.id))?;
        let label = run.schema.heading_with(item, &|id| run.closed.get(id));
        self.labels.push(&label)?;
        self.columns.iter_mut().try_for_each(|c| c.push(run, item))
    }

    /// By their start. They come as they close, one chain of decoders after another.
    fn sorted(self) -> Result<Self, Error> {
        if self.starts.is_sorted() {
            return Ok(self);
        }
        let mut order = Vec::new();
        order
            .try_reserve_exact(self.starts.len())
            .map_err(no_memory)?;
        order.extend(0..self.starts.len());
        order.sort_by_key(|&k: &usize| (self.starts[k], k));
        let columns = self.columns.into_iter().map(|c| c.at(&order));
        Ok(Self {
            starts: at(&self.starts, &order)?,
            ends: at(&self.ends, &order)?,
            items: self.items.at(&order)?,
            labels: self.labels.at(&order)?,
            columns: columns.collect::<Result<_, _>>()?,
            ..self
        })
    }
}

/// Which items a script asks for: of one kind, those that meet the ticks [from, to).
pub struct Asked<'a> {
    pub kind: &'a str,
    pub from: Option<i64>,
    pub to: Option<i64>,
}

/// The declaration of the kind asked for, `wanted` the analyses that have it.
fn declared<'a>(
    registry: &'a Registry,
    recipe: &Recipe,
    wanted: &Wanted,
    asked: &Asked<'_>,
) -> Result<&'a KindDecl, Failed> {
    let name = asked.kind.rsplit('/').next().unwrap_or_default();
    let have = recipe
        .analyses
        .iter()
        .filter(|a| wanted.contains_key(&a.id));
    let mut decoders: Vec<_> = have.clone().map(|a| (&a.decoder, a.version)).collect();
    decoders.dedup();
    let [(decoder, version)] = decoders[..] else {
        let each: Vec<String> = have.map(|a| format!("{}/{name}", a.id)).collect();
        return Err(Failed::Said(format!(
            "decoders of more than one sort have the kind {name:?}: ask for one of {each:?}"
        )));
    };
    let decl = (registry.find(decoder, version))
        .and_then(|e| e.definition().schema.kinds.iter().find(|k| k.name == name));
    decl.ok_or_else(|| Failed::Fault(format!("{decoder} lost its kind {name}")))
}

/// The refusal of a kind that no analysis of `recipe` has.
fn no_kind(registry: &Registry, recipe: &Recipe, left_out: &[String], kind: &str) -> Failed {
    let kinds = |a: &Analysis| {
        let schema = registry
            .find(&a.decoder, a.version)
            .map(|e| &e.definition().schema);
        let kinds = schema.into_iter().flat_map(|s| &s.kinds);
        kinds
            .map(|k| format!("{}/{}", a.id, k.name))
            .collect::<Vec<_>>()
    };
    let has: Vec<String> = recipe.analyses.iter().flat_map(kinds).collect();
    let mut why = format!("no kind {kind:?}; the recipe has {has:?}");
    for left in left_out {
        why += &format!(". Left out of it: {left}");
    }
    Failed::NotFound(why)
}

/// Decodes the items `asked` for by the recipe `given`.
pub fn read(view: &Arc<Recording>, given: &Given, asked: &Asked<'_>) -> Result<Rows, Failed> {
    let registry = registry();
    let Told {
        recipe,
        left_out,
        chose,
    } = recipe(view, &registry, given)?;
    let kinds = [asked.kind.to_owned()];
    let wanted = pass::wanted_kinds(&registry, &recipe, &kinds)
        .map_err(|kind| no_kind(&registry, &recipe, &left_out, &kind))?;
    let decl = declared(&registry, &recipe, &wanted, asked)?;
    let mut rows = Rows::new(asked.kind, decl);
    rows.chose = chose;
    if asked.from.is_some() && asked.from == asked.to {
        return Ok(rows);
    }
    let recipe = pass::needed(&recipe, &wanted);
    let asking = Asking {
        from: asked.from,
        to: asked.to,
        wanted: &wanted,
    };
    let run = |mode, each: &mut dyn FnMut(&Run, &Item) -> Result<(), Failed>| {
        // A block's edges can take a chain of decoders longer than a script should wait.
        let reached = &mut |_| look().map_err(|e| Failed::Read(e.into()));
        pass::run(&registry, view, &recipe, &asking, mode, each, reached)
    };
    let closed = match pass::reads_links(&registry, &recipe, &wanted) {
        true => {
            let (runs, _) = run(Pass::Linked, &mut |_, _| Ok(()))?;
            runs.into_iter().map(|r| (r.name, r.closed)).collect()
        }
        false => Closed::new(),
    };
    let (_, faults) = run(Pass::Write(closed), &mut |run, item| {
        Ok(rows.push(run, item)?)
    })?;
    if let Some(stop) = faults.stops.first() {
        return Err(Failed::Fault(stop.to_string()));
    }
    let left = faults.left.iter().map(ToString::to_string);
    rows.warnings = (left_out
        .into_iter()
        .map(|why| format!("left out of the decoding: {why}")))
    .chain(left)
    .chain(faults.doubts)
    .collect();
    Ok(rows.sorted()?)
}

/// An array of text, made the first time a script asks for it.
struct Lazy {
    texts: Texts,
    array: PyOnceLock<Py<PyAny>>,
}

impl Lazy {
    fn new(texts: Texts) -> Self {
        Self {
            texts,
            array: PyOnceLock::new(),
        }
    }

    fn array(
        &self,
        py: Python<'_>,
        lacks: Option<&Bound<'_, PyArray1<bool>>>,
    ) -> PyResult<Py<PyAny>> {
        let made = self.array.get_or_try_init(py, || {
            let array = self.texts.array(py)?;
            Ok::<_, PyErr>(match lacks {
                Some(lacks) => masked(&array, lacks)?.unbind(),
                None => array.unbind(),
            })
        })?;
        Ok(made.clone_ref(py))
    }
}

/// `values` as a masked array, without those that `lacks` says aren't there.
fn masked<'py>(
    values: &Bound<'py, PyAny>,
    lacks: &Bound<'py, PyArray1<bool>>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = values.py();
    let mask = [("mask", lacks)].into_py_dict(py)?;
    (py.import("numpy.ma")?).call_method("MaskedArray", (values,), Some(&mask))
}

/// A field's array, or what one is made of.
enum Field {
    Made(Py<PyAny>),
    Text(Lazy, Option<Py<PyArray1<bool>>>),
}

/// Decoded items of one kind, in the order they start in.
#[pyclass(frozen, module = "tickwave")]
pub struct Items {
    kind: String,
    /// The tick each starts at. That can be before the item's first edge: an SWD transfer starts
    /// half a clock before the first rise of its clock. Where `rises` are the clock's,
    /// `rises[np.searchsorted(rises, items.start)]` is the first one in each item.
    #[pyo3(get)]
    start: Py<PyArray1<i64>>,
    /// The tick after each one's last. One that is a single moment ends where it starts.
    #[pyo3(get)]
    end: Py<PyArray1<i64>>,
    items: Lazy,
    labels: Lazy,
    fields: Vec<(String, Field)>,
}

impl Items {
    pub fn new(py: Python<'_>, rows: Rows) -> PyResult<Self> {
        for why in &rows.warnings {
            warn(py, why)?;
        }
        for line in &rows.chose {
            tell(py, line)?;
        }
        let field = |c: Column| -> PyResult<(String, Field)> {
            let some = c.lacks.contains(&true);
            let lacks = some.then(|| c.lacks.into_pyarray(py));
            let made = match c.values {
                Values::Flags(v) => v.into_pyarray(py).into_any(),
                Values::Whole(v) => v.into_pyarray(py).into_any(),
                Values::Long(v) => v.into_pyarray(py).into_any(),
                Values::Text(t) => {
                    return Ok((c.name, Field::Text(Lazy::new(t), lacks.map(Bound::unbind))));
                }
            };
            let made = match lacks {
                Some(lacks) => masked(&made, &lacks)?,
                None => made,
            };
            Ok((c.name, Field::Made(made.unbind())))
        };
        Ok(Self {
            kind: rows.kind,
            start: rows.starts.into_pyarray(py).unbind(),
            end: rows.ends.into_pyarray(py).unbind(),
            items: Lazy::new(rows.items),
            labels: Lazy::new(rows.labels),
            fields: rows
                .columns
                .into_iter()
                .map(field)
                .collect::<PyResult<_>>()?,
        })
    }
}

#[pymethods]
impl Items {
    /// What a page or a note names each by, as `swd/transfer/5000`: the decoder's name in the
    /// recipe, the kind, and a tick of the item's. In a merged recording that tick is the source
    /// recording's, not this one's.
    #[getter]
    fn item(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.items.array(py, None)
    }

    /// What a viewer writes of each.
    #[getter]
    fn label(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.labels.array(py, None)
    }

    fn __len__(&self) -> usize {
        self.items.texts.ends.len()
    }

    /// A field of every item, as whole numbers, as `bool`, or as text. Where some have no value
    /// there, or none that is known, it is a masked array.
    fn __getitem__(&self, py: Python<'_>, field: &str) -> PyResult<Py<PyAny>> {
        match self.fields.iter().find(|(name, _)| name == field) {
            Some((_, Field::Made(array))) => Ok(array.clone_ref(py)),
            Some((_, Field::Text(text, lacks))) => {
                text.array(py, lacks.as_ref().map(|l| l.bind(py)))
            }
            None => {
                let has: Vec<&str> = self.fields.iter().map(|(name, _)| &**name).collect();
                let kind = &self.kind;
                Err(NotFound::new_err(format!(
                    "no field {field:?}; {kind} has {has:?}"
                )))
            }
        }
    }

    fn __repr__(&self) -> String {
        format!("<Items: {} of {}>", self.__len__(), self.kind)
    }
}
