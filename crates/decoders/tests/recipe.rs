//! Recipes: `[[decode]]` tables read and bound over a recording through the registry, against the
//! same analyses bound by hand, and every refusal.

#![cfg(feature = "recipe")]

use escapement_tickwave_decode::recipe::{self, Input, Recipe, RecipeError};
use escapement_tickwave_decode::{
    Host, HostOptions, InputSpec, Span, Tick, name, wire::WireSource,
};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_decoders::{adiv5, swd};
use escapement_tickwave_view::{Cache, Recording};
use std::sync::Arc;

fn all() -> Vec<Span> {
    vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }]
}

fn fixture() -> Arc<Recording> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/fixtures/identify-swd.tickwave");
    let file = std::fs::File::open(path).unwrap();
    Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap())
}

const SWD: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
settings = { turnaround = 1 }

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

#[test]
fn a_recipe_binds_what_code_binds_by_hand() {
    let rec = fixture();
    let r = Recipe::parse(SWD).unwrap();
    assert_eq!(r.analyses[0].label.as_deref(), Some("SWD"));
    assert_eq!(
        r.analyses[2].inputs,
        [("transfers".to_owned(), Input::Analysis("swd".to_owned()))]
    );
    let bound = r
        .bind(&registry(), &rec, &all(), HostOptions::default())
        .unwrap();
    let clock = rec.channel("SWCLK").unwrap();
    let names: Vec<_> = (bound.analyses.iter())
        .map(|a| {
            (
                bound.host.name(a.id).to_owned(),
                a.label.as_str(),
                a.timeline,
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            ("swd".to_owned(), "SWD", clock),
            ("adi".to_owned(), "ADIv5", clock),
            ("mem".to_owned(), "MEM-AP", clock),
        ],
        "in the order bound, each upstream first, named by the registry where the recipe gives no label; on the wire analysis's first channel's timeline"
    );
    let mut h = bound.host;
    h.run_until(|_| false).unwrap();
    let mut by_hand = Host::default();
    let data = rec.channel("SWDIO").unwrap();
    let s = by_hand
        .add(
            name("swd"),
            swd::factory(),
            InputSpec::Wire {
                source: Box::new(WireSource::new(rec.clone(), vec![clock, data]).unwrap()),
                local: None,
            },
            &[swd::turnaround(1)],
            all(),
        )
        .unwrap();
    let a = by_hand
        .add(
            name("adi"),
            adiv5::adi_factory(),
            InputSpec::Upstream(s),
            &[],
            all(),
        )
        .unwrap();
    let m = by_hand
        .add(
            name("mem"),
            adiv5::mem_factory(),
            InputSpec::Upstream(a),
            &[],
            all(),
        )
        .unwrap();
    by_hand.run_until(|_| false).unwrap();
    for (id, hand) in [("swd", s), ("adi", a), ("mem", m)] {
        let ours = h.index(id).unwrap();
        let items = |h: &Host, a| format!("{:?}", h.store(a).items());
        assert!(items(&h, ours) == items(&by_hand, hand), "{id}");
        assert!(h.store(ours).counts.closes > 0, "{id} decoded something");
    }
}

#[test]
fn every_rule_of_the_table_is_held_to() {
    let rec = fixture();
    let bind = |text: &str| -> Result<Host, RecipeError> {
        Ok(Recipe::parse(text)?
            .bind(&registry(), &rec, &[], HostOptions::default())?
            .host)
    };
    let wire = |extra: &str| {
        format!(
            "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\ninputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n{extra}"
        )
    };
    assert!(bind(&wire("")).is_ok());
    let refused = |text: &str| bind(text).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(matches!(bind("decode = 3"), Err(RecipeError::Table(_))));
    assert!(matches!(bind("[view]\n"), Err(RecipeError::Table(_))));
    assert!(refused("[[decode]").starts_with("the recipe: "), "not TOML");
    assert!(refused(&wire("colour = \"red\"")).contains("unknown field \"colour\""));
    let no_inputs = wire("").replace("inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n", "");
    assert!(
        refused(&no_inputs).contains("has no inputs"),
        "as a sidecar's table, it needs them"
    );
    assert!(
        refused(&wire("").replace("\"swd\"\ndecoder", "\"s w\"\ndecoder")).contains("whitespace")
    );
    assert!(refused(&format!("{}{}", wire(""), wire(""))).contains("id is used twice"));
    assert!(matches!(
        bind(&wire("").replace("version = 1", "version = 2")),
        Err(RecipeError::UnknownDecoder { .. })
    ));
    assert!(matches!(
        bind(&wire("").replace("SWDIO = \"SWDIO\"", "SWDIO = \"D9\"")),
        Err(RecipeError::NoChannel { .. })
    ));
    assert!(matches!(
        bind(&wire("").replace(", SWDIO = \"SWDIO\"", "")),
        Err(RecipeError::MissingPort { .. })
    ));
    assert!(matches!(
        bind(&wire("").replace("SWDIO = ", "TDO = \"SWDIO\", SWDIO = ")),
        Err(RecipeError::UnknownPort { .. })
    ));
    assert!(matches!(
        bind(&wire("settings = { turnaround = 9 }")),
        Err(RecipeError::Bind { .. })
    ));
    assert!(refused(&wire("settings = { turnaround = 1.5 }")).contains("setting turnaround"));
    let stacked = |inputs: &str| {
        format!(
            "{}[[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\ninputs = {inputs}\n",
            wire("")
        )
    };
    assert!(bind(&stacked("{ transfers = { analysis = \"swd\" } }")).is_ok());
    assert!(
        refused(&stacked("{ transfers = { analysis = \"jtag\" } }"))
            .contains("no [[decode]] table is \"jtag\"")
    );
    assert!(matches!(
        bind(&stacked("{ scans = { analysis = \"swd\" } }")),
        Err(RecipeError::UnknownPort { .. })
    ));
    assert!(matches!(
        bind(&stacked(
            "{ transfers = { analysis = \"swd\" }, SWCLK = \"SWCLK\" }"
        )),
        Err(RecipeError::OneUpstream { .. })
    ));
    let cycle = "[[decode]]\nid = \"a\"\ndecoder = \"adiv5\"\nversion = 1\ninputs = { transfers = { analysis = \"b\" } }\n\
                 [[decode]]\nid = \"b\"\ndecoder = \"adiv5\"\nversion = 1\ninputs = { transfers = { analysis = \"a\" } }\n";
    assert!(refused(cycle).contains("the analyses read each other in a cycle, a reads b reads a"));
    let missing = cycle.replace("{ analysis = \"a\" }", "{ analysis = \"x\" }");
    assert!(
        refused(&missing)
            .contains("decode \"b\": input \"transfers\": no [[decode]] table is \"x\""),
        "the analysis that names one missing, though another is first"
    );
    let analyses = |n: usize| -> String {
        (0..n)
            .map(|k| wire("").replace("id = \"swd\"", &format!("id = \"s{k}\"")))
            .collect()
    };
    assert!(Recipe::parse(&analyses(recipe::ANALYSES_AT_MOST)).is_ok());
    assert!(refused(&analyses(recipe::ANALYSES_AT_MOST + 1)).contains("more than"));
}

/// The recipes this crate ships read and name its decoders, and each preset is one of them, a stack
/// named for its analyses. The SWD preset decodes an SWD capture down to MEM-AP; the JTAG preset
/// binds over a JTAG capture without TDO, leaving that port out, and decodes its scans; the UART's
/// decodes each of a recording's two directions.
#[test]
fn the_shipped_recipes_read_and_the_presets_bind() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");
    let reg = registry();
    let mut files = vec![];
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let r = Recipe::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for a in &r.analyses {
            assert!(
                reg.find(&a.decoder, a.version).is_some(),
                "{path:?}: {}",
                a.decoder
            );
        }
        files.push(r);
    }
    assert_eq!(reg.presets.len(), 6);
    for p in &reg.presets {
        assert!(files.contains(&p.recipe), "{}", p.name);
        let analyses = &p.recipe.analyses;
        let labels: Vec<_> = (analyses.iter())
            .map(|a| a.label.clone().unwrap_or_default())
            .collect();
        let stacked = |a: &recipe::Analysis| matches!(a.inputs[..], [(_, Input::Analysis(_))]);
        if analyses.iter().any(stacked) {
            assert_eq!(labels.join(", "), p.name, "a preset is named for its stack");
            continue;
        }
        // Side by side, each on a channel of its own that its label names.
        assert_eq!(p.name, "UART, both directions");
        for (a, channel) in analyses.iter().zip(["TX", "RX"]) {
            assert_eq!(a.label.as_deref(), Some(&*format!("UART {channel}")));
            assert_eq!(a.inputs, [("line".into(), Input::Channel(channel.into()))]);
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (preset, file, decodes) in [
        (0, "web/fixtures/identify-swd", "mem"),
        (1, "web/fixtures/identify-jtag", "jtag"),
        (3, "testdata/decoders/uart", "uart-tx"),
        (3, "testdata/decoders/uart", "uart-rx"),
        (4, "testdata/decoders/smbus", "smbus"),
        (5, "testdata/decoders/flash", "flash"),
    ] {
        let file = std::fs::File::open(root.join(format!("{file}.tickwave"))).unwrap();
        let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap());
        let channels: Vec<String> = rec.channels().iter().map(|c| c.name.clone()).collect();
        let recipe = reg.presets[preset]
            .recipe
            .on_channels(&reg, &channels, |c| c);
        let mut h = recipe
            .bind(&reg, &rec, &all(), HostOptions::default())
            .unwrap()
            .host;
        h.run_until(|_| false).unwrap();
        let a = h.index(decodes).unwrap();
        assert!(h.store(a).counts.closes > 0, "{}", reg.presets[preset].name);
    }
}

