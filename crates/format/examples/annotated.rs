//! Writes recordings whose bundled sidecars show what a reader keeps, leaves out and names
//! (FORMAT.md, "Annotations"; ANNOTATIONS.md): for `web/scripts/answers.ts`, which records what a
//! build answers of them. Run from the repository:
//!
//!     cargo run -p escapement-tickwave-format --example annotated -- DIRECTORY
//!
//! Each is one recording, two digital channels over 1 ms, with another sidecar. Its generators are
//! `beta`, whose lines fill several parts, and `alpha`, whose file the hand-written one includes
//! after `beta`'s. `main` says what each sidecar holds.

use std::collections::BTreeMap;
use std::path::PathBuf;

use escapement_tickwave_format::bundle::{bundle, bundle_payload};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{
    ContentId, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::record::{self, Kind};
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

const LENGTH: i64 = 1_000_000;
const HAND: &str = "rec.annotations.toml";
const BETA: &str = "rec.b.jsonl";
const ALPHA: &str = "rec.a.jsonl";

type Files = BTreeMap<String, String>;

fn plain() -> Vec<u8> {
    let channel = |name: &str| {
        DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
            .with_source_name(name.to_lowercase())
    };
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let declaration = Declaration::new(
        timebase,
        vec![channel("CLK"), channel("DIO")],
        vec![SourceHeader::new(
            SourceFormat::Other("annotated".into()),
            timebase,
        )],
    )
    .with_overview_shift(10);
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    for i in 1..400 {
        w.edge(0, 2_500 * i).unwrap();
        if i % 3 == 0 {
            w.edge(1, 2_500 * i + 700).unwrap();
        }
    }
    let mut out = w.take_output();
    let finish = Finish::default();
    out.extend(w.finish(LENGTH, &[LENGTH; 2], finish).unwrap().tail);
    out
}

/// Text that compresses to about half, so the parts lie past what a reader reads first.
fn text(seed: u64) -> String {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut word = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        format!("{x:016x}")
    };
    (0..6).map(|_| word()).collect()
}

/// `n` lines of a generator, `x/0` on, one every `every` ticks from `from`.
fn lines(n: i64, from: i64, every: i64) -> Vec<String> {
    (0..n)
        .map(|i| {
            let start = from + every * i;
            let kind = if i % 2 == 0 { "read" } else { "write" };
            serde_json::json!({
                "id": format!("x/{i}"), "start": start, "end": start + every / 2, "channels": ["DIO"],
                "kind": kind, "label": format!("item {i}"),
                "text": text(i as u64 + from as u64), "values": {"n": i.to_string()},
            })
            .to_string()
        })
        .collect()
}

