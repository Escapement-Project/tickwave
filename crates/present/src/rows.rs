//! Which rows a view has from top to bottom, before any has a height: its channels, and its
//! decoders with the wires they read. Decoders that share a wire stand as one group under one set
//! of wires. The web's (`web/src/rows.ts`) is held to the same table, testdata/view/rows.json.

use escapement_tickwave_decode::recipe::{Input, Recipe};
use escapement_tickwave_decode::{Definition, Schema};

/// Which of `schema`'s bits rows draws the parts and bits of the items in its row `row`
/// (`Analysis::bits`). None too for a row of summaries that hold none, such as a clock's bursts.
pub fn bits_row(schema: &Schema, row: usize) -> Option<usize> {
    let mut kinds = schema.kinds.iter().filter(|k| k.row == row);
    let bare = kinds.all(|k| k.summary && k.sequences.is_empty());
    schema.bits_row(row).filter(|_| !bare)
}

/// What the rows are laid out by, of an analysis.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Analysis {
    /// The analysis it is stacked on, by its place; None for one that reads wires.
    pub over: Option<usize>,
    /// The channels it reads itself, by their places, in its ports' order.
    pub wires: Vec<usize>,
    /// Which of its bits rows draws the items of each of its rows, a row at a time: as long as it
    /// has rows, and all None for one that is stacked.
    pub bits: Vec<Option<usize>>,
    /// The row that stands for it (`Schema::lead`).
    pub lead: usize,
    /// Whether one that is hidden shares its wires (`without`): they keep their rows, though it is
    /// alone on them.
    pub shares: bool,
}

impl Analysis {
    /// One of `schema` that is stacked on `over`, or reads `wires`.
    pub fn of(schema: &Schema, over: Option<usize>, wires: Vec<usize>) -> Self {
        let rows = schema.kinds.iter().map(|k| k.row + 1).max().unwrap_or(1);
        let bits = |row| bits_row(schema, row).filter(|_| over.is_none());
        Self {
            over,
            wires,
            bits: (0..rows).map(bits).collect(),
            lead: schema.lead.min(rows - 1),
            shares: false,
        }
    }
}

/// `analyses` as the rows are laid out while those of `hidden` have none. No other row goes with
/// theirs: a wire nothing else reads stands as a channel, and one stacked on them stands on what they
/// stand on, or reads their wires. Each keeps its place. A page that cites an item of one shows it, so it isn't among `hidden`.
pub fn without(analyses: &[Analysis], hidden: &[usize]) -> Vec<Analysis> {
    let mut out = analyses.to_vec();
    for (a, of) in out.iter_mut().enumerate() {
        if hidden.contains(&a) {
            // Reading nothing and on nothing, it is in no group.
            (of.over, of.wires) = (None, vec![]);
            continue;
        }
        while let Some(under) = of.over.filter(|u| hidden.contains(u)) {
            of.over = analyses[under].over;
            for w in &analyses[under].wires {
                if !of.wires.contains(w) {
                    of.wires.push(*w);
                }
            }
        }
        let shared = |h: &usize| {
            let wires = &analyses[root(analyses, *h)].wires;
            wires.iter().any(|w| of.wires.contains(w))
        };
        of.shares = hidden.iter().any(shared);
    }
    out
}

/// The channels that the analysis `id` of `recipe` reads itself, in the order of the ports of its
/// decoder, `def`, each as `channel` places it by its name.
pub fn wires(
    recipe: &Recipe,
    id: &str,
    def: &Definition,
    channel: impl Fn(&str) -> Option<usize>,
) -> Vec<usize> {
    let table = recipe.analyses.iter().find(|a| a.id == id);
    let mut wires: Vec<(Option<usize>, usize)> = (table.iter().flat_map(|a| &a.inputs))
        .filter_map(|(port, input)| match input {
            Input::Channel(name) => {
                let at = def.ports.iter().position(|p| p.name == *port);
                Some((at, channel(name)?))
            }
            Input::Analysis(_) => None,
        })
        .collect();
    wires.sort_by_key(|&(at, _)| at);
    wires.into_iter().map(|(_, channel)| channel).collect()
}

