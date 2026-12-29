//! `tickwave annotations`: a sidecar checked against its recording, with its decoded items and its
//! persistence views where asked.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use escapement_tickwave_decode::recipe::Stop;
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::decode::Footer;
use tracing::info;

use crate::recording::read_footer;
use crate::sidecar::{SidecarFiles, included, load_sidecar};
use crate::words::{annotations, complain};
use crate::{Exit, TARGET, check, persistence};

/// The JSON `annotations check --json` prints: the annotations alone, or with `--cite` or
/// `--persistence` an object of them with what is cited and the tables checked.
fn check_json(
    annotations: Vec<serde_json::Value>,
    cited: Option<&[check::Cited]>,
    tables: Option<&[String]>,
) -> Result<serde_json::Value> {
    if cited.is_none() && tables.is_none() {
        return Ok(serde_json::Value::Array(annotations));
    }
    let mut printed = serde_json::json!({ "annotations": annotations });
    if let Some(c) = cited {
        printed["cited"] = serde_json::to_value(c)?;
    }
    if let Some(t) = tables {
        printed["persistence"] = (t.iter())
            .map(|id| serde_json::json!({ "id": id }))
            .collect();
    }
    Ok(printed)
}

/// The recording with the sidecar `files`, as a view opens it, for its `[[persistence]]` tables.
pub fn with_files(
    recording: &Path,
    files: &SidecarFiles,
) -> Result<Arc<escapement_tickwave_view::Recording>> {
    let file = fs::File::open(recording)?;
    let cache = escapement_tickwave_view::Cache::new(64 << 20);
    let rec = escapement_tickwave_view::Recording::open(Arc::new(file), cache)
        .with_context(|| format!("reading {}", recording.display()))?;
    Ok(Arc::new(rec.with_sidecar(&files[0].1, &included(files))?))
}

/// Checks a sidecar against its recording, the JSON written to `out`.
#[expect(clippy::too_many_arguments, reason = "each is the check's own")]
pub fn check_annotations(
    registry: &escapement_tickwave_decode::recipe::Registry,
    recording: &Path,
    sidecar: &Path,
    json: bool,
    decode: bool,
    full: bool,
    cite: &[String],
    persistence: &[String],
    out: &mut dyn Write,
) -> Result<()> {
    let (_, _, head) = read_footer(recording)?;
    let (resolved, files) = load_sidecar(&head.header, recording, sidecar)?;
    let rec = match persistence {
        [] => None,
        _ => Some(with_files(recording, &files)?),
    };
    // The views asked for that need the decode, by `Persistence::decodes`, as the check and a
    // render take them.
    let mut decoded = vec![];
    if let Some(rec) = &rec {
        let tables = rec.persistences()?;
        for id in persistence {
            if let Some(t) = tables.iter().find(|t| t.id() == id)
                && t.decodes(rec)?
            {
                decoded.push(id.clone());
            }
        }
    }
    if decode || !cite.is_empty() || !decoded.is_empty() {
        let asked = Asked {
            items: decode || !cite.is_empty() || !resolved.pending.is_empty(),
            cite,
            persistence,
            decoded: &decoded,
        };
        return check_decoded(
            registry, recording, sidecar, &head, &files, &resolved, json, full, &asked, out,
        );
    }
    let mut problems = vec![];
    let checked = match &rec {
        None => vec![],
        Some(rec) => {
            let checked =
                persistence::check(registry, rec, persistence, &|_| false, &mut problems)?;
            checked.into_iter().map(|(id, _)| id).collect()
        }
    };
    if json {
        let tables = (!persistence.is_empty()).then_some(&checked[..]);
        let printed = check_json(undecoded(&resolved)?, None, tables)?;
        writeln!(out, "{}", serde_json::to_string_pretty(&printed)?)?;
    } else {
        let all = &resolved.annotations;
        let generated = all.iter().filter(|a| a.source.is_some()).count();
        let waiting = match resolved.pending.len() {
            0 => String::new(),
            1 => ", and 1 alias of a decoded item, which a decode resolves".into(),
            n => format!(", and {n} aliases of decoded items, which a decode resolves"),
        };
        info!(
            target: TARGET,
            "{}: {}, {} hand-written and {generated} generated, all check{waiting}",
            sidecar.display(),
            annotations(all.len() as u64),
            all.len() - generated
        );
        let (analyses, _) = annotations::analyses(&files[0].1, &included(&files), &head.header);
        if let Some(untried) = untried(analyses.len()) {
            info!(target: TARGET, "{}: {untried}", sidecar.display());
        }
        if !checked.is_empty() {
            info!(target: TARGET, "{}: {}", sidecar.display(), tables_checked(checked.len()));
        }
    }
    for problem in &problems {
        complain(format_args!("{}: {problem}", sidecar.display()));
    }
    match problems.len() {
        0 => Ok(()),
        1 => bail!("1 problem"),
        n => bail!("{n} problems"),
    }
}

