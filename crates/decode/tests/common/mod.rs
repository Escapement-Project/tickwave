//! Synthetic analyses for the host's tests: a decoder that gives nothing, and a small pulse
//! protocol on one line with an analysis stacked on it.

#![allow(dead_code)]

use escapement_tickwave_decode::{
    AnalysisId, BindError, Binding, Bound, Cut, Definition, Edge, EdgeDecoder, Element,
    ElementType, Factory, FieldId, FieldType, Got, Host, HostOptions, Id, InputSpec, KindDecl,
    KindId, LinkDecl, LinkTo, Mode, Observed, Out, Ref, Schema, SeqId, Setting, SettingDecl,
    SettingId, Source, SourceError, Span, StackedDecoder, Status, Tick, TickLength, UpstreamDecl,
    Val, Window, field, name, seq,
};
use std::sync::Arc;

pub const FRAME: KindId = KindId(0);
pub const CHILD: KindId = KindId(1);
pub const V: FieldId = FieldId(0);
pub const N: FieldId = FieldId(1);
pub const P: FieldId = FieldId(2);
pub const B: FieldId = FieldId(3);
pub const BITS: SeqId = SeqId(0);

pub fn toy_schema() -> Schema {
    Schema::new(vec![
        KindDecl::new("frame")
            .with_fields(vec![
                field("v", FieldType::Word { bits: 8 }),
                field("n", FieldType::Name(vec![name("a"), name("b")])),
                field("p", FieldType::Phase),
                field("b", FieldType::Bits { max: 16 }),
            ])
            .with_sequences(vec![seq("bits", ElementType::Bit)])
            .with_links(vec![LinkDecl::new(
                "next",
                vec![LinkTo::Own(name("frame"))],
            )]),
        KindDecl::new("child").with_parents(["frame"]),
    ])
    .with_roles(["probe"])
    .with_reasons(["lost"])
    .with_needs(["SELECT"])
    .with_causes(["cut"])
    .with_open_at_most(4)
}

pub fn toy() -> Arc<Definition> {
    Arc::new(Definition::new("toy", 1, toy_schema()).with_ports(["line"]))
}

pub fn all() -> Vec<Span> {
    vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }]
}

pub fn frame(at: Tick) -> Id {
    Id::new(FRAME, at)
}

/// A source with nothing on it and `.0` its ports, true where one has a channel, its ticks `.1`
/// long where it says.
#[derive(Clone)]
pub struct Nothing(pub Vec<bool>, pub Option<TickLength>);

impl Default for Nothing {
    fn default() -> Self {
        Self(vec![true], None)
    }
}

impl Source for Nothing {
    fn window(&mut self, from: Tick, upto: Tick, _: usize) -> Result<Window, SourceError> {
        Ok(Window::new(from, upto))
    }

    fn binding(&self) -> Binding {
        Binding::new([])
    }

    fn ports(&self) -> Vec<bool> {
        self.0.clone()
    }

    fn tick(&self) -> Option<TickLength> {
        self.1
    }
}

/// Takes what it's given, on the wire or stacked, and gives nothing.
pub struct Swallow;

impl EdgeDecoder for Swallow {
    type State = ();

    fn definition() -> Definition {
        (*toy()).clone()
    }

    fn bind(_: &Bound) -> Self {
        Self
    }

    fn start(&self, _: Option<Tick>) {}

    fn edge(&self, (): &mut (), _: &Edge, _: &mut Out<'_>) {}

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, (): &()) -> Option<Tick> {
        None
    }
}

impl StackedDecoder for Swallow {
    type State = ();

    fn definition() -> Definition {
        (*toy()).clone()
    }

    fn bind(_: &Bound) -> Self {
        Self
    }

    fn start(&self, _: Option<Tick>) {}

    fn take(&self, (): &mut (), _: &Got<'_>, _: &mut Out<'_>) {}