/// A generator's first line, of minor version `minor`, for the recording `id`, and `lines`.
fn generated(source: &str, minor: &str, id: ContentId, lines: &[String]) -> String {
    let mut out = format!(
        "{{\"format\":\"tickwave-annotations/1{minor}\",\"source\":\"{source}\",\"recording_id\":\"{id}\",\
         \"role\":[{{\"name\":\"{source}_paints\",\"label\":\"{source} paints\"}}]}}\n"
    );
    for l in lines {
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// A hand-written file of minor version `minor` including `include`, then `rest`.
fn hand(minor: &str, id: ContentId, include: &[&str], rest: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1{minor}\"\nrecording_id = \"{id}\"\ninclude = {include:?}\n{rest}"
    )
}

/// `file` with its bundle record swapped for one of `files`, its parts kept: what no writer
/// writes, but a reader may meet.
fn swapped(file: &[u8], files: &Files) -> Vec<u8> {
    let footer = Footer::parse_file(file).unwrap();
    let (at, _) = footer.bundle.unwrap();
    let mut out = file[..at as usize].to_vec();
    record::write(
        &mut out,
        Kind::Bundle,
        &[&bundle_payload(files, 3).unwrap()],
    );
    let len = (out.len() as u64 - at) as u32;
    let start = footer.trailer.footer_offset as usize;
    let mut payload = file[start + record::PAYLOAD_AT..]
        [..footer.trailer.footer_len as usize - record::FRAMING]
        .to_vec();
    let top = 8 + u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
    payload[top + 8..top + 12].copy_from_slice(&len.to_le_bytes());
    record::write_footer(
        &mut out,
        0,
        &payload,
        escapement_tickwave_format::header::Preamble::stating(&[], &[]),
    );
    out
}

fn main() {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("the directory to write into"),
    );
    let plain = plain();
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let other = format!("blake3:{}", "0".repeat(64)).parse().unwrap();
    let write = |name: &str, bytes: Vec<u8>| {
        std::fs::write(dir.join(format!("{name}.tickwave")), &bytes).unwrap();
        println!("{name}.tickwave: {} bytes", bytes.len());
    };
    let bundled = |files: &Files| bundle(&plain, &footer, files.clone(), 3).unwrap();
    let files = |hand: String, generated: &[(&str, String)]| -> Files {
        let mut out = Files::from([(HAND.to_owned(), hand)]);
        out.extend(generated.iter().map(|(n, t)| ((*n).to_owned(), t.clone())));
        out
    };
    let whole = |s: &str| s.to_owned();

    // Lines that break a rule, repeat an id within a part and from an earlier one, or start past
    // the length, among 2,400 that don't; refs to the first part's lines and the last's, to a
    // line left out, to an id given twice and to nothing.
    let mut beta = lines(2_400, 1_000, 400);
    for (at, line) in [
        (5, r#"{"id":"broken/colour","start":3000,"colour":"red"}"#),
        (
            9,
            r#"{"id":"x/3","start":4400,"label":"again, a line after"}"#,
        ),
        (20, r#"{"start":9000}"#),
        (21, r#"{"id":7,"start":9100}"#),
        (22, r#"{"id":"has space","start":9200}"#),
        (30, r#"{"id":"past","start":1000001}"#),
        (31, r#"{"id":"past","start":12500,"label":"within"}"#),
        (32, r#"{"id":"cut","start":999000,"end":1000900}"#),
        (40, r#"{"id":"nowhere","start":16000,"channels":["NRST"]}"#),
        (41, r#"{"id":"nowhere","start":16100}"#),
        (
            1_900,
            r#"{"id":"x/4","start":761000,"label":"again, parts after"}"#,
        ),
        (
            1_901,
            r#"{"id":"painted","start":761200,"end":761300,"channels":["DIO"],"paint":"beta_paints"}"#,
        ),
        (
            1_902,
            r#"{"id":"unpainted","start":761300,"end":761400,"channels":["DIO"],"paint":"nobody"}"#,
        ),
        (
            2_402,
            r#"{"id":"last","start":965000,"end":965100,"kind":"read","label":"the last"}"#,
        ),
    ] {
        beta.insert(at, whole(line));
    }
    let mut alpha = lines(700, 200_000, 100);
    alpha.push(whole(r#"{"id":"x/3","start":270100}"#));
    alpha.push(whole(
        r#"{"id":"broken","start":270200,"measure":{"channel":"CLK"}}"#,
    ));
    let refs = r#"
[view]
channels = ["DIO"]
start = "100us"
end = "400us"

[[role]]
name = "third"
label = "third"

[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWCLK = "CLK", SWDIO = "DIO" }

[[annotation]]
id = "early"
ref = "beta/x/2"
label = "followed"

[[annotation]]
id = "plain"
start = "5 us"
end = 6000
channels = ["CLK"]
values = { a = "1" }

[[annotation]]
id = "item"
ref = "wire/transfer/30000"

[[annotation]]
id = "late"
ref = "beta/last"

[[annotation]]
id = "twice"
ref = "beta/x/4"

[[annotation]]
id = "to-broken"
ref = "beta/nowhere"

[[annotation]]
id = "to-nothing"
ref = "beta/none"

[[annotation]]
id = "other"
ref = "alpha/x/3"
start = 5

[[annotation]]
id = "alphas"
ref = "alpha/x/3"

[[annotation]]
id = "off"
start = 7
channels = ["NRST"]

[[annotation]]
id = "last-item"
ref = "wire/transfer/40000"
label = "an alias after it all"
"#;
    let both = [BETA, ALPHA];
    let parts = bundled(&files(
        hand(".1", id, &both, refs),
        &[
            (BETA, generated("beta", "", id, &beta)),
            (ALPHA, generated("alpha", "", id, &alpha)),
        ],
    ));
    write("parts", parts.clone());

    // A later minor version: a key more in the first part's lines, another in the last's, one in a
    // line left out as a repeat alone, and one in the hand-written file and in a first line.
    let mut later = lines(1_200, 1_000, 800);
    let with = |line: &str, key: &str| line.replacen('{', &format!("{{\"{key}\":\"1\","), 1);
    for i in [0, 3, 10] {
        later[i] = with(&later[i], "confidence");
    }
    let n = later.len();
    later[n - 1] = with(&later[n - 1], "weight");
    later.insert(20, with(r#"{"id":"x/1","start":17000}"#, "repeated"));
    later.insert(
        21,
        with(
            r#"{"id":"wrong","start":17000,"channels":["NRST"]}"#,
            "broken",
        ),
    );
    later.insert(
        22,
        whole(r#"{"id":"m","start":17100,"end":17200,"measure":{"channel":"CLK","what":"skew"}}"#),
    );
    let mut files_later = files(
        hand(
            ".9",
            id,
            &both,
            "[[chart]]\nid = \"c\"\n[[annotation]]\nid = \"p\"\nstart = 5\nshape = \"round\"\n",
        ),
        &[
            (BETA, generated("beta", ".9", id, &later)),
            (ALPHA, generated("alpha", "", id, &alpha)),
        ],
    );
    let beta_later = files_later.get_mut(BETA).unwrap();
    *beta_later = with(beta_later, "made_by");
    write("later", bundled(&files_later));

    // A generator file for another recording: every line of it is left out, those of a later
    // version among them, and the other generator's stay.
    write(
        "other-recording",
        bundled(&files(
            hand(
                "",
                id,
                &both,
                "[[annotation]]\nid = \"r\"\nref = \"beta/x/2\"\n[[annotation]]\nid = \"s\"\nref = \"alpha/x/2\"\n",
            ),
            &[
                (BETA, generated("beta", ".9", other, &later)),
                (ALPHA, generated("alpha", "", id, &alpha)),
            ],
        )),
    );

    // No generator's file, and so no part.
    write(
        "hand-only",
        bundled(&files(
            hand(
                "",
                id,
                &[],
                "[[annotation]]\nid = \"a\"\nstart = 5\n[[annotation]]\nid = \"b\"\nref = \"beta/x/2\"\n[[annotation]]\nid = \"a\"\nstart = 6\n",
            ),
            &[],
        )),
    );

    // Persistence views over an annotation's span: a generated one's that a ref names too, one's
    // that none does, a hand-written one's and nobody's.
    let view = |name: &str, span: &str| {
        format!(
            "[[persistence]]\nid = \"{name}\"\nanchor = \"CLK:rise\"\naround = \"-1us..1us\"\nspan = \"@{span}\"\ntraces = [{{ channel = \"DIO\" }}]\n"
        )
    };
    let views = [
        whole(
            "[[annotation]]\nid = \"h\"\nstart = 5\nend = 9000\n[[annotation]]\nid = \"r\"\nref = \"beta/x/2\"\n",
        ),
        view("named", "beta/x/2"),
        view("unnamed", "beta/x/8"),
        view("by-hand", "h"),
        view("nobody", "beta/none"),
    ];
    let short = lines(900, 1_000, 800);
    write(
        "views",
        bundled(&files(
            hand(".3", id, &[BETA], &views.concat()),
            &[(BETA, generated("beta", "", id, &short))],
        )),
    );

    // Bundles no writer writes, over the parts of the first.
    let swap = |name: &str, edit: &dyn Fn(&mut Files)| {
        let mut f = files(
            hand(".1", id, &both, refs),
            &[
                (BETA, generated("beta", "", id, &[])),
                (ALPHA, generated("alpha", "", id, &[])),
            ],
        );
        edit(&mut f);
        write(name, swapped(&parts, &f));
    };
    swap("two-files", &|f| {
        f.insert("rec.z.jsonl".into(), generated("beta", "", id, &[]));
    });
    swap("no-file", &|f| {
        f.remove(ALPHA);
    });
    swap("crowd", &|f| {
        for i in 0..256 {
            f.insert(
                format!("{i}.jsonl"),
                generated(&format!("g{i}"), "", id, &[]),
            );
        }
    });
    swap("two-tomls", &|f| {
        f.insert("second.toml".into(), hand("", id, &[], ""));
    });
    swap("no-toml", &|f| {
        f.remove(HAND);
    });
    swap("toml-cut", &|f| {
        f.insert(
            HAND.into(),
            whole("format = \"tickwave-annotations/1\"\n[[annotation"),
        );
    });
    swap("toml-shape", &|f| {
        f.insert(HAND.into(), hand("", id, &both, "annotation = 3\n"));
    });
    swap("toml-integer", &|f| {
        f.insert(
            HAND.into(),
            hand(
                "",
                id,
                &both,
                "[[annotation]]\nid = \"a\"\nstart = 9007199254740993\n",
            ),
        );
    });
    swap("toml-float", &|f| {
        f.insert(
            HAND.into(),
            hand("", id, &both, "[[annotation]]\nid = \"a\"\nstart = 5.0\n"),
        );
    });
    swap("unlisted", &|f| {
        f.insert(HAND.into(), hand("", id, &[ALPHA, "rec.gone.jsonl"], ""));
    });
    swap("stray", &|f| {
        f.insert("notes.txt".into(), whole("not a generator's file\n"));
    });
    swap("key-unknown", &|f| {
        f.insert(
            BETA.into(),
            with(&generated("beta", "", id, &[]), "made_by"),
        );
    });
    swap("key-huge", &|f| {
        f.insert(
            BETA.into(),
            generated("beta", "", id, &[]).replacen('{', "{\"made_by\":1e999,", 1),
        );
    });
}
