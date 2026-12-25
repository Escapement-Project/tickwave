//! `tickwave merge`: recordings put on one time axis, each placed as its flags say, with the
//! annotations they carry.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use escapement_tickwave_files::Staged;
use escapement_tickwave_import::input::map;
use escapement_tickwave_import::merge;
use tracing::{info, warn};

use crate::output::write_atomically;
use crate::progress::Bars;
use crate::recording::{is_recording, read_footer};
use crate::sidecar::{
    read_sidecar, reported, resolve_bundled, resolve_sidecar, say_later_merged, sidecar_beside,
};
use crate::words::blocks;
use crate::{Given, MergeArgs, TARGET, check, record};

/// Merges the recordings `args` names with its settings, and opens the merge where it says to.
pub fn run(args: MergeArgs) -> Result<()> {
    let MergeArgs {
        inputs,
        output,
        channels,
        aligns,
        stretches,
        anchors,
        offsets,
        keeps,
        units,
        overlay,
        title,
        meta,
        level,
        block_kib,
        and_open,
    } = args;
    let viewer = and_open.viewer()?;
    let hand = sidecar_beside(&output);
    if overlay && fs::symlink_metadata(&hand).is_ok() {
        return Err(there_already(&hand));
    }
    let (keeps, keep_all) = crate::keeps(&keeps)?;
    let mut settings = merge::Settings {
        inputs: vec![merge::InputSettings::default(); inputs.len()],
        offsets,
        keeps,
        keep_all,
        units,
        title,
        meta: meta.into_iter().collect(),
        level,
        block_kib,
        stem: stem_of(&output),
        overlay,
    };
    for (n, name, new) in channels {
        settings
            .inputs
            .get_mut(n - 1)
            .with_context(|| format!("--channel {n}:{name}: there are {} inputs", inputs.len()))?
            .channels
            .push((name, new));
    }
    for (n, time) in aligns {
        let input = settings
            .inputs
            .get_mut(n - 1)
            .with_context(|| format!("--align {n}={time}: there are {} inputs", inputs.len()))?;
        if input.align.replace(time).is_some() {
            bail!("input {n} is given an alignment twice");
        }
    }
    for (n, ratio) in stretches {
        let input = settings
            .inputs
            .get_mut(n - 1)
            .with_context(|| format!("--stretch {n}={ratio}: there are {} inputs", inputs.len()))?;
        if input.stretch.replace(ratio).is_some() {
            bail!("input {n} is given a stretch twice");
        }
    }
    anchor_inputs(&inputs, anchors, &mut settings)?;
    merge_files(&inputs, &output, &settings)?;
    and_open.serve(viewer, &output)
}

/// A path's file name without its extension.
fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// The recording at `path` for a merge, with its bundled sidecar, or else the one beside it, as
/// `tickwave open` finds one. The caller says which file a failure is about.
fn merge_input(path: &Path) -> Result<merge::Input> {
    let input = map(path)?;
    if !is_recording(path) {
        bail!("it isn't a tickwave recording: convert a capture with `tickwave convert` first");
    }
    let mut input = merge::Input::read(input, stem_of(path))?;
    let bundled = input.bundled.is_some();
    if !bundled {
        let beside = sidecar_beside(path);
        if beside.is_file() {
            input.bundled = Some(read_sidecar(&beside)?.into_iter().collect());
        }
    }
    if let Some(files) = &input.bundled {
        say_later_merged(path, bundled, files);
    }
    Ok(input)
}

/// Each input's anchor from `--anchor`'s values, one for an input in place of one for every
/// input: an edge as given, an annotation's start found in the input's sidecar.
fn anchor_inputs(
    inputs: &[PathBuf],
    given: Vec<(Option<usize>, String, Given)>,
    settings: &mut merge::Settings,
) -> Result<()> {
    let mut every = None;
    let mut own = vec![None; inputs.len()];
    for (n, text, anchor) in given {
        let slot = match n {
            None => &mut every,
            Some(n) => own.get_mut(n - 1).with_context(|| {
                format!("--anchor {n}={text}: there are {} inputs", inputs.len())
            })?,
        };
        if slot.replace((text, anchor)).is_some() {
            match n {
                Some(n) => bail!("input {n} is given an anchor twice"),
                None => bail!("every input is given an anchor twice"),
            }
        }
    }
    let mut registry = None;
    for (j, (path, mine)) in inputs.iter().zip(own).enumerate() {
        let Some((text, given)) = mine.or_else(|| every.clone()) else {
            continue;
        };
        let anchor = match given {
            Given::Edge(anchor) => anchor,
            Given::Annotation(id) => {
                let registry =
                    registry.get_or_insert_with(escapement_tickwave_decoders::recipe::registry);
                annotation_anchor(registry, path, &id).map_err(|e| {
                    anyhow::anyhow!(
                        "input {} ({}): its anchor {text}: {e:#}",
                        j + 1,
                        stem_of(path)
                    )
                })?
            }
        };
        settings.inputs[j].anchor = Some(anchor);
    }
    Ok(())
}

