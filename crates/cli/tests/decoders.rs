//! `-d` on `tickwave decode` and `render`, and `tickwave decoders`.

use std::fs;
use std::path::Path;

mod common;

use common::{tickwave, uart, vcd};

fn succeeds(args: &[&str]) -> (String, String) {
    let (ok, out, err) = tickwave(args);
    assert!(ok, "{args:?}: {err}");
    (out, err)
}

const SWD: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../testdata/saleae/identify-swd"
);

/// A capture of two UART lines at 115200 baud, `names` their channels, and a third that is still.
fn lines(dir: &Path, names: [&str; 3]) -> String {
    let path = dir.join("lines.vcd");
    let channels = [
        (names[0], true, uart(b"ping\r\n", 100_000, 8681)),
        (names[1], true, uart(b"pong\r\n", 900_000, 8681)),
        (names[2], false, vec![]),
    ];
    fs::write(&path, vcd(&channels, 3_000_000)).unwrap();
    path.to_str().unwrap().to_owned()
}

fn table(id: &str, decoder: &str, rest: &str) -> String {
    format!("[[decode]]\nid = \"{id}\"\ndecoder = \"{decoder}\"\nversion = 1\n{rest}\n")
}

/// What `-d`s decode is what a recipe file with their tables does.
#[test]
fn given_decoders_decode_as_a_recipe_file_does() {
    let dir = tempfile::tempdir().unwrap();
    let recipe = dir.path().join("recipe.toml");
    let recipe = recipe.to_str().unwrap();
    let capture = lines(dir.path(), ["TX", "RX,ch=2", "GND"]);
    let line = |c: &str| format!("inputs = {{ line = \"{c}\" }}");
    let swd = r#"inputs = { SWCLK = "digital_3_0", SWDIO = "digital_3_1" }"#;
    let on_swd = |port: &str| format!("inputs = {{ {port} = {{ analysis = \"swd\" }} }}");
    let cases: [(&str, &[&str], String); 6] = [
        (
            &capture,
            &["uart:line=top.TX,baud=115200,parity=none"],
            table(
                "uart",
                "uart",
                &(line("top.TX") + "\nsettings = { baud = 115200, parity = \"none\" }"),
            ),
        ),
        // A name and a key as they are typed, and a comma within a channel's name.
        (
            &capture,
            &["UART:Line=tx", "uart:line=RX,ch=2,data=7"],
            table("uart", "uart", &line("top.TX"))
                + &table(
                    "uart-2",
                    "uart",
                    &(line("top.RX,ch=2") + "\nsettings = { data = 7 }"),
                ),
        ),
        (
            &capture,
            &["out=uart:line=TX", "uart:line=TX,msb_first=on"],
            table("out", "uart", &line("top.TX"))
                + &table(
                    "uart",
                    "uart",
                    &(line("top.TX") + "\nsettings = { msb_first = true }"),
                ),
        ),
        (
            SWD,
            &["swd:swclk=digital_3_0,swdio=digital_3_1", "adi", "mem"],
            table("swd", "swd", swd)
                + &table("adiv5", "adiv5", &on_swd("transfers"))
                + &table(
                    "mem-ap",
                    "mem-ap",
                    r#"inputs = { accesses = { analysis = "adiv5" } }"#,
                ),
        ),
        // The last before it that it can read, though another stands between.
        (
            SWD,
            &[
                "a=swd:swclk=digital_3_1,swdio=digital_3_0",
                "swd:swclk=digital_3_0,swdio=digital_3_1",
                "clock:clock=digital_3_0",
                "adi:idr=1,-1",
            ],
            table(
                "a",
                "swd",
                r#"inputs = { SWCLK = "digital_3_1", SWDIO = "digital_3_0" }"#,
            ) + &table("swd", "swd", swd)
                + &table("clock", "clock", r#"inputs = { clock = "digital_3_0" }"#)
                + &table(
                    "adiv5",
                    "adiv5",
                    &(on_swd("transfers") + "\nsettings = { idr = [1, -1] }"),
                ),
        ),
        // The one it is told to read, not the last.
        (
            SWD,
            &[
                "swd:swclk=digital_3_0,swdio=digital_3_1",
                "b=swd:swclk=digital_3_1,swdio=digital_3_0",
                "adi:transfers=swd",
            ],
            table("swd", "swd", swd)
                + &table(
                    "b",
                    "swd",
                    r#"inputs = { SWCLK = "digital_3_1", SWDIO = "digital_3_0" }"#,
                )
                + &table("adiv5", "adiv5", &on_swd("transfers")),
        ),
    ];
    for (capture, given, file) in cases {
        fs::write(recipe, &file).unwrap();
        let by_file = succeeds(&["decode", capture, "--json", "--recipe", recipe]).0;
        assert!(by_file.lines().count() > 5, "{given:?}: {by_file}");
        let mut args = vec!["decode", capture, "--json"];
        args.extend(given.iter().flat_map(|d| ["-d", d]));
        assert!(succeeds(&args).0 == by_file, "{given:?}");
    }
}

/// A channel left out is the one the viewers' form starts on, and which it was is said.
#[test]
fn a_channel_left_out_is_found_by_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let capture = lines(dir.path(), ["SWDIO", "SWCLK", "GND"]);
    let (_, err) = succeeds(&["decode", &capture, "-d", "swd"]);
    assert!(
        err.contains("swd: reading SWCLK=top.SWCLK,SWDIO=top.SWDIO, as none was given"),
        "{err}"
    );
    let (_, err) = succeeds(&["decode", &capture, "-d", "swd:swclk=GND"]);
    assert!(
        err.contains("swd: reading SWDIO=top.SWDIO, as none was given"),
        "{err}"
    );
}