    fn cut(&self, (): &mut (), _: Cut, _: Tick, _: &mut Out<'_>) {}
}

/// `factory`'s decoder under the definition `def`.
pub fn defined(def: impl Into<Arc<Definition>>, factory: Factory) -> Factory {
    Factory::by_input(def, move |_| factory.clone())
}

/// Adds one that gives nothing, defined as `def`, on `input`.
pub fn swallow(
    h: &mut Host,
    n: &str,
    def: Arc<Definition>,
    input: InputSpec,
    settings: &[(&str, Setting)],
) -> Result<AnalysisId, BindError> {
    let factory = match input {
        InputSpec::Upstream(_) => Factory::items::<Swallow>(),
        _ => Factory::edges::<Swallow>(),
    };
    let factory = defined(def, factory);
    h.add(n.to_owned().into(), factory, input, settings, all())
}

/// `source` as a wire analysis's input from its start.
pub fn on_wire(source: impl Source + 'static) -> InputSpec {
    InputSpec::Wire {
        source: Box::new(source),
        local: None,
    }
}

// ---- Pulses: a line's high pulses, and pairs of them stacked on it ----------------------------

pub const PULSE: KindId = KindId(0);
pub const WIDTH: FieldId = FieldId(0);
pub const LEVELS: SeqId = SeqId(0);
pub const PAIR: KindId = KindId(0);
pub const FIRST: escapement_tickwave_decode::LinkId = escapement_tickwave_decode::LinkId(0);
pub const CUT: escapement_tickwave_decode::Cause = escapement_tickwave_decode::Cause(0);

pub fn pulses_schema() -> Schema {
    Schema::new(vec![
        KindDecl::new("pulse")
            .with_fields(vec![field("width", FieldType::Word { bits: 32 })])
            .with_sequences(vec![seq("levels", ElementType::Bit)]),
    ])
    .with_causes(["a gap cuts it"])
}

pub fn pairs_schema() -> Schema {
    Schema::new(vec![
        KindDecl::new("pair")
            .with_fields(vec![field("width", FieldType::Word { bits: 32 })])
            .with_links(vec![LinkDecl::new(
                "first",
                vec![LinkTo::Upstream(name("pulse"))],
            )]),
    ])
}

pub fn definition(n: &'static str, schema: Schema) -> Arc<Definition> {
    Arc::new(Definition::new(n, 1, schema).with_ports(["line"]))
}

/// A definition that reads another analysis's output through `input`.
pub fn stacked(n: &'static str, schema: Schema, input: UpstreamDecl) -> Arc<Definition> {
    Arc::new(Definition::new(n, 1, schema).with_inputs([input]))
}

/// A line's edges and gaps, served in windows.
#[derive(Clone)]
pub struct Line {
    pub initial: bool,
    pub edges: Vec<Tick>,
    pub gaps: Vec<Span>,
    pub end: Tick,
}

impl Line {
    pub fn level_at(&self, t: Tick) -> Option<bool> {
        if self.gaps.iter().any(|g| g.start <= t && t < g.end) || t >= self.end {
            return None;
        }
        let n = self.edges.partition_point(|&e| e <= t);
        Some(self.initial ^ (n % 2 == 1))
    }

