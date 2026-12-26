//! What a decoder declares, by name, and the ids that stand for the names.

use escapement_tickwave_decode::{
    Bound, Cause, Definition, FieldDecl, FieldId, FieldType, KindDecl, KindId, Label, LineSet,
    LinesDecl, LinesId, Name, PortDecl, Reason, Refusal, Schema, SettingDecl, SettingId, Tick,
    field,
};

/// What a decoder reads, what it can be set to and what it gives.
#[derive(Clone, Debug)]
pub struct About {
    name: Name,
    version: u32,
    versions: (u32, u32),
    open_at_most: usize,
    lines: Vec<Lines>,
    settings: Vec<SettingDecl>,
    kinds: Vec<KindDecl>,
    rows: Vec<Name>,
    causes: Vec<&'static str>,
    reasons: Vec<&'static str>,
}

/// What it reads, in the order it's declared.
#[derive(Clone, Debug)]
enum Lines {
    One(PortDecl),
    Run(LinesDecl),
}

/// A number of so many bits.
pub fn word(name: &'static str, bits: u8) -> FieldDecl {
    field(name, FieldType::Word { bits })
}

/// One of these names.
pub fn name<const N: usize>(name: &'static str, of: [&'static str; N]) -> FieldDecl {
    field(name, FieldType::Name(of.map(Into::into).to_vec()))
}

/// A part with a span and no value.
pub fn phase(name: &'static str) -> FieldDecl {
    field(name, FieldType::Phase)
}

pub fn flag(name: &'static str) -> FieldDecl {
    field(name, FieldType::Bool)
}

/// A text of at most `max` bytes.
pub fn text(name: &'static str, max: usize) -> FieldDecl {
    field(name, FieldType::Text { max })
}

/// A string of at most `max` bits.
pub fn bits(name: &'static str, max: u32) -> FieldDecl {
    field(name, FieldType::Bits { max })
}

impl About {
    /// Decoder `name`, of a major version. A module's is named `<whose>/<decoder>`.
    pub fn new(name: impl Into<Name>, version: u32) -> Self {
        Self {
            name: name.into(),
            version,
            versions: (1, 1),
            open_at_most: 1,
            lines: vec![],
            settings: vec![],
            kinds: vec![],
            rows: vec![],
            causes: vec![],
            reasons: vec![],
        }
    }

    /// Its output and state versions, each raised when that changes. Both are 1 until then.
    pub fn versions(mut self, output: u32, state: u32) -> Self {
        self.versions = (output, state);
        self
    }

    /// The next line it reads. The first is line 0.
    pub fn port(mut self, name: &'static str, about: &'static str) -> Self {
        self.lines
            .push(Lines::One(PortDecl::new(name).about(about)));
        self
    }

    /// The next line it reads, which more than one device drives.
    pub fn shared_port(mut self, name: &'static str, about: &'static str) -> Self {
        self.lines
            .push(Lines::One(PortDecl::new(name).about(about).shared()));
        self
    }

    /// The next lines it reads, of which a recording may have one of several counts, such as a bus of
    /// one data line or four. [`Settings::lines`] gives those it has.
    pub fn port_run(mut self, lines: LinesDecl) -> Self {
        self.lines.push(Lines::Run(lines));
        self
    }

    pub fn setting(mut self, setting: SettingDecl, about: &'static str) -> Self {
        self.settings.push(setting.about(about));
        self
    }

    /// Items of a kind, drawn on the first row. A label names a field as `{field}`. The fullest
    /// label comes first, and a view shows the first that fits and whose fields the item has.
    pub fn kind(
        self,
        name: &'static str,
        fields: impl Into<Vec<FieldDecl>>,
        labels: impl IntoIterator<Item = &'static str>,
    ) -> Self {
        self.kind_on(0, name, fields, labels)
    }

    /// The same, drawn on row `row`.
    pub fn kind_on(
        mut self,
        row: usize,
        name: &'static str,
        fields: impl Into<Vec<FieldDecl>>,
        labels: impl IntoIterator<Item = &'static str>,
    ) -> Self {
        let fields = fields.into();
        let labels = labels.into_iter().map(|l| label(l, &fields)).collect();
        let kind = KindDecl::new(name).with_row(row);
        let kind = kind.with_fields(fields).with_labels(labels);
        self.kinds.push(kind);
        self
    }

    /// How many items at once may be open from one frame to the next: 1, where this doesn't say.
    pub fn open_at_most(mut self, n: usize) -> Self {
        self.open_at_most = n;
        self
    }

    /// What its rows are called, from the first.
    pub fn rows(mut self, names: impl IntoIterator<Item = &'static str>) -> Self {
        self.rows = names.into_iter().map(Into::into).collect();
        self
    }

    /// Why an item may be short, for [`Reader::short`](crate::Reader::short).
    pub fn causes(mut self, why: impl IntoIterator<Item = &'static str>) -> Self {
        self.causes = why.into_iter().collect();
        self
    }

    /// Why a field may be unknown, for [`Reader::unknown`](crate::Reader::unknown).
    pub fn reasons(mut self, why: impl IntoIterator<Item = &'static str>) -> Self {
        self.reasons = why.into_iter().collect();
        self
    }

    pub(crate) fn definition(self) -> Definition {
        let causes = self.causes.iter().copied().chain([INPUT_ENDS]);
        let schema = Schema::new(self.kinds)
            .with_causes(causes)
            .with_reasons(self.reasons)
            .with_rows(self.rows)
            .with_open_at_most(self.open_at_most);
        let mut definition = Definition::new(self.name, self.version, schema)
            .with_versions(self.versions.0, self.versions.1)
            .with_settings(self.settings);
        for lines in self.lines {
            match lines {
                Lines::One(port) => definition.ports.push(port),
                Lines::Run(run) => definition = definition.with_lines(run),
            }
        }
        definition
    }

