mod common;

use std::collections::HashSet;

use escapement_tickwave_format::model::{ChannelData, Ratio, Sample, SourceFormat};
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_import::convert::{Pass, Progress, Settings, Step, convert};
use escapement_tickwave_import::csv::{self, Sheet};

fn sheet(text: &str) -> Sheet {
    Sheet::read(&text.as_bytes().to_vec(), "test.csv", None).unwrap_or_else(|e| panic!("{e}"))
}

fn error(text: &str) -> String {
    match Sheet::read(&text.as_bytes().to_vec(), "test.csv", None) {
        Ok(_) => panic!("accepted"),
        Err(e) => e.to_string(),
    }
}

/// A channel's name and what it holds.
#[derive(Debug, PartialEq)]
enum Read {
    /// Its initial level, end, edges and gaps.
    Digital(String, bool, i64, Vec<i64>, Vec<(i64, i64, bool)>),
    /// Its unit, first tick, period, scale and samples as they are stored.
    Analog(String, String, i64, Ratio, Option<[i64; 2]>, Vec<Sample>),
}

fn contents(sheet: &Sheet) -> Vec<Read> {
    (sheet.recording().channels.into_iter())
        .map(|c| match c.data {
            ChannelData::Digital(d) => {
                let edges: Vec<i64> = d.edges.collect();
                assert_eq!(d.count, edges.len() as u64, "{}", c.name);
                let gaps = d.gaps.into_iter().map(Into::into).collect();
                Read::Digital(c.name, d.initial, d.end, edges, gaps)
            }
            ChannelData::Analog(a) => {
                let scale = (a.samples.int_coding()).map(|c| [c.scale().num(), c.scale().den()]);
                let samples: Vec<Sample> = a.samples.into_samples().collect();
                assert_eq!(a.count, samples.len() as u64, "{}", c.name);
                Read::Analog(c.name, a.unit, a.first, a.period, scale, samples)
            }
        })
        .collect()
}

fn digital(name: &str, initial: bool, end: i64, edges: &[i64], gaps: &[(i64, i64, bool)]) -> Read {
    Read::Digital(name.into(), initial, end, edges.to_vec(), gaps.to_vec())
}

fn codes(codes: &[i64]) -> Vec<Sample> {
    codes.iter().map(|&c| Sample::I64(c)).collect()
}

fn skipped(sheet: &Sheet) -> Vec<(&str, &str)> {
    (sheet.skipped().iter())
        .map(|s| (s.name.as_str(), s.reason.as_str()))
        .collect()
}

/// Logic 2's digital export: a row where a level changes, and X where there is no data.
#[test]
fn a_saleae_digital_export() {
    let s = sheet(
        "Time [s],Channel 0 :),Channel 1,Ch2\n-0.001000000,0,1,X\n-0.000999980,1,1,X\n\
         0.125000000,0,0,1\n0.125000003,0,X,0\n0.125000005,1,X,0\n",
    );
    let recording = s.recording();
    assert_eq!(recording.timebase, Ratio::integer(1_000_000_000).unwrap());
    assert_eq!(recording.length, 126_000_006);
    let source = &recording.sources[0];
    assert_eq!(source.format, SourceFormat::Other("csv".to_owned()));
    assert_eq!(source.begin_s, Some(-0.001));
    assert_eq!(source.extra["time column"], "Time [s]");
    let end = 126_000_006;
    assert_eq!(
        contents(&s),
        [
            digital(
                "Channel 0 :)",
                false,
                end,
                &[20, 126_000_000, 126_000_005],
                &[]
            ),
            // Known until its X.
            digital("Channel 1", true, 126_000_003, &[126_000_000], &[]),
            digital("Ch2", false, end, &[126_000_003], &[(0, 126_000_000, true)]),
        ]
    );
}

