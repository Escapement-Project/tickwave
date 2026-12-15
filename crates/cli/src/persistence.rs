//! `tickwave annotations check --persistence`: a persistence view a page shows, held to its
//! recording (ANNOTATIONS.md, "Persistence"). Each table is folded as `tickwave render` folds it,
//! and the fold stops once each of its anchors has an occurrence in its span, so it counts none.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use escapement_tickwave_decode::recipe::Registry;
use escapement_tickwave_render::{Ask, Decode, Error, render_with};
use escapement_tickwave_view::persistence::{Anchor, Persistence, SpanOf, key_words};
use escapement_tickwave_view::{ChannelKind, Recording};

/// Whether table `t` of `rec`'s sidecar needs the decode: an anchor of decoded items, a `paint` an
/// analysis of the sidecar may drive, or a span `@<id>` that names an alias of a decoded item, as
/// an id no annotation of the sidecar has names. `annotations check --persistence` and `tickwave
/// render --persistence` bind the decoders where it does, and only there.
pub fn decodes(rec: &Recording, t: &Persistence) -> Result<bool> {
    let decoded = (t.anchors().iter()).any(|a| matches!(a, Anchor::Decoded { .. }));
    let analyses = rec.analyses().is_ok_and(|(a, _)| !a.is_empty());
    let alias = match t.span() {
        Some(SpanOf::Annotation { id }) => !names_annotation(rec, id)?,
        _ => false,
    };
    Ok(decoded || (analyses && t.paint().is_some()) || alias)
}

/// Each of `ids`, a `[[persistence]]` table of `rec`'s sidecar, folded until each of its anchors
/// has an occurrence in its span, decoding through `registry` where it needs to: the ids that
/// check, each with the occurrences its fold had taken when it stopped, and a problem for each
/// that doesn't. A table whose id `skip` holds is left alone, as another problem names it already.
pub fn check(
    registry: &Registry,
    rec: &Arc<Recording>,
    ids: &[String],
    skip: &dyn Fn(&str) -> bool,
    problems: &mut Vec<String>,
) -> Result<Vec<(String, u64)>> {
    let tables = rec.persistences()?;
    let mut checked = vec![];
    for id in ids {
        let Some(table) = tables.iter().find(|t| t.id() == id) else {
            problems.push(format!(
                "--persistence {id}: the sidecar has no [[persistence]] table {id:?}"
            ));
            continue;
        };
        if skip(id) {
            continue;
        }
        let decode = match decodes(rec, table)? {
            true => Decode::bind(rec, registry, None, None)?,
            false => None,
        };
        let found = RefCell::new(vec![0; table.anchors().len()]);
        let stop = AtomicBool::new(false);
        // The check counts no pixel, so the fold's grid is as small as a render's gets.
        let ask = Ask::fold(table.clone()).width(1.0).scale(1.0);
        let ended = render_with(rec, &ask, decode, &stop, &|a, folded, _| {
            let mut found = found.borrow_mut();
            if let Some(f) = found.get_mut(a) {
                *f = folded;
            }
            if found.iter().all(|&f| f > 0) {
                stop.store(true, Ordering::Relaxed);
            }
        });
        let found = found.into_inner();
        match ended {
            _ if stop.load(Ordering::Relaxed) => checked.push((id.clone(), found.iter().sum())),
            Ok(_) => {
                let none = key_words(0, Some(0), true, table.span().is_some());
                for (a, anchor) in table.anchors().iter().enumerate() {
                    if found[a] > 0 {
                        continue;
                    }
                    let why = match unavailable(rec, anchor) {
                        Some(name) => {
                            format!("no occurrence: {name} is unavailable to this version")
                        }
                        None => none.clone(),
                    };
                    problems.push(match table.anchors().len() {
                        1 => format!("--persistence {id}: {why}"),
                        _ => format!(
                            "--persistence {id}: anchor {}: {why}",
                            anchor.text(rec.channels())
                        ),
                    });
                }
            }
            Err(Error::Persistence(why)) => problems.push(format!("--persistence {id}: {why}")),
            Err(e) => problems.push(format!("--persistence {id}: {e}")),
        }
    }
    Ok(checked)
}