/// JTAG over cJTAG reads cJTAG's clocks, named or not, and takes no channel as its own.
#[test]
fn jtag_after_cjtag_reads_what_cjtag_gives() {
    let capture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testdata/decoders/cjtag.tickwave"
    );
    let decoded = |jtag: &str| succeeds(&["decode", capture, "-d", "cjtag", "-d", jtag]).0;
    let given = decoded("jtag:clocks=cjtag");
    assert!(given.contains("jtag/"), "{given}");
    assert_eq!(decoded("jtag"), given);
}

#[test]
fn a_given_decoder_that_cannot_run_is_refused_with_what_to_type() {
    let dir = tempfile::tempdir().unwrap();
    let capture = lines(dir.path(), ["TX", "RX", "GND"]);
    let keys = "its keys are line, baud, measure, data, parity, stop, msb_first, inverted";
    let cases: [(&[&str], &str); 16] = [
        (
            &["morse"],
            "-d morse: tickwave has no decoder \"morse\". It has swd, ",
        ),
        (
            &["spi:SCK=GND"],
            "-d spi:SCK=GND: Data lines needs a channel for MOSI or MISO. The digital channels are ",
        ),
        (
            &["spi:SCK=GND,MOSI=TX,IO2=RX"],
            "Data lines takes 2, 4 or 8 lines: for 4, MISO and IO3 need a channel each",
        ),
        (
            &["jta"],
            "\"jta\" could be jtag or jtag-dp: give its whole name",
        ),
        (
            &["uart"],
            "-d uart: uart needs a channel for line: add line=CHANNEL. The digital channels are \
             top.TX, top.RX, top.GND",
        ),
        (
            &["uart:line=D7"],
            "no digital channel \"D7\". The digital channels are top.TX, ",
        ),
        (&["uart:rx=RX"], &format!("it takes no \"rx\": {keys}")),
        (&["uart:RX"], &format!("\"RX\" is no KEY=VALUE: {keys}")),
        (
            &["uart:line=RX,baudrate=9600"],
            &format!("it takes no \"baudrate\": {keys}"),
        ),
        (
            &["uart:line=RX:baud=9600"],
            "a comma goes between one KEY=VALUE and the next",
        ),
        (&["uart:line=RX,line=TX"], "line is given twice"),
        (
            &["uart:line=RX,parity=maybe"],
            "parity can't be \"maybe\". One of none, even, odd, mark, space.",
        ),
        (
            &["a=uart:line=RX", "a=uart:line=TX"],
            "another -d is named a: give this one a name",
        ),
        (
            &["a/b=uart:line=RX"],
            "-d a/b=uart:line=RX: decode 1: id \"a/b\"",
        ),
        (
            &["uart:line=RX", "adi"],
            "adiv5 reads what swd or jtag-dp decodes: give that first, as in `-d swd -d adi`",
        ),
        (
            &["swd:swclk=RX,swdio=TX", "adi:transfers=b"],
            "no -d before this one is named \"b\". Those are swd",
        ),
    ];
    for (given, why) in cases {
        let mut args = vec!["decode", &capture];
        args.extend(given.iter().flat_map(|d| ["-d", d]));
        let (ok, out, err) = tickwave(&args);
        assert!(
            !ok && out.is_empty() && err.contains(why),
            "{given:?}: {err}"
        );
    }
    let (ok, _, err) = tickwave(&["decode", &capture]);
    assert!(
        !ok && err.contains("Give a decoder with -d, such as `-d uart`"),
        "{err}"
    );
}