/// Logic 2's analog export: two columns of times, and channels at two rates, the slower with empty
/// cells.
#[test]
fn a_saleae_analog_export() {
    let s = sheet(
        "Trigger [s],Time [s],Ch0,Ch1\n\
         -0.062500000000,0.000000000000,1400.000000,\n\
         -0.031250000000,0.031250000000,-0.500000,300.000000\n\
         0.000000000000,0.062500000000,1.500000,\n\
         0.031250000000,0.093750000000,0.000000,250.000000\n",
    );
    assert_eq!(skipped(&s), [("Trigger [s]", "a second column of times")]);
    let period = |ns: u64| Ratio::integer(ns * 1000).unwrap();
    assert_eq!(
        contents(&s),
        [
            Read::Analog(
                "Ch0".into(),
                String::new(),
                0,
                period(31_250_000),
                Some([1, 2]),
                codes(&[2800, -1, 3, 0])
            ),
            Read::Analog(
                "Ch1".into(),
                String::new(),
                31_250_000_000,
                period(62_500_000),
                Some([50, 1]),
                codes(&[6, 5])
            ),
        ]
    );
    // Each sample lasts its period, so the slower channel ends last.
    assert_eq!(s.recording().length, 156_250_000_000);
}

/// Tables as other tools lay them out: units in brackets, in words or on a line of their own, a
/// byte order mark, lines before the table, semicolons with a decimal comma, tabs, a comma at each
/// line's end, blank lines and times in milliseconds.
#[test]
fn the_layouts_other_tools_write() {
    let volts = |name: &str, unit: &str, period: u64| {
        vec![Read::Analog(
            name.into(),
            unit.into(),
            0,
            Ratio::integer(period).unwrap(),
            Some([1, 2]),
            codes(&[1, -3, 4]),
        )]
    };
    for (text, name, unit, period, rate) in [
        (
            "#Date Time: 2020-04-17 17:38:35.342\n#Sample rate: 8000Hz\n#Samples: 3\n\
             Time (s),Channel 1 (V)\n-0.512,0.5\n-0.511875,-1.5\n-0.51175,2.0\n",
            "Channel 1",
            "V",
            125,
            1_000_000,
        ),
        (
            "\u{feff}Time,Channel A\n(ms),(mV)\n\n0.5,0.5\n0.75,-1.5\n1.0,2\n",
            "Channel A",
            "mV",
            25,
            100_000,
        ),
        (
            "x-axis,1\r\nsecond,Volt\r\n-1.0E-06,5.0E-01\r\n-0.9E-06,-1.5\r\n-0.8E-06,2.00\r\n",
            "1",
            "Volt",
            1,
            10_000_000,
        ),
        (
            "Model;X\nTime [\u{b5}s];A0 [V]\n0,00;0,5\n0,25;-1,5\n0,50;2,0\n",
            "A0",
            "V",
            25,
            100_000_000,
        ),
        (
            "time\tV(n001)\n0.0\t0.5\n1.0\t-1.5\n2.0\t2.0\n",
            "V(n001)",
            "",
            10,
            10,
        ),
        ("TIME,CH1,\n0,0.5,\n1,-1.5,\n2,2.0,\n", "CH1", "", 1, 1),
        (
            "\"Time (s)\",\"In, left (V)\"\n0,0.5\n2,-1.5\n4,2.0\n",
            "In, left",
            "V",
            2,
            1,
        ),
    ] {
        let s = sheet(text);
        assert_eq!(contents(&s), volts(name, unit, period), "{text}");
        assert_eq!(
            s.recording().timebase,
            Ratio::integer(rate).unwrap(),
            "{text}"
        );
        assert!(s.skipped().is_empty(), "{text}: {:?}", s.skipped());
    }
    let s = sheet("a\nb,c\nTime (s),D\n0,1\n1,0\n");
    assert_eq!(s.recording().sources[0].extra["header"], "a\nb,c");
    // Latin-1, as an instrument writes a micro sign.
    let latin = b"Time (\xb5s),D\n0,1\n1,0\n".to_vec();
    let s = Sheet::read(&latin, "x.csv", None).unwrap();
    assert_eq!(s.recording().timebase, Ratio::integer(1_000_000).unwrap());
}

/// A tab is a blank, but between tabs it ends the cell: an empty one before a quoted one is still a
/// cell of its own.
#[test]
fn an_empty_cell_before_a_quoted_one_keeps_its_column() {
    let table = "Time [s],A,B,C\n0,0,1,0\n1,,\"1\",1\n2,1, \"0\" ,1\n3,1,1,0\n";
    let commas = contents(&sheet(table));
    assert_eq!(commas.len(), 3);
    assert_eq!(contents(&sheet(&table.replace(',', "\t"))), commas);
}