/// `resolved`'s annotations as `--json` prints them without a decode. An alias of a decoded item has
/// its `ref` and no span until one resolves it (ANNOTATIONS.md, "Resolved annotations").
fn undecoded(resolved: &annotations::Checked) -> Result<Vec<serde_json::Value>> {
    let mut list = (resolved.annotations.iter())
        .map(serde_json::to_value)
        .collect::<serde_json::Result<Vec<_>>>()?;
    for (at, alias) in &resolved.pending {
        let mut alias = serde_json::to_value(alias)?;
        alias["source"] = serde_json::Value::Null;
        list.insert((*at).min(list.len()), alias);
    }
    Ok(list)
}

/// That `n` decoders weren't looked at, which "all check" would leave unsaid.
fn untried(n: usize) -> Option<String> {
    let its = match n {
        0 => return None,
        1 => "its decoder wasn't".to_owned(),
        n => format!("its {n} decoders weren't"),
    };
    Some(format!(
        "{its} tried: --decode finds one that isn't there or a setting it doesn't take"
    ))
}

/// `n` persistence tables found an occurrence of each anchor in.
fn tables_checked(n: usize) -> String {
    match n {
        1 => "1 persistence view has an occurrence of each anchor".into(),
        n => format!("{n} persistence views have an occurrence of each anchor"),
    }
}

/// What a check that decodes was asked for.
pub struct Asked<'a> {
    /// Whether it says what it resolved of the decoded items: `--decode` or `--cite` asked, or the
    /// sidecar has aliases of decoded items.
    pub items: bool,
    pub cite: &'a [String],
    pub persistence: &'a [String],
    /// The views of `persistence` that need the decode.
    pub decoded: &'a [String],
}

/// Where a check's decoded items came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Resolved {
    /// The decode record, and a pass from the start compared with it (`--full`).
    Compared,
    Record,
    /// A pass from the start alone.
    Pass,
}

/// The lines a check that decodes says what it decoded for: `aliases` aliases of decoded items and
/// `cites` citations where `items`, and each of the persistence views `decoded` names.
fn decoded_lines(
    how: Resolved,
    items: bool,
    aliases: usize,
    cites: usize,
    decoded: &[String],
) -> Vec<String> {
    let mut lines = vec![];
    if items {
        let aliases = match aliases {
            1 => "1 alias of a decoded item".to_owned(),
            n => format!("{n} aliases of decoded items"),
        };
        let cited = match cites {
            1 => "1 citation".to_owned(),
            n => format!("{n} citations"),
        };
        lines.push(match how {
            Resolved::Compared => format!(
                "resolved {aliases} and {cited} from the decode record and by a pass from the \
                 start, and compared them"
            ),
            Resolved::Record => format!("resolved {aliases} and {cited} from the decode record"),
            Resolved::Pass => format!("decoded the recording for {aliases} and {cited}"),
        });
    }
    let quoted: Vec<String> = decoded.iter().map(|id| format!("{id:?}")).collect();
    let views = match &quoted[..] {
        [] => return lines,
        [one] => format!("persistence view {one}"),
        [rest @ .., last] => format!("persistence views {} and {last}", rest.join(", ")),
    };
    lines.push(match how {
        Resolved::Pass => format!("decoded the recording for {views}"),
        Resolved::Compared | Resolved::Record => format!("read the decode record for {views}"),
    });
    lines
}

