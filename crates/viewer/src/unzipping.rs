//! Zips unzipped on a worker, before their files are taken as a set's.

use std::path::{Path, PathBuf};

use eframe::egui::Context;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_words::tr;

use crate::folders::filename;
use crate::navigation::OpenAt;
use crate::source::{self, At, Item};

/// Zips being unzipped, `names` theirs, before their files are taken with the rest of a set, or
/// added to a merge where `adding`: a Saleae export among them is named after `folder`.
pub struct Unzipping {
    pub names: String,
    pub folder: Option<String>,
    pub adding: bool,
    /// Where what they hold opens.
    pub target: OpenAt,
    pub result: Pending<Result<Vec<Item>, String>>,
}

impl Unzipping {
    /// Unzips the zips at places `zips` of `items`, their deflated files into spool files in
    /// `spools`, to go with the items at places `rest`, as the Open page's unzip worker hands them
    /// on; or says why it can't. Without a `folder`, their export is named after the first zip.
    pub fn start(
        ctx: &Context,
        items: &[Item],
        (zips, rest): (&[usize], &[usize]),
        folder: Option<String>,
        adding: bool,
        spools: &Path,
    ) -> Result<Self, String> {
        let zips: Vec<PathBuf> = (zips.iter())
            .filter_map(|&z| match &items[z].at {
                At::Path(path) => Some(path.clone()),
                _ => None,
            })
            .collect();
        let mut taken: Vec<Item> = rest.iter().map(|&r| items[r].clone()).collect();
        let stem = |z: &PathBuf| z.file_stem().map(|s| s.to_string_lossy().into_owned());
        let folder = folder.or_else(|| zips.first().and_then(stem));
        let names: Vec<String> = zips.iter().map(|z| filename(z)).collect();
        let names = names.join(", ");
        let spools = spools.to_owned();
        let started = Pending::spawn(ctx, "tickwave unzip", move || {
            for zip in &zips {
                taken.extend(source::unzip(zip, &spools)?);
            }
            Ok(taken)
        });
        let result = started
            .map_err(|why| tr!("Could not start unzipping {name}: {why}", name = names, why))?;
        Ok(Self {
            names,
            folder,
            adding,
            target: OpenAt::default(),
            result,
        })
    }
}