/// What a view has at one level: each is moved among the others as a whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Top {
    /// A channel no decoder reads.
    Channel(usize),
    /// Analyses that share wires, near or far, each after the one it is stacked on.
    Group(Vec<usize>),
}

/// What the reader has open, and where the view is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Open {
    /// The analyses whose every row shows.
    pub analyses: Vec<usize>,
    /// The channels hidden, by their places.
    pub hidden: Vec<usize>,
    /// Whether the wires show whatever is folded, as they do in a page's article.
    pub wires: bool,
    /// The item a page cites, by its analysis and row: its group shows that row, the wires it was
    /// read from and its bits, and one line for the rest.
    pub cited: Option<(usize, usize)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Channel(usize),
    /// A channel its group's decoders read.
    Wire(usize),
    /// Row `row` of `analysis`'s track, beside its name. `depth` is how many analyses it stands on.
    Decoder {
        analysis: usize,
        row: usize,
        depth: usize,
    },
    /// Another row of the track of the decoder above.
    Track {
        analysis: usize,
        row: usize,
    },
    /// The analysis's bits row `bits`.
    Bits {
        analysis: usize,
        bits: usize,
    },
    /// What the cited item's group has besides: its other analyses and wires.
    More {
        analyses: Vec<usize>,
        wires: Vec<usize>,
    },
}

/// The wire analysis `a` stands on, itself where it reads the wires.
fn root(analyses: &[Analysis], mut a: usize) -> usize {
    while let Some(under) = analyses[a].over {
        a = under;
    }
    a
}

/// The view's `channels` in the recording's order, and its groups, each at the place of its first
/// wire. Every wire of `analyses` is one of the channels.
pub fn tops(channels: usize, analyses: &[Analysis]) -> Vec<Top> {
    // The group each channel is of, and each group's wire analyses.
    let mut of: Vec<Option<usize>> = vec![None; channels];
    let mut groups: Vec<Vec<usize>> = vec![];
    for (a, analysis) in analyses.iter().enumerate() {
        if analysis.over.is_some() {
            continue;
        }
        let g = groups.len();
        groups.push(vec![a]);
        for &w in &analysis.wires {
            // Every group it shares a wire with becomes a part of its own.
            if let Some(from) = of[w].filter(|&from| from != g) {
                let moved = std::mem::take(&mut groups[from]);
                groups[g].extend(moved);
                of.iter_mut()
                    .filter(|o| **o == Some(from))
                    .for_each(|o| *o = Some(g));
            }
            of[w] = Some(g);
        }
    }
    let mut out = vec![];
    for (c, g) in of.iter().enumerate() {
        match *g {
            None => out.push(Top::Channel(c)),
            Some(g) if of[..c].contains(&Some(g)) => {}
            Some(g) => {
                groups[g].sort_unstable();
                let mut all = vec![];
                groups[g]
                    .iter()
                    .for_each(|&r| stacked(analyses, r, &mut all));
                out.push(Top::Group(all));
            }
        }
    }
    out
}

/// `a`, and each analysis that stands on it after the one it stands on, onto `out`.
fn stacked(analyses: &[Analysis], a: usize, out: &mut Vec<usize>) {
    out.push(a);
    for (over, analysis) in analyses.iter().enumerate() {
        if analysis.over == Some(a) {
            stacked(analyses, over, out);
        }
    }
}