/// `check --decode` and `--cite`, and `--persistence` of a view that needs the decode: the
/// sidecar's decoded items resolved and its citations checked through `registry`, the JSON
/// written to `out`, with each problem; with `full`, each item from the record compared with an
/// unbroken pass's.
#[expect(clippy::too_many_arguments, reason = "each is the check's own")]
pub fn check_decoded(
    registry: &escapement_tickwave_decode::recipe::Registry,
    recording: &Path,
    sidecar: &Path,
    footer: &Footer,
    files: &SidecarFiles,
    resolved: &annotations::Checked,
    json: bool,
    full: bool,
    asked: &Asked,
    out: &mut dyn Write,
) -> Result<()> {
    let Asked {
        cite, persistence, ..
    } = *asked;
    let included = included(files);
    let decoded = |how| {
        check::decode(
            registry,
            recording,
            footer,
            &files[0].1,
            &included,
            resolved,
            cite,
            how,
        )
    };
    let mut d = decoded(check::How {
        record: true,
        parts: full,
    })?;
    // Without a current record the first decode was the pass from the start: nothing to compare.
    let compared = full && d.from_record;
    let mut stops: Vec<String> = d.stops.iter().map(Stop::to_string).collect();
    if compared {
        let pass = decoded(check::How {
            record: false,
            parts: true,
        })?;
        let differs = check::compared(&d, &pass);
        d.problems.extend(differs);
        // The record is current, so a decoder that stops isn't the one that wrote it.
        if !pass.stops.is_empty() {
            let from_start = |s: &Stop| format!("{}the pass from the start: {s}", check::DIFFERS);
            stops = pass.stops.iter().map(from_start).collect();
        }
    }
    d.problems.extend(stops);
    let rec = with_files(recording, files)?;
    let hand = &files[0].1;
    d.problems.extend(check::persistence_bound(
        registry,
        &rec,
        &footer.header,
        hand,
        &included,
    ));
    let checked = match persistence {
        [] => vec![],
        ids => {
            let named = |id: &str| {
                let id = format!("({id:?}): ");
                d.problems.iter().any(|p| p.contains(&id))
            };
            let mut problems = vec![];
            let checked = persistence::check(registry, &rec, ids, &named, &mut problems)?;
            d.problems.extend(problems);
            checked.into_iter().map(|(id, _)| id).collect()
        }
    };
    if json {
        let cited = (!cite.is_empty()).then_some(&d.cited[..]);
        let tables = (!persistence.is_empty()).then_some(&checked[..]);
        let printed = check_json(d.annotations, cited, tables)?;
        writeln!(out, "{}", serde_json::to_string_pretty(&printed)?)?;
    } else {
        let how = match (compared, d.from_record) {
            (true, _) => Resolved::Compared,
            (false, true) => Resolved::Record,
            (false, false) => Resolved::Pass,
        };
        let (aliases, cites) = (resolved.pending.len(), cite.len());
        for line in decoded_lines(how, asked.items, aliases, cites, asked.decoded) {
            info!(target: TARGET, "{}: {line}", sidecar.display());
        }
        if !checked.is_empty() {
            info!(target: TARGET, "{}: {}", sidecar.display(), tables_checked(checked.len()));
        }
    }
    for problem in &d.problems {
        complain(format_args!("{}: {problem}", sidecar.display()));
    }
    match &d.problems[..] {
        [] => Ok(()),
        [only] if check::record_exit(only) == Some(check::NO_RECORD_EXIT) => {
            Err(check::OnlyNoRecord.into())
        }
        [only] if let Some(status) = check::record_exit(only) => Err(Exit(status).into()),
        // A difference is tickwave's fault, as a broken record is (DECODING.md, "From the command
        // line").
        all if all.iter().all(|p| {
            p.starts_with(check::DIFFERS)
                || check::record_exit(p) == Some(check::BROKEN_RECORD_EXIT)
        }) =>
        {
            Err(Exit(check::BROKEN_RECORD_EXIT).into())
        }
        [_] => bail!("1 problem"),
        all => bail!("{} problems", all.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A check names the persistence views it decoded for; the aliases and citations only where it
    /// says what it resolved of the decoded items, in their words as before.
    #[test]
    fn a_check_that_decodes_says_what_for() {
        let views = |ids: &[&str]| ids.iter().map(|&s| s.to_owned()).collect::<Vec<_>>();
        assert_eq!(
            decoded_lines(Resolved::Pass, false, 0, 0, &views(&["reads"])),
            ["decoded the recording for persistence view \"reads\""]
        );
        assert_eq!(
            decoded_lines(Resolved::Record, false, 0, 0, &views(&["a", "b", "c"])),
            ["read the decode record for persistence views \"a\", \"b\" and \"c\""]
        );
        assert_eq!(
            decoded_lines(Resolved::Pass, true, 1, 2, &views(&["reads"])),
            [
                "decoded the recording for 1 alias of a decoded item and 2 citations",
                "decoded the recording for persistence view \"reads\""
            ]
        );
        assert_eq!(
            decoded_lines(Resolved::Compared, true, 0, 1, &[]),
            [
                "resolved 0 aliases of decoded items and 1 citation from the decode record and by \
                 a pass from the start, and compared them"
            ]
        );
    }
}