/// The annotation `id` as an anchor, in the sidecar a merge takes with the recording at `path`,
/// the one it bundles or else the one beside it, resolved as `annotations check --decode`
/// resolves it.
fn annotation_anchor(
    registry: &escapement_tickwave_decode::recipe::Registry,
    path: &Path,
    id: &str,
) -> Result<merge::Anchor> {
    let (mut file, _, footer) = read_footer(path)?;
    let (sidecar, files, checked) = match record::bundled(path, &mut file, &footer)? {
        Some((name, files)) => {
            let checked = reported(&name, resolve_bundled(&footer.header, &files))?;
            (name, files, checked)
        }
        None => {
            let beside = sidecar_beside(path);
            if !beside.is_file() {
                bail!(
                    "it bundles no sidecar, and has none beside it, {}",
                    beside.display()
                );
            }
            let files = read_sidecar(&beside)?;
            let checked = resolve_sidecar(&footer.header, path, &beside, &files)?;
            (beside, files, checked)
        }
    };
    let (annotations, broken) =
        check::resolved(registry, path, &footer, &sidecar, &files, &checked)?;
    if broken > 0 {
        bail!(
            "{}: the recording's decode record is broken",
            sidecar.display()
        );
    }
    (annotations.iter())
        .find(|a| a["id"] == id)
        .and_then(|a| {
            let channels = a["channels"].as_array().into_iter().flatten();
            Some(merge::Anchor::Annotation {
                start: a["start"].as_i64()?,
                channels: (channels.filter_map(|c| c.as_str()).map(str::to_owned)).collect(),
                measure: a["measure"]["channel"].as_str().map(str::to_owned),
            })
        })
        .with_context(|| format!("{} has no annotation {id:?}", sidecar.display()))
}

/// The refusal of a merge whose sidecar would go where `path` is already.
fn there_already(path: &Path) -> anyhow::Error {
    anyhow::anyhow!(
        "{} is there already, and --overlay writes the merged recording's sidecar beside it: \
         move it, or merge without --overlay",
        path.display()
    )
}

/// Writes each of `files` beside `output`, each a new file, or fails naming the one it can't
/// write. Each file it creates goes in `written`, for the caller to remove where the merge fails.
fn write_beside(
    output: &Path,
    files: &[(String, String)],
    written: &mut Vec<PathBuf>,
) -> Result<()> {
    for (name, text) in files {
        let path = output.with_file_name(name);
        Staged::creating(&path)
            .and_then(|mut f| {
                f.file().write_all(text.as_bytes())?;
                f.place()
            })
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => there_already(&path),
                _ => anyhow::Error::new(e).context(format!("writing {}", path.display())),
            })?;
        written.push(path);
    }
    Ok(())
}