impl Top {
    /// Its rows, with `open` as the reader has it.
    pub fn rows(&self, analyses: &[Analysis], open: &Open) -> Vec<Row> {
        let group = match self {
            Self::Channel(c) if open.hidden.contains(c) => return vec![],
            Self::Channel(c) => return vec![Row::Channel(*c)],
            Self::Group(all) => all,
        };
        let mut wires = vec![];
        for &w in group.iter().flat_map(|&a| &analyses[a].wires) {
            if !wires.contains(&w) && !open.hidden.contains(&w) {
                wires.push(w);
            }
        }
        if let Some((a, row)) = open.cited.filter(|(a, _)| group.contains(a)) {
            return cited(analyses, group, &wires, a, row);
        }
        let one = |a: usize| track(analyses, a, open.analyses.contains(&a));
        let shown = wires.into_iter().map(Row::Wire);
        match group[..] {
            // Alone on its wires, they fold away under it.
            [a] if !open.wires && !analyses[a].shares => {
                let mut rows = one(a);
                if open.analyses.contains(&a) {
                    rows.splice(1..1, shown);
                }
                rows
            }
            _ => shown.chain(group.iter().flat_map(|&a| one(a))).collect(),
        }
    }
}

/// The analysis that opens by itself as a view's first come, of its `rows` with none open: the
/// topmost, where they have no trace in sight.
pub fn opens_first(rows: &[Row]) -> Option<usize> {
    let mut first = None;
    for row in rows {
        match row {
            Row::Channel(_) | Row::Wire(_) => return None,
            Row::Decoder { analysis, .. } => first = first.or(Some(*analysis)),
            Row::Track { .. } | Row::Bits { .. } | Row::More { .. } => {}
        }
    }
    first
}

/// How many analyses `a` stands on.
pub fn depth(analyses: &[Analysis], a: usize) -> usize {
    std::iter::successors(analyses[a].over, |&u| analyses[u].over).count()
}

/// The rows of `a`'s track: the one that stands for it, and where it is `open`, the others in
/// their order and its bits.
fn track(analyses: &[Analysis], a: usize, open: bool) -> Vec<Row> {
    let of = &analyses[a];
    let lead = Row::Decoder {
        analysis: a,
        row: of.lead,
        depth: depth(analyses, a),
    };
    if !open {
        return vec![lead];
    }
    let others = (0..of.bits.len()).filter(|&row| row != of.lead);
    let mut bits: Vec<usize> = of.bits.iter().flatten().copied().collect();
    bits.sort_unstable();
    bits.dedup();
    std::iter::once(lead)
        .chain(others.map(|row| Row::Track { analysis: a, row }))
        .chain(bits.into_iter().map(|bits| Row::Bits { analysis: a, bits }))
        .collect()
}