/// ANNOTATIONS.md, "Decoding": a table whose decoder or major a reader lacks, or whose input or
/// setting it doesn't know, is left out and named, with what reads it, and the rest decode as they
/// do alone.
#[test]
fn a_table_that_doesnt_bind_is_left_out_with_what_reads_it_and_the_rest_decode() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    let file = std::fs::File::open(fixtures.join("identify-swd.tickwave")).unwrap();
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap());
    let reg = registry();
    let closes = |text: &str| {
        let recipe = Recipe::parse(text).unwrap();
        let mut r = recipe.bind_rest(&reg, &rec, &[], HostOptions::default());
        r.binding.host.run_until(|_| false).unwrap();
        let bound = |id: &str| r.binding.host.index(id);
        let counted: Vec<_> = (r.recipe.analyses.iter())
            .map(|a| {
                (
                    a.id.clone(),
                    r.binding.host.store(bound(&a.id).unwrap()).counts.closes,
                )
            })
            .collect();
        let why: Vec<String> = r.left_out.iter().map(|(_, why)| why.clone()).collect();
        assert_eq!(counted.len() + why.len(), recipe.analyses.len());
        (counted, why)
    };
    let (alone, none) = closes(SWD);
    assert_eq!(none, [""; 0]);
    assert!(alone.iter().all(|(_, n)| *n > 0), "{alone:?}");
    let table = |decoder: &str, version: u32, rest: &str| {
        format!("[[decode]]\nid = \"x\"\ndecoder = \"{decoder}\"\nversion = {version}\n{rest}\n")
    };
    let wires = "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }";
    // On it, near and far, and given before it.
    let above = "[[decode]]\nid = \"far\"\ndecoder = \"mem-ap\"\nversion = 1\n\
                 inputs = { accesses = { analysis = \"near\" } }\n\
                 [[decode]]\nid = \"near\"\ndecoder = \"adiv5\"\nversion = 1\n\
                 inputs = { transfers = { analysis = \"x\" } }\n";
    for (x, why) in [
        (
            table("i3c", 1, "inputs = { SCL = \"SWCLK\" }"),
            "x: no decoder i3c of major version 1; this tickwave has no decoder of that name",
        ),
        (
            table("swd", 9, wires),
            "x: no decoder swd of major version 9; this tickwave has major 1",
        ),
        (
            table("swd", 1, &format!("{wires}\nsettings = {{ speed = 3 }}")),
            "x: the decoder declares no setting speed",
        ),
        (
            table(
                "swd",
                1,
                &format!("{wires}\nsettings = {{ turnaround = [\"a\", 1] }}"),
            ),
            "x: setting turnaround does not take that value",
        ),
        (
            table(
                "swd",
                1,
                "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\", SWO = \"SWDIO\" }",
            ),
            "x: swd has no port SWO",
        ),
    ] {
        let (counted, said) = closes(&format!("{above}{x}{SWD}"));
        assert_eq!(counted, alone, "{x}");
        assert_eq!(
            said,
            [
                format!("decode \"x\" does not bind: {why}"),
                "decode \"far\": reads \"x\", which is left out".into(),
                "decode \"near\": reads \"x\", which is left out".into(),
            ],
            "{x}"
        );
    }
    let (counted, said) = closes(&table("i3c", 1, wires));
    assert_eq!((counted.len(), said.len()), (0, 1), "none left");
}