    pub(crate) fn names(self) -> Names {
        let fields = |k: &KindDecl| k.fields.iter().map(|f| f.name.clone()).collect();
        Names {
            kinds: (self.kinds.iter())
                .map(|k| (k.name.clone(), fields(k)))
                .collect(),
            cut: Cause(self.causes.len() as u16),
            causes: self.causes,
            reasons: self.reasons,
        }
    }
}

const INPUT_ENDS: &str = "the input ends inside it";

/// `text`, with `{field}` for each field of it. One that names no field is shown as it's written.
fn label(text: &'static str, fields: &[FieldDecl]) -> Label {
    let mut label = Label::default();
    let mut rest = text;
    while let Some((before, (name, after))) =
        (rest.split_once('{')).and_then(|(b, r)| Some((b, r.split_once('}')?)))
    {
        if !before.is_empty() {
            label = label.text(before);
        }
        label = match fields.iter().position(|f| f.name == name) {
            Some(k) => label.field(FieldId(k as u16)),
            None => label.text(format!("{{{name}}}")),
        };
        rest = after;
    }
    match rest {
        "" => label,
        rest => label.text(rest),
    }
}

/// The ids of what a decoder declared. A name it didn't declare has one past those it did, which the
/// host refuses by its number. So a panic says the name first, in a module, where it stops nothing
/// but the decoder, and in a debug build.
pub(crate) struct Names {
    kinds: Vec<(Name, Vec<Name>)>,
    causes: Vec<&'static str>,
    reasons: Vec<&'static str>,
    /// Why an item is short where the input ends in it.
    pub cut: Cause,
}

const NONE: u16 = u16::MAX;

fn place(of: usize) -> u16 {
    u16::try_from(of).unwrap_or(NONE)
}

/// The place of `name` among `all`, the `what`s that `whose` has.
#[inline]
#[track_caller]
fn find<'n>(
    mut all: impl Iterator<Item = &'n str> + Clone,
    name: &str,
    what: &str,
    whose: &str,
) -> u16 {
    match all.clone().position(|n| n == name) {
        Some(k) => place(k),
        None => undeclared(&mut all, name, what, whose),
    }
}

#[cold]
#[track_caller]
fn undeclared(all: &mut dyn Iterator<Item = &str>, name: &str, what: &str, whose: &str) -> u16 {
    if cfg!(any(
        debug_assertions,
        all(feature = "module", target_family = "wasm")
    )) {
        // `{:?}` of a text would make a module some 10 KB larger.
        let all: Vec<_> = all.map(|n| format!("\"{n}\"")).collect();
        panic!("no {what} \"{name}\"; {whose} has {}", all.join(", "));
    }
    NONE
}

impl Names {
    #[inline]
    #[track_caller]
    pub fn kind(&self, name: &str) -> KindId {
        let kinds = self.kinds.iter().map(|(n, _)| &**n);
        KindId(find(kinds, name, "kind", "the decoder"))
    }

    #[inline]
    #[track_caller]
    pub fn field(&self, kind: KindId, name: &str) -> FieldId {
        // An item that isn't under way has no kind, and what's said of it goes nowhere.
        let Some((kind, fields)) = self.kinds.get(usize::from(kind.0)) else {
            return FieldId(NONE);
        };
        FieldId(find(fields.iter().map(|f| &**f), name, "field", kind))
    }

    #[track_caller]
    pub fn cause(&self, why: &str) -> Cause {
        let causes = self.causes.iter().copied();
        Cause(find(causes, why, "cause", "the decoder"))
    }

    #[track_caller]
    pub fn reason(&self, why: &str) -> Reason {
        let reasons = self.reasons.iter().copied();
        Reason(find(reasons, why, "reason", "the decoder"))
    }
}

/// What a binding set, by name.
pub struct Settings<'a> {
    about: &'a About,
    bound: &'a Bound,
}

impl<'a> Settings<'a> {
    pub(crate) fn new(about: &'a About, bound: &'a Bound) -> Self {
        Self { about, bound }
    }

    fn id(&self, name: &str) -> Result<SettingId, Refusal> {
        let k = self.about.settings.iter().position(|s| s.name == name);
        let k = k.ok_or("the decoder reads a setting it doesn't declare")?;
        Ok(SettingId(place(k)))
    }

    /// A time, in ticks.
    pub fn time(&self, name: &str) -> Result<Tick, Refusal> {
        self.bound.time(self.id(name)?)
    }

    pub fn int(&self, name: &str) -> Result<i64, Refusal> {
        self.bound.int(self.id(name)?)
    }

    pub fn flag(&self, name: &str) -> Result<bool, Refusal> {
        self.bound.flag(self.id(name)?)
    }

    /// The place of the name chosen, among those declared.
    pub fn choice(&self, name: &str) -> Result<usize, Refusal> {
        self.bound.choice(self.id(name)?)
    }

    /// The lines given of the run called `name` ([`About::port_run`]): [`Edge::all_before`] and
    /// [`Edge::all_after`] read them as one number.
    ///
    /// [`Edge::all_before`]: crate::Edge::all_before
    /// [`Edge::all_after`]: crate::Edge::all_after
    pub fn lines(&self, name: &str) -> Result<LineSet, Refusal> {
        let runs = self.about.lines.iter().filter_map(|l| match l {
            Lines::Run(run) => Some(run),
            Lines::One(_) => None,
        });
        let k = runs.map(|run| &run.name).position(|n| n == name);
        let k = k.ok_or("the decoder asks for lines it doesn't declare")?;
        self.bound.lines(LinesId(place(k)))
    }

    /// All the binding gave.
    pub fn bound(&self) -> &'a Bound {
        self.bound
    }
}