/// A recipe file's decoder that can't run is said once, with the analysis it's of.
#[test]
fn a_refused_decoder_is_said_once() {
    let dir = tempfile::tempdir().unwrap();
    let capture = lines(dir.path(), ["TX", "RX", "GND"]);
    let recipe = dir.path().join("recipe.toml");
    fs::write(
        &recipe,
        table("bus", "spi", "inputs = { SCK = \"top.GND\" }"),
    )
    .unwrap();
    let (ok, _, err) = tickwave(&["decode", &capture, "--recipe", recipe.to_str().unwrap()]);
    let want = "Error: bus: Data lines needs a channel for MOSI or MISO\n";
    assert!(!ok && err.ends_with(want), "{err}");
}

/// A record written from `-d` is current for the file that gives the same tables.
#[test]
fn a_record_of_given_decoders_is_the_files() {
    let dir = tempfile::tempdir().unwrap();
    let capture = lines(dir.path(), ["TX", "RX", "GND"]);
    let rec = dir.path().join("a.tickwave");
    let rec = rec.to_str().unwrap();
    succeeds(&["convert", "vcd", &capture, "-o", rec]);
    succeeds(&["decode", rec, "--record", "-d", "uart:line=TX"]);
    let recipe = dir.path().join("recipe.toml");
    fs::write(
        &recipe,
        table("uart", "uart", "inputs = { line = \"top.TX\" }"),
    )
    .unwrap();
    succeeds(&[
        "decode",
        rec,
        "--check",
        "--full",
        "--recipe",
        recipe.to_str().unwrap(),
    ]);
    let (ok, _, err) = tickwave(&["decode", rec, "--check", "-d", "uart:line=RX"]);
    assert!(!ok, "{err}");
}

/// `render -d` draws the decoder's track, and finds the item a citation names in it, in place of
/// the tables the bundled sidecar holds; the sidecar's own notes stay.
#[test]
fn render_draws_the_decoders_given() {
    let dir = tempfile::tempdir().unwrap();
    let capture = lines(dir.path(), ["TX", "RX", "GND"]);
    let svg = |args: &[&str]| {
        let out = dir.path().join("out.svg");
        let mut all = vec!["render"];
        all.extend(args);
        all.extend(["-o", out.to_str().unwrap()]);
        succeeds(&all);
        fs::read_to_string(&out).unwrap()
    };
    let cite = &["--annotation", "uart/byte/900000"];
    let drawn = svg(&[&[&capture, "-d", "uart:line=RX"][..], cite].concat());
    assert!(drawn.contains("'p'"), "{drawn}");

    let (rec, sidecar) = (
        dir.path().join("a.tickwave"),
        dir.path().join("a.annotations.toml"),
    );
    let (rec, sidecar) = (rec.to_str().unwrap(), sidecar.to_str().unwrap());
    succeeds(&["convert", "vcd", &capture, "-o", rec]);
    let info: serde_json::Value =
        serde_json::from_str(&succeeds(&["info", "--json", rec]).0).unwrap();
    let id = info["header"]["content_id"].as_str().unwrap();
    let note = "[[annotation]]\nid = \"n\"\nstart = \"0.95ms\"\nend = \"1ms\"\nlabel = \"A note of mine\"\n";
    let clock = table("still", "clock", "inputs = { clock = \"top.GND\" }");
    let head = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording = \"a.tickwave\"\nrecording_id = \"{id}\"\n"
    );
    fs::write(sidecar, head + note + &clock).unwrap();
    let bundled = dir.path().join("bundled.tickwave");
    let bundled = bundled.to_str().unwrap();
    succeeds(&["bundle", rec, "--sidecar", sidecar, "-o", bundled]);
    let window = ["--window", "0.8ms..1.6ms"];
    let own = svg(&[&[bundled][..], &window].concat());
    let given = svg(&[&[bundled, "-d", "uart:line=RX"][..], &window].concat());
    assert!(own.contains(">Clock<") && !own.contains("'p'"), "{own}");
    assert!(
        !given.contains(">Clock<") && given.contains("'p'"),
        "{given}"
    );
    assert!(own.contains("A note of mine") && given.contains("A note of mine"));
}