/// Each reference decoder has an output and a state version, and the sessions', the UART's, SPI's
/// and the clock's own kinds are summary kinds: each session, each SWD group, each stretch's rate,
/// the mode read in and each clock example.
#[test]
fn every_decoder_gives_its_versions_and_marks_its_summary_kinds() {
    let r = registry();
    let mut summaries = vec![];
    for e in &r.decoders {
        let d = e.definition();
        let versions = match d.name.as_ref() {
            "swd" => (6, 6),
            "clock" => (3, 3),
            "can" | "flash" | "uart" => (1, 1),
            "spi" => (2, 1),
            "i2c" => (3, 2),
            "smbus" => (2, 1),
            "mem-ap" => (2, 2),
            "jtag-dp" => (3, 2),
            _ => (3, 2),
        };
        assert_eq!((d.output, d.state), versions, "{}", d.name);
        for k in d.schema.kinds.iter().filter(|k| k.summary) {
            summaries.push(format!("{}/{}", d.name, k.name));
        }
    }
    assert_eq!(
        summaries,
        [
            "swd-sessions/session",
            "swd-sessions/group",
            "uart/rate",
            "spi/mode",
            "clock/session",
            "clock/clock"
        ]
    );
}

/// What a view counts as errors: each thing that goes wrong on a decoder's lines, once. Not what a
/// healthy bus does, as a WAIT, a clock held low or a break, nor what follows another error, as
/// CAN's error flag and the sessions' own word for an error of SWD's.
#[test]
fn every_decoder_marks_its_error_kinds() {
    let r = registry();
    let mut errors = vec![];
    for d in r.decoders.iter().map(|e| e.definition()) {
        for k in d.schema.kinds.iter().filter(|k| k.error) {
            errors.push(format!("{}/{}", d.name, k.name));
        }
    }
    assert_eq!(
        errors,
        [
            "swd/fault",
            "swd/no-ack",
            "swd/bad-ack",
            "swd/parity",
            "jtag-dp/bad-ack",
            "uart/framing",
            "uart/parity",
            "i2c/no-answer",
            "i2c/refused",
            "smbus/wrong-pec",
            "smbus/timeout",
            "can/fault",
            "flash/not-enabled",
            "flash/wrong-end",
            "flash/while-busy",
        ]
    );
}