pub fn merge_files(
    inputs: &[PathBuf],
    output: &Path,
    settings: &merge::Settings,
) -> Result<merge::Merged> {
    let started = Instant::now();
    let sidecars: Vec<PathBuf> = inputs.iter().map(|p| sidecar_beside(p)).collect();
    let reads = inputs.iter().chain(&sidecars).map(PathBuf::as_path);
    crate::output::check(output, reads)?;
    let open = || -> Result<Vec<merge::Input>, merge::Error> {
        inputs
            .iter()
            .map(|p| {
                merge_input(p).map_err(|e| {
                    merge::Error::Io(
                        p.display().to_string(),
                        std::io::Error::other(format!("{e:#}")),
                    )
                })
            })
            .collect()
    };
    // A sidecar's files are written before the merged recording takes its place: it is kept only
    // once they are, and they are removed where it isn't.
    let mut beside = Vec::new();
    let merged = write_atomically(output, |file| {
        let merged = merge::merge(&open, settings, &Bars::default(), file)?;
        if let Some(files) = &merged.sidecar {
            write_beside(output, files, &mut beside)?;
        }
        Ok(merged)
    });
    let merged = merged.inspect_err(|_| {
        for p in &beside {
            let _ = fs::remove_file(p);
        }
    })?;
    for note in &merged.notes {
        if note.warns() {
            warn!(target: TARGET, "{note}");
        } else {
            info!(target: TARGET, "{note}");
        }
    }
    let len = fs::metadata(output)?.len();
    info!(
        target: TARGET,
        "{}: {:.2} MB, {} blocks, {} in {:.1} s",
        output.display(),
        len as f64 / 1e6,
        blocks(&merged.header),
        merged.header.content_id,
        started.elapsed().as_secs_f64()
    );
    if let Some(files) = &merged.sidecar {
        let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        info!(target: TARGET, "its sidecar, beside it: {}", names.join(", "));
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use escapement_tickwave_format::annotations::{self, Included};
    use escapement_tickwave_format::writer::generator_file;

    use super::*;
    use crate::convert::convert;
    use crate::convert::tests::{common, sigrok_at, vcd_at};
    use crate::tests::cli;
    use crate::verify::verify_file;

    /// A record whose stamps match the sidecar's tables and one of whose summaries its schema
    /// refuses, as chart's tests break one: an annotation anchor in that recording is refused, as
    /// `tickwave chart` refuses its points, though the annotation is written by hand.
    #[test]
    fn an_annotation_anchor_in_a_recording_with_a_broken_decode_record_is_refused() {
        use escapement_tickwave_format::decode_record as rec;

        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/charts");
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        for d in [&one, &two] {
            fs::create_dir(d).unwrap();
            for name in ["clock.tickwave", "clock.annotations.toml"] {
                fs::copy(fixtures.join(name), d.join(name)).unwrap();
            }
        }
        let (a, b, m) = (
            one.join("clock.tickwave"),
            two.join("clock.tickwave"),
            dir.path().join("m.tickwave"),
        );
        let merge = || {
            let mut args: Vec<std::ffi::OsString> = vec![
                "merge".into(),
                a.clone().into(),
                b.clone().into(),
                "-o".into(),
                m.clone().into(),
            ];
            args.extend(["--level", "3", "--anchor", "@by-hand"].map(Into::into));
            let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
            cli(&args).map_err(|e| format!("{e:#}"))
        };
        // Without a record, the recording is decoded around.
        merge().unwrap();
        let sidecar = record::Tables::Sidecar(&two.join("clock.annotations.toml"));
        let registry = escapement_tickwave_decoders::recipe::registry();
        let (mut file, _, footer) = read_footer(&b).unwrap();
        let recipe = record::recipe_of(&b, &mut file, &footer, sidecar).unwrap();
        let open = escapement_tickwave_view::Recording::open(
            Arc::new(file),
            escapement_tickwave_view::Cache::new(64 << 20),
        )
        .unwrap();
        let w = escapement_tickwave_decode::record::write_with(
            &Arc::new(open),
            &recipe,
            &registry,
            record::tests::options(),
        )
        .unwrap();
        let mut head = w.head.clone();
        let clocks = head.analyses.iter().position(|a| a.id == "clocks").unwrap();
        head.analyses[clocks].summaries[0].fields.push(rec::Field {
            field: 63,
            value: rec::Value::Flag(true),
            span: None,
            driver: None,
        });
        let (payload, _) = rec::payload(&head, &w.density, &w.chains).unwrap();
        record::tests::with_record(&b, Some(&rec::record(&payload)));
        assert_eq!(
            merge().unwrap_err(),
            format!(
                "input 2 (clock): its anchor @by-hand: {}: the recording's decode record is broken",
                two.join("clock.annotations.toml").display()
            )
        );
    }

    #[test]
    fn a_merge_takes_a_stretch_or_two_marks_for_an_input() {
        let dir = tempfile::tempdir().unwrap();
        let testdata = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import");
        let (a, b, m) = (
            dir.path().join("a.tickwave"),
            dir.path().join("b.tickwave"),
            dir.path().join("m.tickwave"),
        );
        let logic = testdata.join("demo-logic.sr");
        let mixed = testdata.join("demo-mixed.vcd");
        convert(
            &sigrok_at(&logic),
            &[],
            None,
            &a,
            &common(&["sigrok", "x.sr", "-o", "x"]),
        )
        .unwrap();
        convert(
            &vcd_at(&mixed),
            &[],
            None,
            &b,
            &common(&["vcd", "x.vcd", "-o", "x"]),
        )
        .unwrap();
        let merge = |flags: &[&str]| {
            let mut args = vec![
                std::ffi::OsString::from("merge"),
                a.clone().into(),
                b.clone().into(),
                "-o".into(),
                m.clone().into(),
            ];
            args.extend(flags.iter().map(std::ffi::OsString::from));
            let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
            cli(&args).map_err(|e| format!("{e:#}"))
        };
        use escapement_tickwave_format::model::Ratio;
        merge(&["--stretch", "2=+1000ppm"]).unwrap();
        let (_, _, head) = read_footer(&m).unwrap();
        let stretches: Vec<_> = head.header.sources.iter().map(|s| s.stretch).collect();
        assert_eq!(stretches, [None, Ratio::new(1001, 1000)]);
        verify_file(&m, &[a.clone(), b.clone()], 64 << 20).unwrap();
        // Two marks: the VCD's 0 at 10 us and its 1 s at 1.00201 s, a stretch of 1.002.
        merge(&["--align", "2=0@10us,1s@1.00201s"]).unwrap();
        let (_, _, head) = read_footer(&m).unwrap();
        let s = &head.header.sources[1];
        assert_eq!(
            (s.stretch, s.origin, s.align),
            (Ratio::new(501, 500), 100, Some(100))
        );
        verify_file(&m, &[a.clone(), b.clone()], 64 << 20).unwrap();
        for (flags, why) in [
            (
                &["--stretch", "2=+1ppm", "--align", "2=0@0,1ms@1ms"][..],
                "input 2 is given a stretch and two marks, which give one each",
            ),
            (
                &["--stretch", "3=+1ppm"],
                "--stretch 3=+1ppm: there are 2 inputs",
            ),
            (
                &["--stretch", "2=+1ppm", "--stretch", "2=-1ppm"],
                "input 2 is given a stretch twice",
            ),
            (
                &["--stretch", "2=fast"],
                "\"fast\": a stretch is a ratio a/b, or a change such as +20ppm",
            ),
            (
                &["--align", "2=0@0,1ms"],
                "expected <input>=<time> or <input>=<x>@<y>,<x>@<y>, got \"2=0@0,1ms\"",
            ),
        ] {
            let err = merge(flags).unwrap_err();
            assert!(err.contains(why), "{flags:?}: {err}");
        }
    }

    #[test]
    fn a_merge_carries_the_sidecar_beside_an_input_and_each_source_has_its_m() {
        let dir = tempfile::tempdir().unwrap();
        let testdata = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import");
        let (a, b, m) = (
            dir.path().join("a.tickwave"),
            dir.path().join("b b.tickwave"),
            dir.path().join("m.tickwave"),
        );
        let logic = testdata.join("demo-logic.sr");
        let logic_session = sigrok_at(&logic);
        convert(
            &logic_session,
            &[],
            None,
            &a,
            &common(&["sigrok", "x.sr", "-o", "x"]),
        )
        .unwrap();
        let mixed = testdata.join("demo-mixed.vcd");
        let mixed_vcd = vcd_at(&mixed);
        convert(
            &mixed_vcd,
            &[],
            None,
            &b,
            &common(&["vcd", "x.vcd", "-o", "x"]),
        )
        .unwrap();
        let (_, _, head) = read_footer(&b).unwrap();
        let id = head.header.content_id;
        // B's sidecar beside it: a generator's file, and a hand-written annotation of its own.
        fs::write(
            dir.path().join("b b.annotations.toml"),
            format!(
                "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
                 include = [\"b b.dec.jsonl\"]\n\n[[annotation]]\nid = \"mine\"\nstart = 3\n"
            ),
        )
        .unwrap();
        fs::write(
            dir.path().join("b b.dec.jsonl"),
            generator_file(
                "dec",
                None,
                id,
                &[r#"{"id":"x/7","start":7,"channels":["libsigrok.D0"]}"#.to_owned()],
            ),
        )
        .unwrap();
        let args = [
            std::ffi::OsString::from("merge"),
            a.clone().into_os_string(),
            b.clone().into_os_string(),
            "-o".into(),
            m.clone().into_os_string(),
        ];
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        cli(&args).unwrap();
        verify_file(&m, &[a, b], 64 << 20).unwrap();
        let (_, _, head) = read_footer(&m).unwrap();
        let h = &head.header;
        let bytes = fs::read(&m).unwrap();
        let files = head
            .read_sidecar(escapement_tickwave_format::decode::from_memory(&bytes))
            .unwrap()
            .map(|s| s.files);
        let files = files.as_ref().expect("bundled");
        let jsonl = &files["m.dec.jsonl"];
        // At 10 MHz the VCD's tick is the recording's: 7 stays 7.
        assert!(
            jsonl.contains(r#""channels":["libsigrok.D0"],"id":"x/7","start":7"#),
            "{jsonl}"
        );
        // `annotations check` passes on the merged bundle.
        let included: Vec<Included<'_>> = files
            .iter()
            .filter(|(n, _)| n.ends_with(".jsonl"))
            .map(|(name, text)| Included { name, text })
            .collect();
        annotations::resolve(
            &files["m.annotations.toml"],
            &included,
            h,
            Some("m.tickwave"),
        )
        .unwrap();
        // Each source's m, which info states.
        let ms: Vec<_> = (0..h.sources.len()).map(|i| h.m(i)).collect();
        assert_eq!(
            ms,
            [
                escapement_tickwave_format::model::Ratio::new(4, 1),
                Some(escapement_tickwave_format::model::Ratio::ONE)
            ]
        );
    }
}