/// A row that holds nothing but 0s and 1s is still one of numbers where its column has others.
#[test]
fn an_analog_column_keeps_its_zeros_and_ones() {
    let s = sheet("Time,D,A,B (V)\n0,0,0,0\n1,1,1,1\n2,1,1,1\n3,0,0.5,1\n4,1,1,0\n");
    let analog = |name: &str, unit: &str, scale, values: &[i64]| {
        let period = Ratio::integer(1).unwrap();
        let samples = codes(values);
        Read::Analog(name.into(), unit.into(), 0, period, scale, samples)
    };
    let expected = [
        digital("D", false, 5, &[1, 3, 4], &[]),
        analog("A", "", Some([1, 2]), &[0, 2, 2, 1, 2]),
        analog("B", "V", Some([1, 1]), &[0, 1, 1, 1, 0]),
    ];
    assert_eq!(contents(&s), expected);
}

/// Samples at 48 kHz with their times rounded to a microsecond, and to a tenth of one: the period
/// is 1/48000 s in ticks, and every sample is within a tick of its row's time.
#[test]
fn times_written_rounded_give_the_period_they_were_rounded_from() {
    for (places, per_s) in [(6, 1e6), (7, 1e7)] {
        for start in [0.0, 0.7, -3.25] {
            let mut text = String::from("Time [s],A\n");
            let time = |k: i64| start + k as f64 / 48_000.0;
            for k in 0..5_000 {
                text.push_str(&format!("{:.places$},{}.5\n", time(k), k % 100));
            }
            let s = sheet(&text);
            let [Read::Analog(_, _, first, period, ..)] = &contents(&s)[..] else {
                panic!("one analog channel: {:?}", s.skipped())
            };
            assert_eq!(*first, 0);
            let exact = Ratio::new(per_s as u64, 48_000).unwrap().lowest();
            assert_eq!(*period, exact, "{places} places from {start}");
        }
    }
}

#[test]
fn what_no_channel_can_hold_is_skipped() {
    let s = sheet(
        "Time [s],uneven,note,empty,D,\n0,0.5,1,,1,\n1,1.5,ok,,0,\n5,2.5,1,,1,\n9,0.5,1,,1,\n",
    );
    assert_eq!(
        skipped(&s),
        [
            (
                "uneven",
                "its samples do not lie evenly in time, and an analog channel's have to"
            ),
            (
                "note",
                "\"ok\" in row 3, column 3 is no level and no number"
            ),
            ("empty", "never given a value"),
        ]
    );
    assert_eq!(contents(&s), [digital("D", true, 10, &[1, 5], &[])]);
    let s = sheet("Time [s],A\n0.0,0.5\n0.0,1.5\n0.1,2.5\n0.1,2.5\n0.1,2.5\n");
    assert_eq!(
        skipped(&s)[0].1,
        "its samples come closer together than its times are written to"
    );
}

/// What sigrok-cli's CSV output looks like: every column headed by its kind. And a column of volts
/// that is only ever 0 or 1 is no digital channel.
#[test]
fn headers_that_repeat_and_levels_with_a_unit() {
    let s = sheet("; CSV\nmicroseconds,logic,logic,logic (column 3)\n1,1,0,0\n2,0,1,1\n");
    let names: Vec<String> = (s.recording().channels.into_iter())
        .map(|c| c.name)
        .collect();
    assert_eq!(
        names,
        ["logic", "logic (column 3)", "logic (column 3) (column 4)"]
    );
    let s = sheet("Time [s],A (V)\n0,1\n1,0\n2,1\n");
    assert_eq!(
        contents(&s),
        [Read::Analog(
            "A".into(),
            "V".into(),
            0,
            Ratio::ONE,
            Some([1, 1]),
            codes(&[1, 0, 1])
        )]
    );
}