    /// What it does in `from..upto`, for `tell`.
    pub fn points(&self, from: Tick, upto: Tick) -> Vec<Point> {
        let mut points = vec![];
        for (k, &e) in self.edges.iter().enumerate() {
            if from <= e && e < upto {
                let known = self.level_at(e).is_some();
                points.push((e, 1, known.then_some(self.initial ^ (k % 2 == 0))));
            }
        }
        for g in &self.gaps {
            if from <= g.start && g.start < upto {
                points.push((g.start, 0, None));
            }
            if from <= g.end && g.end < upto {
                points.push((g.end, 2, self.level_at(g.end)));
            }
        }
        if from <= self.end && self.end < upto {
            points.push((self.end, 0, None));
        }
        points.sort_by_key(|&(at, what, _)| (at, what));
        points
    }
}

/// A tick, what a line does there (0 is lost, 1 changes, 2 is found), and its level after that.
pub type Point = (Tick, u8, Option<bool>);

/// A window over `from..upto` whose ports are at `starts` before it.
pub fn starts(from: Tick, upto: Tick, starts: impl IntoIterator<Item = Option<bool>>) -> Window {
    let mut w = Window::new(from, upto);
    let starts = (0..).zip(starts);
    (w.events).extend(starts.map(|(port, level)| Observed::Start { port, level }));
    w
}

/// Tells `w` what `port` does.
pub fn tell(w: &mut Window, port: u8, (at, what, level): Point) {
    w.events.push(match (what, level) {
        (1, Some(level)) => Observed::Edge { at, port, level },
        (2, Some(level)) => Observed::Known { at, port, level },
        _ => Observed::Unknown { at, port },
    });
}

impl Source for Line {
    fn window(&mut self, from: Tick, mut upto: Tick, most: usize) -> Result<Window, SourceError> {
        let mut points = self.points(from, upto);
        if let Some(t) = cut_at(&points, |p| p.0, most) {
            points.retain(|p| p.0 < t);
            upto = t;
        }
        let mut w = starts(from, upto, [self.level_at(from.saturating_sub(1))]);
        for point in points {
            tell(&mut w, 0, point);
        }
        w.end = (self.end < upto).then_some(self.end);
        Ok(w)
    }

    fn binding(&self) -> Binding {
        let edges = self.edges.iter().map(|&e| e as u64);
        Binding::new([self.end as u64].into_iter().chain(edges))
    }

    fn ports(&self) -> Vec<bool> {
        vec![true]
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
}

/// Where a window of `points`, sorted by tick, ends to hold at most `most` ticks of them and at
/// least one: at the first tick past them, or None where all fit.
pub fn cut_at<T>(points: &[T], tick: impl Fn(&T) -> Tick, most: usize) -> Option<Tick> {
    let (mut ticks, mut last) = (0, None);
    for t in points.iter().map(tick) {
        if last != Some(t) {
            if ticks == most.max(1) {
                return Some(t);
            }
            ticks += 1;
            last = Some(t);
        }
    }
    None
}

/// `.0`, read so many ticks at a time.
#[derive(Clone)]
pub struct Few(pub Line, pub usize);

impl Source for Few {
    fn window(&mut self, from: Tick, upto: Tick, most: usize) -> Result<Window, SourceError> {
        self.0.window(from, upto, most.min(self.1))
    }

    fn binding(&self) -> Binding {
        self.0.binding()
    }

    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
}

/// Each high pulse as an item from its rise, open until its fall, with its width and its level at
/// the rise. It ends `tail` past its fall, as SWD's last cell lies past its last rise.
pub struct Pulses {
    tail: Tick,
}

impl EdgeDecoder for Pulses {
    /// The pulse open.
    type State = Option<Id>;

    fn definition() -> Definition {
        Definition::new("pulses", 1, pulses_schema())
            .with_versions(1, 1)
            .with_ports(["line"])
            .with_settings(vec![SettingDecl::int("tail", 0..=100, 0)])
    }

    fn bind(b: &Bound) -> Self {
        let tail = b.int(SettingId(0)).unwrap_or(0);
        Self { tail }
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        None
    }

    fn edge(&self, open: &mut Self::State, e: &Edge, out: &mut Out<'_>) {
        if e.rose(0) {
            let mut pulse = out.item(PULSE, e.at);
            let cell = Span {
                start: e.at,
                end: e.at + 1,
            };
            let level = Element {
                at: e.at,
                cell,
                value: 1,
            };
            pulse.elements(LEVELS, [level]);
            *open = Some(pulse.id());
        } else if let Some(id) = open.take() {
            let mut pulse = out.again(id);
            pulse.set(WIDTH, Val::Word((e.at - id.anchor) as u64));
            pulse.close(e.at + self.tail);
        }
    }

    fn cut(&self, open: &mut Self::State, cut: Cut, out: &mut Out<'_>) -> Option<Tick> {
        if let Some(id) = open.take() {
            out.again(id).cut(cut.at, Status::Incomplete(CUT), cut.by);
        }
        None
    }

