//! `tickwave skill`: the skills in the repository's `skills` folder, which tell a coding agent how to go
//! about something with tickwave. They come with the program, so they are always of its own version.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use clap::builder::PossibleValuesParser;

use crate::SkillArgs;
use crate::output::write_atomically;

/// A skill, as <https://agentskills.io/specification> has it: a folder of this name with this in its
/// `SKILL.md`.
struct Skill {
    name: &'static str,
    text: &'static str,
}

macro_rules! skills {
    ($($name:literal),* $(,)?) => {
        &[$(Skill {
            name: $name,
            text: include_str!(concat!("../../../skills/", $name, "/SKILL.md")),
        }),*]
    };
}

const SKILLS: &[Skill] = skills![
    "tickwave-embed",
    "tickwave-logic-mso",
    "tickwave-read-capture"
];

pub fn names() -> PossibleValuesParser {
    SKILLS.iter().map(|s| s.name).into()
}

impl Skill {
    /// What it's for, and when an agent takes it up.
    fn description(&self) -> &'static str {
        let mut lines = self.text.lines();
        lines
            .find_map(|l| l.strip_prefix("description: "))
            .unwrap_or_default()
    }

    /// Its text, with this version's in the addresses it gives.
    fn said(&self) -> String {
        (self.text).replace("vX.Y.Z", concat!("v", env!("CARGO_PKG_VERSION")))
    }

    /// Writes it under `skills`, the folder an agent looks in. Whether it was there as it is.
    fn install(&self, skills: &Path) -> Result<(PathBuf, bool)> {
        let folder = skills.join(self.name);
        let file = folder.join("SKILL.md");
        let text = self.said();
        let is_there = fs::read(&file).is_ok_and(|there| there == text.as_bytes());
        if !is_there {
            fs::create_dir_all(&folder)
                .with_context(|| format!("making the folder {}", folder.display()))?;
            write_atomically(&file, |out| Ok(out.write_all(text.as_bytes())?))?;
        }
        Ok((file, is_there))
    }
}

pub fn run(args: &SkillArgs) -> Result<()> {
    let asked = |s: &&Skill| args.name.as_deref().is_none_or(|name| name == s.name);
    let skills = SKILLS.iter().filter(asked);
    let mut said = String::new();
    match (&args.install, &args.name) {
        (Some(folder), _) => {
            let folder = match folder {
                Some(folder) => folder.clone(),
                None => std::env::home_dir().ok_or_else(|| {
                    anyhow!("no home folder to install to: name a folder, as --install=FOLDER")
                })?,
            };
            let folders = folders(&folder);
            for skill in skills {
                for folder in &folders {
                    let (file, is_there) = skill.install(folder)?;
                    let there = if is_there { "  (there already)" } else { "" };
                    said += &format!("{}{there}\n", file.display());
                }
            }
        }
        (None, Some(_)) => said.extend(skills.map(Skill::said)),
        (None, None) => {
            for skill in skills {
                said += &format!("{}\n    {}\n", skill.name, skill.description());
            }
            said += "# `tickwave skill NAME` prints one, and `tickwave skill --install` puts them all \
                     where an agent finds them\n";
        }
    }
    let mut out = io::stdout().lock();
    out.write_all(said.as_bytes())
        .and_then(|()| out.flush())
        .context(crate::question::WRITING)
}

/// Where agents look for skills in `folder`, a project's or somebody's home: the folder they share, and
/// Claude Code's own where it is used.
fn folders(folder: &Path) -> Vec<PathBuf> {
    let claude = folder.join(".claude");
    let mut folders = vec![folder.join(".agents/skills")];
    folders.extend(claude.is_dir().then(|| claude.join("skills")));
    folders
}