/// Text beside the numbers, from the first row on, and a decimal comma that only a later row shows.
#[test]
fn text_in_every_row_and_a_late_decimal_comma() {
    let s = sheet("Time [s],D,event\n0,1,start\n1,0,a;b\n");
    assert_eq!(contents(&s), [digital("D", true, 2, &[1], &[])]);
    assert_eq!(skipped(&s)[0].0, "event");
    let s = sheet("Time [s];A;event\n0;1;a\n0,5;0,5;b,c\n1;0;d\n");
    assert_eq!(s.recording().timebase, Ratio::integer(10).unwrap());
    let channels = s.recording().channels;
    let counts = channels.iter().map(|c| match &c.data {
        ChannelData::Digital(d) => d.count,
        ChannelData::Analog(a) => a.count,
    });
    assert_eq!(counts.collect::<Vec<_>>(), [3]);
}

/// Rows at one time come to the last of them, as a VCD's changes do.
#[test]
fn rows_at_one_time_collapse() {
    let s = sheet("Time [s],D\n0,x\n0,0\n2,1\n2,0\n3,1\n3,1\n");
    assert_eq!(contents(&s), [digital("D", false, 4, &[3], &[])]);
}

#[test]
fn values_are_kept_as_written() {
    // More digits than a whole number of steps is kept to: a float holds them.
    let s = sheet("Time (s),A\n0,-0.07884120513254622\n1,0.9852008429664028\n2,1e-3\n");
    let [Read::Analog(.., None, samples)] = &contents(&s)[..] else {
        panic!("floats")
    };
    assert_eq!(
        *samples,
        [-0.07884120513254622, 0.9852008429664028, 1e-3].map(Sample::F64)
    );
    // Every value comes back from its code and the scale, as it was written.
    let mut seed = 7u64;
    for places in 0..=9usize {
        let mut text = String::from("Time (s),A\n");
        let mut written = Vec::new();
        for k in 0..2_000 {
            seed = seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
            let code = (seed >> 32) as i32 / 2;
            let v = format!("{:.places$}", f64::from(code) / 10f64.powi(places as i32));
            text.push_str(&format!("{k},{v}\n"));
            written.push(v);
        }
        let [Read::Analog(.., Some([num, den]), samples)] = &contents(&sheet(&text))[..] else {
            panic!("whole numbers of a step")
        };
        for (sample, v) in samples.iter().zip(&written) {
            let Sample::I64(code) = sample else { panic!() };
            let back = i128::from(*code) * i128::from(*num);
            let digits: i128 = v.replace('.', "").parse().unwrap();
            let one = 10i128.pow(places as u32);
            assert_eq!(back * one, digits * i128::from(*den), "{v}");
        }
    }
}

#[test]
fn refuses_what_is_no_table_of_times() {
    let head = "Time [s],D\n";
    let no_row = "no row starts with a time, as a number, and holds a value after it";
    for (text, why) in [
        ("".to_owned(), no_row),
        (head.to_owned(), no_row),
        ("hello\nworld\n".to_owned(), no_row),
        // The row that comes nearest to one, past a title with a number in it.
        (
            "Run 7,3\nWhen,D,E\n\n2026-12-25T00:00:00Z,1,0\n2026-12-25T00:00:01Z,0,0\n".to_owned(),
            "row 4, column 1: \"2026-12-25T00:00:00Z\" is no time, which is a number, such as 0.0015",
        ),
        (
            "Time [s],Event\n0.5,start\n".to_owned(),
            "row 2, column 2: no value after the row's time",
        ),
        (
            "0,1\n1,0\n".to_owned(),
            "row 1, column 1: the times' column has no header to give their unit: a header such as \"Time [s]\" does",
        ),
        (
            "# Bench 2\nD,Sample time (n)\n0,1\n1,0\n".to_owned(),
            "row 2, column 1: the times' column is headed \"D\", which gives no unit: a header such as \"Time [s]\" does",
        ),
        (
            format!("{head}0,1\n2,0\n1,1\n"),
            "row 4, column 1: a time before the one in the row above",
        ),
        (
            format!("{head}0,1\n\n,0\n"),
            "row 4, column 1: no time in a row that needs one",
        ),
        (
            "D,Time [s]\n0,1\n1,end\n".to_owned(),
            "row 3, column 2: \"end\" is no time, which is a number, such as 0.0015",
        ),
        (
            format!("{head}0,1\n1,0,,9\n"),
            "row 3, column 4: \"9\" is past the table's 2 columns",
        ),
        (
            format!("{head}0,1\n1"),
            "row 3, column 1: the file ends inside a row, so it may be cut off",
        ),
        (
            format!("0{}", ",1".repeat(20_000)),
            "row 1, column 16385: 20001 columns, more than the 16384 that are read",
        ),
        (
            format!("{head}0,1\n1e30,0\n"),
            "row 3, column 1: a time further from the first than 2^53 ticks",
        ),
    ] {
        let start: String = text.chars().take(80).collect();
        assert_eq!(error(&text), why, "{start:?}");
    }
    // No line end after the last row: whole, by its cells.
    assert_eq!(sheet(&format!("{head}0,1\n1,0")).recording().length, 2);
}