/// The row that stands for each decoder where there is room for one, by its name, or by its kinds'
/// where its schema names none.
#[test]
fn every_decoder_says_which_row_stands_for_it() {
    let r = registry();
    let mut leads = vec![];
    for d in r.decoders.iter().map(|e| e.definition()) {
        let s = &d.schema;
        let kinds = s.kinds.iter().filter(|k| k.row == s.lead);
        let kinds: Vec<_> = kinds.map(|k| k.name.as_ref()).collect();
        let row = s
            .rows
            .get(s.lead)
            .map_or(kinds.join(", "), |r| r.to_string());
        leads.push(format!("{}: {row}", d.name));
    }
    assert_eq!(
        leads,
        [
            "swd: transfers",
            "jtag: scans",
            "cjtag: frames",
            "jtag-dp: transfers",
            "adiv5: context, dp-read, dp-write, ap-write, ap-read",
            "mem-ap: context, mem-read, mem-write",
            "swd-sessions: sessions",
            "uart: bytes",
            "i2c: transfers",
            "smbus: messages",
            "can: frames",
            "spi: transactions",
            "flash: commands",
            "clock: sessions",
        ]
    );
}

/// A form names each setting by its label: every registered decoder labels every one, in words of
/// its own, not its key.
#[test]
fn every_decoders_every_setting_has_a_label() {
    let mut unlabelled = vec![];
    for e in &registry().decoders {
        let d = e.definition();
        for s in &d.settings {
            match s.label.as_deref() {
                Some(l) if !l.is_empty() && l != s.name.as_ref() => {}
                _ => unlabelled.push(format!("{} {}", d.name, s.name)),
            }
        }
    }
    assert_eq!(unlabelled, Vec::<String>::new());
    let settings: usize = (registry().decoders.iter())
        .map(|e| e.definition().settings.len())
        .sum();
    assert!(settings >= 16, "{settings} settings");
}
