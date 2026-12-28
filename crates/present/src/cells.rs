//! What a card reads an item by: cells, each a value at the stretch of time it was read from, and
//! its figures, the values that have none. Whose cells an item without its own has is for its
//! decoder to say (DECODING.md, "Items"), never for the time to: an SWD request ends on the rise
//! that samples its last bit, while its bits' cells run from fall to fall.

use std::collections::BTreeMap;

use escapement_tickwave_decode::{
    Element, ElementType, Field, Id, Item, KindDecl, KindId, Role, Schema, SeqDecl, SeqId, Span,
    Tick,
};

use crate::selected::span_of;
use crate::{Labels, candidates, field_name, flat_fields, heading, part_texts};

/// The most cells a card has; the rest are counted.
pub const CELLS_AT_MOST: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Its field, its part's kind or what its schema calls the element; empty where none says.
    pub name: String,
    /// Its value, fullest first: a card shows the first that fits.
    pub texts: Vec<String>,
    pub span: Span,
    /// Who drives the wire there.
    pub driver: Option<Role>,
    /// The part it stands for, where it stands for one.
    pub part: Option<Id>,
    /// Which of the card's lines it is on. What goes out on a bus and what comes back lie over each
    /// other in time, and are a line each.
    pub line: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cells {
    /// Line by line, each in order of time: `CELLS_AT_MOST` at most.
    pub cells: Vec<Cell>,
    /// How many more there are.
    pub more: usize,
    /// The item's own fields without a span, as name and value.
    pub figures: Vec<(String, String)>,
}

/// The cells of `item` and its figures. `items` are its analysis's around it.
pub fn cells(schema: &Schema, labels: &Labels, items: &BTreeMap<Id, Item>, item: &Item) -> Cells {
    let read = read_as(schema, items, item).unwrap_or(item);
    let mut cells = fields_and_parts(schema, labels, items, read);
    if cells.is_empty() {
        cells = as_its_parent_holds_it(schema, items, item).unwrap_or_default();
    }
    if cells.is_empty() {
        cells.push(Cell {
            part: None,
            ..part(schema, labels, items, item)
        });
    }
    // The first in time on every line, not all of the first line's.
    cells.sort_by_key(|c| c.span.start);
    let more = cells.len().saturating_sub(CELLS_AT_MOST);
    cells.truncate(CELLS_AT_MOST);
    cells.sort_by_key(|c| c.line);
    Cells {
        cells,
        more,
        figures: flat_fields(schema, item),
    }
}

/// Its spanned fields, and its parts where none of those lies: an SWD transfer's fields say what
/// its parts do, and an I2C transfer's only where it starts and ends.
fn fields_and_parts(
    schema: &Schema,
    labels: &Labels,
    items: &BTreeMap<Id, Item>,
    item: &Item,
) -> Vec<Cell> {
    let fields = item.fields.iter();
    let mut cells: Vec<Cell> = fields.filter_map(|f| field(schema, item, f)).collect();
    let fields = cells.len();
    // A part's anchor lies in its item, at or after its start.
    let end = item.end.unwrap_or(Tick::MAX);
    let within = items.range(Id::new(KindId(0), item.start)..=Id::new(KindId(u16::MAX), end));
    let parts = within.map(|(_, i)| i).filter(|i| i.parent == Some(item.id));
    let row = |i: &Item| schema.kind(i.id.kind).map_or(0, |k| k.row);
    let mut rows = vec![];
    for i in parts {
        let mut cell = part(schema, labels, items, i);
        if cells[..fields].iter().any(|f| meet(f.span, cell.span)) {
            continue;
        }
        cell.line = rows.iter().position(|&r| r == row(i)).unwrap_or_else(|| {
            rows.push(row(i));
            rows.len() - 1
        });
        cells.push(cell);
    }
    cells
}

fn meet(a: Span, b: Span) -> bool {
    a.start < b.end && b.start < a.end
}