/// Times computed in floating point, to more places than any instrument tells apart, are taken to
/// the picosecond, or as fine as a tick holds, and the source says so.
#[test]
fn times_past_a_picosecond_are_taken_to_one() {
    let s = sheet("Time (s),D\n-0.5119944736842106,0\n-0.5118694736842105,1\n");
    let recording = s.recording();
    assert_eq!(
        recording.timebase,
        Ratio::integer(1_000_000_000_000).unwrap()
    );
    assert_eq!(
        contents(&s),
        [digital("D", false, 125_000_001, &[125_000_000], &[])]
    );
    assert_eq!(
        recording.sources[0].extra["times written"],
        "to 16 decimal places of a second"
    );
    let s = sheet("Time (s),D\n0.000000000000,0\n100000.000000000001,1\n");
    assert_eq!(
        s.recording().timebase,
        Ratio::integer(10_000_000_000).unwrap()
    );
}

/// A conversion of channels named, checked against the source.
#[test]
fn a_conversion_matches_its_source() {
    struct Quiet;
    impl Progress for Quiet {
        fn start(&self, _: Pass<'_>, _: u64) -> Step {
            std::sync::Arc::new(|_| {})
        }
    }
    let mut text = String::from("Time [s],CLK,A (V),B (V),D\n");
    for k in 0..40_000u32 {
        let b = if k % 4 == 1 {
            format!("{}.25", k % 9)
        } else {
            String::new()
        };
        let d = ["0", "1", "X"][k as usize / 3 % 3];
        text.push_str(&format!(
            "{:.7},{},{:.3},{b},{d}\n",
            f64::from(k) / 48e3,
            k % 2,
            (f64::from(k) / 50.0).sin()
        ));
    }
    for wanted in [None, Some(HashSet::from(["B", "D"]))] {
        let sheet = Sheet::read(&text.clone().into_bytes(), "x.csv", wanted.as_ref()).unwrap();
        let channels = sheet.recording().channels.len();
        assert_eq!(
            channels,
            wanted.map_or(4, |w| w.len()),
            "{:?}",
            sheet.skipped()
        );
        let mut out = std::io::Cursor::new(Vec::new());
        convert(
            &|| Ok(sheet.recording()),
            &Settings::default(),
            &Quiet,
            &mut out,
        )
        .unwrap();
        verify(&out.get_ref()[..], sheet.recording()).unwrap();
    }
}

/// Rows that leave a level out say nothing of it, before, between and past those that give it.
#[test]
fn a_level_holds_at_empty_cells() {
    let s = sheet("Time [s],D,E\n0,,0\n1,1,\n2,,\n2,0,\n2,,\n3,,\n4,1,\n5,,0\n6,x,\n7,,1\n8,,\n");
    assert_eq!(
        contents(&s),
        [
            digital("D", false, 6, &[2, 4], &[(0, 1, true)]),
            digital("E", false, 9, &[7], &[]),
        ]
    );
    assert_eq!(s.ended().count(), 0);
}