/// Whether `rec`'s sidecar gives an annotation, hand-written or generated, the id `id`; where it
/// doesn't, a span `@<id>` names an alias of a decoded item, which the decode finds.
pub fn names_annotation(rec: &Recording, id: &str) -> Result<bool> {
    let mut after = None;
    loop {
        let page = rec.try_markers(0..rec.length(), after, 1 << 12)?;
        if page.entries.iter().any(|m| m.annotation.id == id) {
            return Ok(true);
        }
        match page.next {
            Some(next) => after = Some(next),
            None => return Ok(false),
        }
    }
}

/// The channel an edge anchor is on, where this version can't read it.
fn unavailable(rec: &Recording, anchor: &Anchor) -> Option<String> {
    let Anchor::Edge { channel, .. } = anchor else {
        return None;
    };
    let c = rec.channels().get(*channel)?;
    matches!(c.kind, ChannelKind::Unavailable).then(|| c.name.clone())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::record::tests::{TABLES, registry, swd};

    /// Three SWD sessions, an edge every 10 ns from tick 100, and a 1.3 sidecar beside them of the
    /// sessions' [[decode]] tables and `body`.
    fn case(body: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let rec = dir.path().join("s.tickwave");
        swd(&rec, &[60, 90, 40]);
        let (_, _, f) = crate::read_footer(&rec).unwrap();
        let sidecar = rec.with_extension("annotations.toml");
        let text = format!(
            "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{}\"\n{TABLES}{body}",
            f.header.content_id
        );
        fs::write(&sidecar, text).unwrap();
        (dir, rec, sidecar)
    }

    fn opened(rec: &Path, sidecar: &Path) -> Arc<Recording> {
        crate::with_files(rec, &crate::read_sidecar(sidecar).unwrap()).unwrap()
    }

    /// `check` of `ids`: the ids that check, and each problem.
    fn checked(rec: &Path, sidecar: &Path, ids: &[&str]) -> (Vec<String>, Vec<String>) {
        let ids: Vec<String> = ids.iter().map(|&i| i.to_owned()).collect();
        let mut problems = vec![];
        let rec = opened(rec, sidecar);
        let ok = check(&registry(), &rec, &ids, &|_| false, &mut problems).unwrap();
        (ok.into_iter().map(|(id, _)| id).collect(), problems)
    }

    /// `annotations check --json --persistence` of `ids`, and how it ends.
    fn printed(rec: &Path, sidecar: &Path, ids: &[&str]) -> (Result<()>, serde_json::Value) {
        let ids: Vec<String> = ids.iter().map(|&i| i.to_owned()).collect();
        let mut out = vec![];
        let ended = crate::check_annotations(rec, sidecar, true, false, false, &[], &ids, &mut out);
        let printed = serde_json::from_slice(&out).unwrap_or_default();
        (ended, printed)
    }

    const TABLE: &str = r#"
[[persistence]]
id = "{id}"
anchor = "{anchor}"
around = "-20ns..40ns"
{extra}
traces = [{ channel = "SWCLK" }{trace}]
"#;

    fn table(id: &str, anchor: &str, extra: &str, trace: &str) -> String {
        (TABLE.replace("{id}", id).replace("{anchor}", anchor))
            .replace("{extra}", extra)
            .replace("{trace}", trace)
    }

    #[test]
    fn a_table_checks_once_each_anchor_has_an_occurrence_in_its_span() {
        let body = [
            table("clk", "SWCLK:rise", "", ""),
            // SWCLK rises at 100 and falls at 110.
            table("early", "SWCLK:rise", "span = \"0ns..105ns\"", ""),
            table("quiet", "SWCLK:rise", "span = \"0ns..95ns\"", ""),
            table(
                "pair",
                "SWCLK:rise",
                "span = \"0ns..105ns\"",
                ", { channel = \"SWDIO\", anchor = \"SWCLK:fall\" }",
            ),
            table("everywhere", "SWCLK:fall", "", ""),
        ]
        .concat();
        let (_dir, rec, sidecar) = case(&body);
        let (ok, problems) = checked(
            &rec,
            &sidecar,
            &["clk", "early", "quiet", "pair", "nope", "everywhere"],
        );
        assert_eq!(ok, ["clk", "early", "everywhere"]);
        assert_eq!(
            problems,
            [
                "--persistence quiet: no occurrence in its span",
                "--persistence pair: anchor SWCLK:fall: no occurrence in its span",
                "--persistence nope: the sidecar has no [[persistence]] table \"nope\"",
            ]
        );
    }

    /// A recording of more rises than a fold's step takes: the check stops after its first.
    #[test]
    fn a_check_stops_at_the_first_occurrences_it_folds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long.tickwave");
        swd(&path, &[1_500]);
        let (_, _, f) = crate::read_footer(&path).unwrap();
        let sidecar = path.with_extension("annotations.toml");
        let text = format!(
            "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{}\"\n{}",
            f.header.content_id,
            table("clk", "SWCLK:rise", "", "")
        );
        fs::write(&sidecar, text).unwrap();
        let rec = opened(&path, &sidecar);
        let c = rec.channel("SWCLK").unwrap();
        let never = AtomicBool::new(false);
        let rises = rec.edge_count(c, 0, rec.length(), &never).unwrap() / 2;
        assert!(rises > 2 << 16, "{rises} rises");
        let mut problems = vec![];
        let ok = check(
            &registry(),
            &rec,
            &["clk".into()],
            &|_| false,
            &mut problems,
        )
        .unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        let [(id, folded)] = &ok[..] else {
            panic!("{ok:?}")
        };
        assert_eq!(id, "clk");
        assert!(0 < *folded && *folded < rises, "{folded} of {rises}");
    }

    #[test]
    fn json_lists_the_tables_checked_beside_the_annotations() {
        let (_dir, rec, sidecar) = case(&table("clk", "SWCLK:rise", "", ""));
        let mut out = vec![];
        let ids = ["clk".to_owned()];
        crate::check_annotations(&rec, &sidecar, true, false, false, &[], &ids, &mut out).unwrap();
        let printed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(
            printed,
            serde_json::json!({ "annotations": [], "persistence": [{ "id": "clk" }] })
        );
    }

    /// A decoded anchor, or a paint an analysis may drive, decodes as `--decode` does: without a
    /// record, the record's problem is the only one, and the table checks.
    #[test]
    fn a_table_the_decode_feeds_decodes_as_decode_does() {
        let painted = "paint = { channel = \"SWDIO\", role = \"target\" }";
        let body = [
            table("reads", "swd/transfer", "", ""),
            table("painted", "SWCLK:rise", painted, ""),
            table("edges", "SWCLK:rise", "", ""),
        ]
        .concat();
        let (_dir, rec, sidecar) = case(&body);
        for id in ["reads", "painted"] {
            let (ended, printed) = printed(&rec, &sidecar, &[id]);
            assert!(
                ended.unwrap_err().is::<crate::check::OnlyNoRecord>(),
                "{id}: the missing record alone"
            );
            assert_eq!(printed["persistence"], serde_json::json!([{ "id": id }]));
        }
        // An edge anchor with no paint needs no decode, so no record either.
        let (ended, _) = printed(&rec, &sidecar, &["edges"]);
        ended.unwrap();
    }

    /// A table the decode check names already isn't named again by `--persistence`.
    #[test]
    fn a_table_with_a_decode_problem_is_named_once() {
        let (_dir, rec, sidecar) = case(&table("kind", "swd/transfr", "", ""));
        let (ended, _) = printed(&rec, &sidecar, &["kind"]);
        // The kind's, and the missing record's.
        assert_eq!(ended.unwrap_err().to_string(), "2 problems");
    }

    /// `check --decode` holds a table's kinds and paint role to the decoders that bind, in the
    /// words a render of the table gives.
    #[test]
    fn decode_holds_kinds_and_roles_to_the_decoders_in_a_renders_words() {
        let body = [
            table("kind", "swd/transfr", "", ""),
            table(
                "role",
                "SWCLK:rise",
                "paint = { channel = \"SWDIO\", role = \"targt\" }",
                "",
            ),
            table(
                "fine",
                "swd/transfer",
                "paint = { channel = \"SWDIO\", role = \"target\" }",
                "",
            ),
        ]
        .concat();
        let (_dir, path, sidecar) = case(&body);
        let rec = opened(&path, &sidecar);
        let files = crate::read_sidecar(&sidecar).unwrap();
        let (_, _, f) = crate::read_footer(&path).unwrap();
        let included = crate::included(&files);
        let problems =
            crate::check::persistence_bound(&registry(), &rec, &f.header, &files[0].1, &included);
        let rendered = |id: &str| {
            let table = (rec.persistences().unwrap().into_iter())
                .find(|t| t.id() == id)
                .unwrap();
            let decode = Decode::bind(&rec, &registry(), None, None).unwrap();
            let never = AtomicBool::new(false);
            match render_with(&rec, &Ask::fold(table), decode, &never, &|_, _, _| {}) {
                Err(Error::Persistence(why)) => why,
                other => panic!("{id}: {:?}", other.map(|_| ())),
            }
        };
        assert_eq!(
            problems,
            [
                format!("persistence 1 (\"kind\"): {}", rendered("kind")),
                format!("persistence 2 (\"role\"): {}", rendered("role")),
            ]
        );
        assert_eq!(
            problems[0],
            "persistence 1 (\"kind\"): anchor \"swd/transfr\": decoder swd declares no kind \
             \"transfr\""
        );
    }

    /// One rule decides whether a table needs the decode: a span a hand-written annotation's id
    /// names doesn't, so its check runs without one and without a record; one an alias of a decoded
    /// item names does, as a decoded anchor and a paint an analysis may drive do.
    #[test]
    fn a_hand_written_span_is_checked_without_a_decode() {
        let annotations = "[[annotation]]\nid = \"hand\"\nstart = 0\nend = 600\n\n\
                           [[annotation]]\nid = \"read\"\nref = \"swd/transfer/100\"\n";
        let painted = "paint = { channel = \"SWDIO\", role = \"target\" }";
        let body = [
            annotations,
            &table("hand", "SWCLK:rise", "span = \"@hand\"", ""),
            &table("alias", "SWCLK:rise", "span = \"@read\"", ""),
            &table("reads", "swd/transfer", "", ""),
            &table("painted", "SWCLK:rise", painted, ""),
        ]
        .concat();
        let (_dir, path, sidecar) = case(&body);
        let rec = opened(&path, &sidecar);
        let tables = rec.persistences().unwrap();
        let decodes = |id: &str| {
            let t = tables.iter().find(|t| t.id() == id).unwrap();
            decodes(&rec, t).unwrap()
        };
        assert!(!decodes("hand"));
        assert!(decodes("alias") && decodes("reads") && decodes("painted"));
        // No decoder at hand: the check binds none for it.
        let mut problems = vec![];
        let ids = ["hand".to_owned()];
        let none = Registry::default();
        let checked = check(&none, &rec, &ids, &|_| false, &mut problems).unwrap();
        assert_eq!((checked.len(), problems), (1, vec![]));
        // Checked as a page would: no decode, so no missing record to name.
        let (ended, printed) = printed(&path, &sidecar, &["hand"]);
        ended.unwrap();
        assert_eq!(
            printed["persistence"],
            serde_json::json!([{ "id": "hand" }])
        );
    }
}