/// `item` as one cell.
fn part(schema: &Schema, labels: &Labels, items: &BTreeMap<Id, Item>, item: &Item) -> Cell {
    let mut texts = vec![heading(schema, labels, items, item)];
    texts.extend(candidates(schema, labels, items, item));
    texts.dedup();
    let kind = schema.kind(item.id.kind);
    Cell {
        name: kind.map_or(String::new(), |k| k.name.to_string()),
        texts,
        span: span_of(item),
        driver: None,
        part: Some(item.id),
        line: 0,
    }
}

/// What its parent holds in its stretch, where that has a sequence named as its kind: that one,
/// and what lies beside it and is no part of its own. An SWD transfer holds its data's parity in
/// another sequence, and the turnaround before its acknowledge in a field.
fn as_its_parent_holds_it(
    schema: &Schema,
    items: &BTreeMap<Id, Item>,
    item: &Item,
) -> Option<Vec<Cell>> {
    let kind = schema.kind(item.id.kind)?;
    let parent = items.get(&item.parent?)?;
    let sequences = &schema.kind(parent.id.kind)?.sequences;
    let own = sequences.iter().position(|s| s.name == kind.name)?;
    let of = |k: usize| {
        let elements = parent.seq(SeqId(k as u16)).iter().enumerate();
        elements.map(move |(n, e)| element(&sequences[k], n, e))
    };
    let mut cells: Vec<Cell> = of(own).collect();
    let parted = |name: &str| {
        (schema.kinds.iter()).any(|k| *k.name == *name && k.name != kind.name && !k.error)
    };
    let stretch = span_of(item);
    let mut beside = |name: &str, more: Vec<Cell>| {
        // A bit's cell ends at the edge it is read at, which the item's first may start before.
        let within = |c: &Cell| (stretch.start..=stretch.end).contains(&c.span.end);
        let free = |c: &Cell| within(c) && !cells.iter().any(|o| meet(o.span, c.span));
        if !parted(name) {
            let more: Vec<Cell> = more.into_iter().filter(free).collect();
            cells.extend(more);
        }
    };
    for (k, decl) in sequences.iter().enumerate().filter(|(k, _)| *k != own) {
        let named = |mut c: Cell| {
            if c.name.is_empty() {
                c.name = decl.name.to_string();
            }
            c
        };
        beside(&decl.name, of(k).map(named).collect());
    }
    for f in &parent.fields {
        let name = field_name(schema, parent, f);
        beside(&name, field(schema, parent, f).into_iter().collect());
    }
    Some(cells)
}

/// The cell of `item`'s field `f`, where that has a span.
fn field(schema: &Schema, item: &Item, f: &Field) -> Option<Cell> {
    let [value, ..] = part_texts(schema, item, f);
    Some(Cell {
        name: field_name(schema, item, f),
        texts: vec![value],
        span: f.span?,
        driver: f.driver,
        part: None,
        line: 0,
    })
}

fn element(decl: &SeqDecl, n: usize, e: &Element) -> Cell {
    let value = match &decl.element {
        ElementType::Name(names) => {
            (names.get(usize::from(e.value))).map_or_else(|| "?".to_owned(), |v| v.to_string())
        }
        of => of.figure(e.value),
    };
    Cell {
        name: decl.names.get(n).map_or(String::new(), |n| n.to_string()),
        texts: vec![value],
        span: e.cell,
        driver: None,
        part: None,
        line: 0,
    }
}