/// The rows of a `group` around a cited item in row `row` of `a`, of its `wires` those `a` was
/// read from.
fn cited(
    analyses: &[Analysis],
    group: &[usize],
    wires: &[usize],
    a: usize,
    row: usize,
) -> Vec<Row> {
    let own = &analyses[root(analyses, a)].wires;
    let (near, far): (Vec<usize>, Vec<usize>) = wires.iter().partition(|w| own.contains(w));
    let others: Vec<usize> = group.iter().copied().filter(|&o| o != a).collect();
    let mut rows: Vec<Row> = near.into_iter().map(Row::Wire).collect();
    rows.push(Row::Decoder {
        analysis: a,
        row,
        depth: 0,
    });
    let bits = analyses[a].bits.get(row).copied().flatten();
    rows.extend(bits.map(|bits| Row::Bits { analysis: a, bits }));
    if !others.is_empty() {
        rows.push(Row::More {
            analyses: others,
            wires: far,
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// A clock's bursts hold nothing to draw under them, and what a UART measured of the rate isn't
    /// among its bytes. SPI names a row for each of its lines.
    #[test]
    fn only_rows_with_something_in_them_have_a_bits_row() {
        let registry = escapement_tickwave_decoders::recipe::registry();
        let rows = |decoder: &str| -> Vec<Option<usize>> {
            let entry = registry.find(decoder, 1).unwrap();
            let schema = &entry.definition().schema;
            let rows = schema.kinds.iter().map(|k| k.row + 1).max().unwrap();
            (0..rows).map(|row| bits_row(schema, row)).collect()
        };
        assert_eq!(rows("clock"), [None, None]);
        assert_eq!(rows("uart"), [None, Some(0), Some(0)]);
        assert_eq!(rows("spi"), [None, Some(0), Some(1), None, None]);
    }

    /// A table's inputs come in any order, as a sidecar has them by their names.
    #[test]
    fn a_decoders_wires_are_in_its_ports_order() {
        let registry = escapement_tickwave_decoders::recipe::registry();
        let inputs = "CS = \"S\", MISO = \"I\", MOSI = \"O\", SCK = \"C\"";
        let table = crate::cells::tests::analysis("bus", "spi", inputs);
        let recipe = Recipe::parse(&table).unwrap();
        let def = registry.find("spi", 1).unwrap().definition();
        let names = ["S", "I", "O", "C"];
        let place = |name: &str| names.iter().position(|n| *n == name);
        let read = wires(&recipe, "bus", def, place);
        assert_eq!(read.iter().map(|&w| names[w]).collect::<String>(), "CSOI");
        assert!(wires(&recipe, "other", def, place).is_empty());
    }

    fn places(v: &Value) -> Vec<usize> {
        let all = v.as_array().into_iter().flatten();
        all.map(|n| n.as_u64().unwrap() as usize).collect()
    }

    fn analysis(v: &Value) -> Analysis {
        let place = |v: &Value| v.as_u64().map(|n| n as usize);
        Analysis {
            over: place(&v["over"]),
            wires: places(&v["wires"]),
            bits: v["bits"].as_array().unwrap().iter().map(place).collect(),
            lead: place(&v["lead"]).unwrap_or(0),
            shares: false,
        }
    }

    fn said(row: &Row) -> Value {
        match row {
            Row::Channel(c) => json!(["channel", c]),
            Row::Wire(c) => json!(["wire", c]),
            Row::Decoder {
                analysis,
                row,
                depth,
            } => json!(["decoder", analysis, row, depth]),
            Row::Track { analysis, row } => json!(["track", analysis, row]),
            Row::Bits { analysis, bits } => json!(["bits", analysis, bits]),
            Row::More { analyses, wires } => json!(["more", analyses, wires]),
        }
    }

    fn rows_in(table: &Value, case: &Value) -> Vec<Row> {
        let view = &table["views"][case["view"].as_str().unwrap()];
        let all = view["analyses"].as_array().unwrap();
        let analyses: Vec<Analysis> = all.iter().map(analysis).collect();
        let analyses = without(&analyses, &places(&case["hidden_decoders"]));
        let cited = places(&case["cited"]);
        let open = Open {
            analyses: places(&case["open"]),
            hidden: places(&case["hidden"]),
            wires: case["wires"] == true,
            cited: (!cited.is_empty()).then(|| (cited[0], cited[1])),
        };
        let tops = tops(view["channels"].as_u64().unwrap() as usize, &analyses);
        tops.iter().flat_map(|t| t.rows(&analyses, &open)).collect()
    }

    /// The rows as testdata/view/rows.json gives them, which the web's are held to too.
    #[test]
    fn a_views_rows_are_those_of_the_shared_table() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/view/rows.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut failures = vec![];
        let mut check = |case: &Value, got: Value, want: &Value| {
            if got != *want {
                failures.push(format!("{}:\n  {got}\n  {want}", case["name"]));
            }
        };
        for case in table["cases"].as_array().unwrap() {
            let rows = rows_in(&table, case).iter().map(said).collect();
            check(case, Value::Array(rows), &case["rows"]);
        }
        for case in table["first"].as_array().unwrap() {
            check(
                case,
                json!(opens_first(&rows_in(&table, case))),
                &case["opens"],
            );
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