/// Each decoder's line names what it reads, and what `tickwave decoders <NAME>` ends with runs it: the
/// command, and the sidecar's table, alike. It names the kinds that `--kinds` takes.
#[test]
fn each_decoder_is_listed_with_a_line_that_runs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("capture.vcd");
    let still = |name| (name, false, vec![1_000]);
    fs::write(&path, vcd(&["D0", "D1", "D2", "D3"].map(still), 9_000_000)).unwrap();
    let list = succeeds(&["decoders"]).0;
    for line in [
        "swd           reads channels SWCLK, SWDIO\n",
        "adiv5         reads what swd or jtag-dp decodes\n",
        "jtag          reads channels TCK, TMS, TDI, TDO if there is one, or what cjtag decodes\n",
        "spi           reads channels SCK, CS if there is one, MOSI to IO7 (data lines: 2, 4 or 8)\n",
    ] {
        assert!(list.contains(line), "{list}");
    }
    let listed: Vec<&str> = (list.lines().take_while(|l| !l.is_empty()))
        .map(|l| l.split(' ').next().unwrap())
        .collect();
    assert!(listed.len() >= 10, "{list}");
    for name in listed {
        let said = succeeds(&["decoders", name]).0;
        let line = said.lines().last().unwrap();
        let given = line
            .strip_prefix("tickwave decode capture.sr -d ")
            .expect(line);
        let mut args = vec!["decode", path.to_str().unwrap()];
        args.extend(
            given
                .split(" -d ")
                .flat_map(|d| ["-d", d.trim_matches('\'')]),
        );
        let by_line = succeeds(&args).0;
        assert!(by_line.contains(&format!("{name}/")), "{line}");
        let of = |from: &str, to: &str| {
            let (_, rest) = said.split_once(from).expect(from);
            rest.split_once(to).expect(to).0.to_owned()
        };
        let recipe = dir.path().join("recipe.toml");
        let tables =
            of("for both viewers:\n\n", "tickwave decode capture").replace("\"D", "\"top.D");
        fs::write(&recipe, tables).unwrap();
        let by_table = ["decode", args[1], "--recipe", recipe.to_str().unwrap()];
        assert_eq!(succeeds(&by_table).0, by_line, "{said}");
        let kinds = of("as --kinds takes it:\n", "\n\n").replace("errors: ", "");
        for kind in kinds.split([',', '\n']).map(str::trim) {
            let kind = format!("{name}/{kind}");
            succeeds(&[&args[..], &["--kinds", &kind]].concat());
        }
    }
    let uart = succeeds(&["decoders", "uart"]).0;
    assert!(
        uart.contains("\n  parity=none\n") && uart.contains("One of none, even, odd,"),
        "{uart}"
    );
    let i2c = succeeds(&["decoders", "i2c"]).0;
    for says in [
        "  errors: no-answer, refused\n",
        "inputs = { SCL = \"D0\", SDA = \"D1\" }\nsettings = { pulse = \"50 ns\" }\n",
    ] {
        assert!(i2c.contains(says), "{i2c}");
    }
    let spi = succeeds(&["decoders", "spi"]).0;
    for port in [
        "MISO (optional)",
        "IO3 (with 4 or 8 data lines)",
        "IO4 (with 8 data lines)",
    ] {
        assert!(spi.contains(&format!("\n  {port}\n")), "{spi}");
    }
}