/// The item its kind is read as (`KindDecl::read_as`), whose cells and sequences a card shows.
pub fn read_as<'a>(
    schema: &Schema,
    items: &'a BTreeMap<Id, Item>,
    item: &Item,
) -> Option<&'a Item> {
    let kind = |k: &KindDecl| schema.kind_id(k.read_as.as_ref()?);
    let kind = kind(schema.kind(item.id.kind)?)?;
    let parent = item.parent.filter(|p| p.kind == kind);
    items.get(&parent.unwrap_or(Id::new(kind, item.id.anchor)))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use escapement_tickwave_decode::HostOptions;
    use escapement_tickwave_decode::recipe::{Binding, Recipe};
    use escapement_tickwave_view::{Cache, Recording};

    use super::*;

    /// Every item of fixture `name` as `decoder` reads it from `inputs`, and what reads it.
    pub(crate) fn decoded(name: &str, recipe: &str) -> Binding {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/decoders");
        let file = std::fs::read(format!("{dir}/{name}.tickwave")).unwrap();
        let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap());
        let every = [Span {
            start: Tick::MIN,
            end: Tick::MAX,
        }];
        let registry = escapement_tickwave_decoders::recipe::registry();
        let recipe = Recipe::parse(recipe).unwrap();
        let mut bound = (recipe.bind(&registry, &rec, &every, HostOptions::default())).unwrap();
        while bound.host.step().unwrap() {}
        bound
    }

    /// An analysis `id` of `decoder` that reads `inputs`.
    pub(crate) fn analysis(id: &str, decoder: &str, inputs: &str) -> String {
        format!(
            "[[decode]]\nid = \"{id}\"\ndecoder = \"{decoder}\"\nversion = 1\ninputs = {{ {inputs} }}\n"
        )
    }

    /// The cells of the item of analysis `a` whose kind and heading these are, the first of them:
    /// each one's line where it isn't the first, name and fullest text, and where it lies from the
    /// item's start.
    fn read(bound: &Binding, a: usize, kind: &str, heading: &str) -> Vec<String> {
        let a = bound.analyses[a].id;
        let schema = &bound.host.definition(a).schema;
        let (items, labels) = (bound.host.store(a).items(), Labels::default());
        let of = |i: &&Item| {
            schema.kind(i.id.kind).is_some_and(|k| k.name == kind)
                && super::heading(schema, &labels, items, i) == heading
        };
        let item = (items.values().find(of)).unwrap_or_else(|| panic!("no {kind} {heading:?}"));
        let c = cells(schema, &labels, items, item);
        let mut out: Vec<String> = (c.cells.iter())
            .map(|c| {
                let line = "| ".repeat(c.line);
                let (from, to) = (c.span.start - item.start, c.span.end - item.start);
                format!("{line}{}: {} {from}..{to}", c.name, c.texts[0])
            })
            .collect();
        out.extend((c.more > 0).then(|| format!("{} more", c.more)));
        out
    }

    /// A frame runs from rise to rise and the packet it is read by from fall to fall: its cells are
    /// that packet's, the first from before the frame, and not the next one's that begins in it.
    #[test]
    fn a_frame_reads_as_its_packet() {
        let wires = "TCKC = \"TCKC\", TMSC = \"TMSC\"";
        let bound = decoded("cjtag", &analysis("c", "cjtag", wires));
        let cells = read(&bound, 0, "frame", "3 packets");
        assert_eq!(
            cells,
            ["ntdi: 1 -75..75", "tms: 1 75..225", "tdo: 1 225..375"]
        );
        // A part that nothing says more of is its one cell.
        assert_eq!(
            read(&bound, 0, "tdo", "TDO packet"),
            ["tdo: TDO packet 0..151"]
        );
    }

    /// A request is its eight bits by name, its first from before the item. What was refused reads
    /// as the transfer it was refused in.
    #[test]
    fn an_swd_request_is_its_bits_and_a_fault_its_transfer() {
        let wires = "SWCLK = \"SWCLK\", SWDIO = \"SWDIO\"";
        let bound = decoded("swd-wait-runs", &analysis("w", "swd", wires));
        assert_eq!(
            read(&bound, 0, "request", "Request")[..3],
            ["start: 1 -500..0", "APnDP: 1 0..1000", "RnW: 1 1000..2000"]
        );
        // Read a clock after the request, and the parity a clock after the data.
        assert_eq!(
            read(&bound, 0, "ack", "Turnaround and acknowledge: WAIT"),
            [
                "trn:  -1000..0",
                ": 0 0..1000",
                ": 1 1000..2000",
                ": 0 2000..3000"
            ]
        );
        let data = read(&bound, 0, "data", "Data and parity");
        assert_eq!(data.len(), 33);
        assert_eq!(data[31..], [": 0 30000..31000", "parity: 0 31000..32000"]);
        let refused = |ack: &str, end: [u32; 2]| {
            [
                "request: 0x8B -500..7000".to_owned(),
                "trn:  7000..8000".to_owned(),
                format!("ack: {ack} 8000..11000"),
                format!("trn2:  11000..{}", end[0]),
                format!("idle:  {}..{}", end[0], end[1]),
            ]
        };
        let fault = read(&bound, 0, "fault", "FAULT to a write AP 0x04");
        assert_eq!(fault, refused("FAULT", [12_000, 12_500]));
    }

    /// Of the errors of the buses: a byte's its bits, a missing answer the address, and a wrong
    /// PEC its whole message.
    #[test]
    fn an_error_reads_as_what_it_happened_to() {
        let bound = decoded("uart", &analysis("rx", "uart", "line = \"TX\""));
        let framing = read(&bound, 0, "framing", "Framing error");
        assert_eq!(
            framing[1..],
            ["data: 0x81 8680..78125", "stop: wrong 78125..86805"]
        );
        let bus = "SCL = \"SCL\", SDA = \"SDA\"";
        let bound = decoded("i2c", &analysis("bus", "i2c", bus));
        assert_eq!(
            read(&bound, 0, "no-answer", "No answer from 0x2C"),
            [
                "address: 0x2C 0..17500",
                "direction: Write 17500..20000",
                "ack: NACK 20000..22500"
            ]
        );
        let stacked = "transfers = { analysis = \"bus\" }";
        let both = analysis("bus", "i2c", bus) + &analysis("s", "smbus", stacked);
        let bound = decoded("smbus", &both);
        assert_eq!(
            read(&bound, 1, "wrong-pec", "Wrong PEC"),
            [
                "command: command 0x0D -375000..-285000",
                "data: data 0x005F -180000..0",
                "pec: PEC 0x42, should be 0xFC 0..90000",
                "| wrong-pec: Wrong PEC 0..90000"
            ]
        );
    }

    /// An I2C transfer's own fields are where it starts and ends, and what lies between are its
    /// parts. SPI's two directions lie over each other, a line each, and a long transaction's cut
    /// keeps the start of both.
    #[test]
    fn parts_fill_what_the_fields_leave_and_those_side_by_side_are_a_line_each() {
        let bound = decoded(
            "i2c",
            &analysis("bus", "i2c", "SCL = \"SCL\", SDA = \"SDA\""),
        );
        assert_eq!(
            read(&bound, 0, "transfer", "START byte, 0 bytes"),
            [
                "start:  0..1250",
                "address: START byte, NACK 1250..23750",
                "ended by: repeated START 23750..26250"
            ]
        );
        let wires = "SCK = \"SCK\", MOSI = \"MOSI\", MISO = \"MISO\"";
        let with_select = analysis("f", "spi", &format!("{wires}, CS = \"CS\""));
        let bound = decoded("spi", &with_select);
        assert_eq!(
            read(&bound, 0, "transaction", "0x9F, 1 byte"),
            [
                "mosi: 0x9F 0..8000",
                "mosi: mosi 8000..11000",
                "| miso: 0x00 0..8000",
                "| miso: miso 8000..11000",
                "| | left-over: 3 bits left over 8000..11000"
            ]
        );
        let long = read(&bound, 0, "transaction", "0x03, 217 bytes");
        assert_eq!(long.iter().filter(|c| c.starts_with("mosi")).count(), 32);
        assert_eq!(long.iter().filter(|c| c.starts_with("| miso")).count(), 32);
        assert_eq!(long[64..], ["370 more"]);
    }
}