    fn holds(&self, _: &Self::State) -> Option<Tick> {
        None
    }
}

/// Every two complete pulses as a pair, linked to the first, `add` more than they are wide.
pub struct Pairs {
    add: u64,
}

impl StackedDecoder for Pairs {
    /// The first of a pair, where it starts and how wide it is.
    type State = Option<(Id, Tick, u64)>;

    fn definition() -> Definition {
        Definition::new("pairs", 1, pairs_schema())
            .with_versions(1, 1)
            .with_inputs([UpstreamDecl::new("in", Mode::Whole).with_kinds(["pulse"])])
            .with_settings(vec![SettingDecl::int("add", 0..=100, 0)])
    }

    fn bind(b: &Bound) -> Self {
        let add = b.int(SettingId(0)).unwrap_or(0) as u64;
        Self { add }
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        None
    }

    fn take(&self, first: &mut Self::State, pulse: &Got<'_>, out: &mut Out<'_>) {
        let (Some(end), Some(Status::Complete)) = (pulse.end(), pulse.status()) else {
            *first = None;
            return;
        };
        let width = pulse.word(0).unwrap_or(0);
        let Some((id, start, w)) = first.take() else {
            *first = Some((pulse.id(), pulse.start(), width));
            return;
        };
        let mut pair = out.item(PAIR, start);
        pair.set(WIDTH, Val::Word(w + width + self.add));
        pair.link(FIRST, Ref::Upstream(id));
        pair.close(end);
    }

    fn cut(&self, first: &mut Self::State, _: Cut, _: Tick, _: &mut Out<'_>) {
        *first = None;
    }

    fn holds(&self, first: &Self::State) -> Option<Tick> {
        first.map(|(_, start, _)| start)
    }
}

/// `Pulses` alone on `source`.
pub fn pulses_alone(source: impl Source + 'static, options: HostOptions) -> (Host, AnalysisId) {
    let mut h = Host::new(options);
    let p = pulses_on(&mut h, on_wire(source), 0);
    (h, p)
}

fn pulses_on(h: &mut Host, input: InputSpec, tail: Tick) -> AnalysisId {
    let pulses = Factory::edges::<Pulses>();
    let tail = [("tail", Setting::Int(tail))];
    let p = h.add(name("pulses"), pulses, input, &tail, all());
    p.unwrap()
}

/// `Pairs` stacked on `p`.
pub fn pairs_on(h: &mut Host, p: AnalysisId) -> AnalysisId {
    let on = InputSpec::Upstream(p);
    let q = h.add(name("pairs"), Factory::items::<Pairs>(), on, &[], all());
    q.unwrap()
}

/// A host with pulses on `source`, and pairs stacked on them.
pub fn pulses_host(source: impl Source + 'static, options: HostOptions) -> (Host, [AnalysisId; 2]) {
    pulses_host_tail(source, 0, options)
}

/// As `pulses_host`, each pulse ending `tail` past its fall.
pub fn pulses_host_tail(
    source: impl Source + 'static,
    tail: Tick,
    options: HostOptions,
) -> (Host, [AnalysisId; 2]) {
    let mut h = Host::new(options);
    let p = pulses_on(&mut h, on_wire(source), tail);
    let q = pairs_on(&mut h, p);
    (h, [p, q])
}

/// A line of `n` pulses, each `width` wide, every `period`, with gaps where given.
pub fn line(n: i64, width: Tick, period: Tick, gaps: Vec<Span>) -> Line {
    let mut edges = vec![];
    for k in 0..n {
        let rise = 10 + k * period;
        if gaps.iter().any(|g| g.start <= rise + width && rise < g.end) {
            continue;
        }
        edges.push(rise);
        edges.push(rise + width);
    }
    Line {
        initial: false,
        edges,
        gaps,
        end: 10 + n * period,
    }
}

pub fn run_all(h: &mut Host) {
    h.run_until(|_| false).unwrap();
}