/// What a column's empty cells say of its end. Each table's rows are a second apart, from -1 s, and
/// its second column has every cell filled.
#[test]
fn a_level_holds_past_its_last_cell_only_in_a_column_of_changes() {
    for (cells, end, ended) in [
        ("0,1,0,1,0,1", 6, None),
        // An empty cell between two filled.
        ("0,,1,,,", 6, None),
        ("0,1,,1,0,", 6, None),
        // None between them, whatever comes before the first.
        ("0,1,0,,,", 3, Some(2.0)),
        ("1,,,,,", 1, Some(0.0)),
        (",,0,1,,", 4, Some(3.0)),
        (",,0,1,0,1", 6, None),
        // An x is a filled cell, and its gap has no end.
        ("0,x,0,,,", 3, Some(2.0)),
        ("0,,x,0,,", 6, None),
        ("0,,1,z,,", 3, None),
        ("0,1,x,,,", 2, None),
    ] {
        let mut text = String::from("Time [s],D,E\n");
        for (k, cell) in cells.split(',').enumerate() {
            text += &format!("{},{cell},0\n", k as i64 - 1);
        }
        let s = sheet(&text);
        let [Read::Digital(_, _, d, ..), Read::Digital(_, _, e, ..)] = contents(&s)[..] else {
            panic!("{cells}: two digital channels")
        };
        assert_eq!((d, e), (end, 6), "{cells}");
        let told: Vec<(&str, f64)> = s.ended().collect();
        assert_eq!(told, Vec::from_iter(ended.map(|at| ("D", at))), "{cells}");
    }
    // The last row's time is the last cell's, so nothing comes after it.
    let s = sheet("Time [s],D,E\n0,0,0\n1,1,1\n1,,0\n");
    assert_eq!(s.ended().count(), 0);
}

/// verge's tables in the repository: the times in the second column, in `time_ns`, labels in
/// quotes that hold a comma, and rows for the markers alone between the samples'. The samples, and
/// each line's level at every one, are those of the table's rows.
#[test]
fn verges_tables() {
    for name in ["marker.csv", "markers-1000.csv"] {
        let rows = common::verge_csv(name);
        let import = csv::read(&common::testdata(name)).unwrap();
        let left: Vec<&str> = import.skipped.iter().map(|s| s.name.as_str()).collect();
        assert!(left.contains(&"marker_label"), "{left:?}");
        let recording = import.recording;
        assert_eq!(recording.sources[0].extra["time column"], "time_ns");
        assert_eq!(recording.timebase.num(), 1_000_000_000);
        let millisecond = Ratio::integer(1_000_000).unwrap();
        let mut compared = 0;
        for c in recording.channels {
            let column = match c.name.as_str() {
                "millivolts" | "nanoamps" => {
                    let ChannelData::Analog(a) = c.data else {
                        panic!("{} is digital", c.name)
                    };
                    assert_eq!((a.first, a.period), (0, millisecond));
                    let scale = a.samples.int_coding().unwrap().scale();
                    let of =
                        |r: &(i64, i64, [bool; 5])| if c.name == "millivolts" { r.0 } else { r.1 };
                    let samples: Vec<Sample> = a.samples.into_samples().collect();
                    let wanted: Vec<i64> = rows.iter().map(of).collect();
                    let read: Vec<i64> = (samples.iter())
                        .map(|s| match s {
                            Sample::I64(code) => code * scale.num() / scale.den(),
                            s => panic!("{s:?}"),
                        })
                        .collect();
                    assert!(read == wanted, "{name}: {}", c.name);
                    compared += 1;
                    continue;
                }
                "dio0" => 0,
                "dio1" => 1,
                "dio2" => 2,
                "dio3" => 3,
                "dio_gap" => 4,
                _ => continue,
            };
            let ChannelData::Digital(d) = c.data else {
                panic!("{} is analog", c.name)
            };
            assert!(d.gaps.is_empty(), "{name}: {}", c.name);
            let mut edges = d.edges.peekable();
            let mut level = d.initial;
            for (k, row) in rows.iter().enumerate() {
                while edges.next_if(|&t| t <= k as i64 * 1_000_000).is_some() {
                    level = !level;
                }
                assert_eq!(level, row.2[column], "{name}: {} at {k}", c.name);
            }
            compared += 1;
        }
        assert_eq!(compared, 7, "{name}");
    }
}
