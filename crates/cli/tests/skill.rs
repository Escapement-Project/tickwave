//! The skills for coding agents: that they're what the standard has, that all they name is there, and that
//! `tickwave skill` puts them where an agent looks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const FOLDER: &str = "../../skills";
/// Those for work on tickwave itself, which the program doesn't have.
const OWN: &str = "../../.agents/skills";

fn tickwave(args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tickwave"));
    command.args(args).output().unwrap()
}

fn said(args: &[&str]) -> String {
    let out = tickwave(args);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {err}");
    String::from_utf8(out.stdout).unwrap()
}

/// The skills in `folder`, each with its text.
fn skills_in(folder: &str) -> BTreeMap<String, String> {
    let folders = fs::read_dir(folder).unwrap().map(|f| f.unwrap());
    let skill = |f: fs::DirEntry| {
        let text = fs::read_to_string(f.path().join("SKILL.md")).unwrap();
        (f.file_name().into_string().unwrap(), text)
    };
    folders.map(skill).collect()
}

fn skills() -> BTreeMap<String, String> {
    skills_in(FOLDER)
}

/// <https://agentskills.io/specification>, which other agents hold them to.
#[test]
fn each_is_what_the_standard_has() {
    for (name, text) in skills().into_iter().chain(skills_in(OWN)) {
        let rest = text.strip_prefix("---\n").unwrap();
        let (head, body) = rest.split_once("\n---\n").unwrap();
        let head: BTreeMap<&str, &str> = (head.lines())
            .map(|line| line.split_once(": ").unwrap())
            .collect();
        assert_eq!(head["name"], name);
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        assert!(name.len() <= 64 && name.chars().all(plain), "{name}");
        let description = head["description"];
        assert!((1..=1024).contains(&description.len()), "{name}");
        // A plain YAML value, which either of these would end.
        assert!(
            !description.contains(": ") && !description.contains(" #"),
            "{name}"
        );
        assert!(body.lines().count() < 500, "{name}");
    }
}

/// Every one in the folder comes with the program, and is printed as it is but for the version.
#[test]
fn the_program_has_them_all() {
    let list = said(&["skill"]);
    let names: BTreeSet<&str> = (list.lines())
        .filter(|l| !l.starts_with([' ', '#']))
        .collect();
    let skills = skills();
    assert_eq!(names, skills.keys().map(String::as_str).collect());
    let version = concat!("v", env!("CARGO_PKG_VERSION"));
    for (name, text) in &skills {
        let printed = said(&["skill", name]);
        assert_eq!(printed, text.replace("vX.Y.Z", version));
        let description = text.lines().find_map(|l| l.strip_prefix("description: "));
        assert!(list.contains(description.unwrap()), "{name}");
    }
}

/// What the program's help has of each command, asked once for each.
#[derive(Default)]
struct Helps(BTreeMap<Vec<String>, String>);

impl Helps {
    fn of(&mut self, command: &[String]) -> &str {
        self.0.entry(command.to_vec()).or_insert_with(|| {
            let args: Vec<&str> = command.iter().map(String::as_str).collect();
            said(&[&args[..], &["--help"]].concat())
        })
    }

    fn has_command(&mut self, command: &[String], name: &str) -> bool {
        let commands = self.of(command).split_once("\nCommands:\n");
        let commands = commands.and_then(|c| c.1.split("\n\n").next());
        commands.is_some_and(|c| c.lines().any(|l| l.split_whitespace().next() == Some(name)))
    }

    fn has_option(&mut self, command: &[String], option: &str) -> bool {
        let words = |l: &str| l.trim().starts_with('-').then(|| l.trim().to_owned());
        let options = self.of(command).lines().filter_map(words);
        let mut options = options.flat_map(|l| {
            let words = l.split([' ', ',', '=', '[']).map(str::to_owned);
            words.collect::<Vec<_>>()
        });
        options.any(|o| o == option)
    }
}

/// The text's code: each line of a block, and each span in a line.
fn code(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (k, part) in text.split("\n```").enumerate() {
        match k % 2 {
            1 => found.extend(part.lines().skip(1).map(str::to_owned)),
            _ => found.extend(part.split('`').skip(1).step_by(2).map(str::to_owned)),
        }
    }
    found
}

/// Each command they give is one the program has, with options that command takes.
#[test]
fn every_command_and_option_they_name_is_there() {
    let mut helps = Helps::default();
    let mut every: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut alone = Vec::new();
    for (skill, text) in skills() {
        let mut held = 0;
        for code in code(&text) {
            let mut words = code.split_whitespace().peekable();
            let options = |words: Vec<&str>| -> Vec<String> {
                let options = words
                    .into_iter()
                    .filter(|w| w.starts_with('-') && w.len() > 1);
                options
                    .map(|w| w.split('=').next().unwrap().to_owned())
                    .collect()
            };
            if words.peek().is_some_and(|w| w.starts_with('-')) {
                alone.extend(
                    options(words.collect())
                        .into_iter()
                        .map(|o| (skill.clone(), o)),
                );
                continue;
            }
            // The name alone is the program's, or the Python package's.
            let first = (words.next() == Some("tickwave")).then(|| words.peek());
            if first.flatten().is_none_or(|w| w.starts_with('<')) {
                continue;
            }
            let mut command = Vec::new();
            while let Some(word) = words.next_if(|w| helps.has_command(&command, w)) {
                command.push(word.to_owned());
            }
            let rest: Vec<&str> = words.collect();
            assert!(!command.is_empty(), "{skill}: `{code}` is no command");
            for option in options(rest.clone()) {
                let is_there = helps.has_option(&command, &option);
                assert!(is_there, "{skill}: `{code}`: no {option}");
            }
            if command == ["skill"] && rest.first().is_some_and(|w| !w.starts_with('-')) {
                said(&["skill", rest[0]]);
            }
            every.insert(command);
            held += 1;
        }
        assert!(held > 2, "{skill}: only {held} commands were found in it");
    }
    // One named by itself is an option of some command that they give, or a CSS variable the elements read.
    let elements = fs::read_to_string("../../web/README.md").unwrap();
    let (_, styling) = elements.split_once("\n### Styling\n").unwrap();
    for (skill, option) in alone {
        let mut commands = every.iter();
        let is_there = styling.contains(&format!("`{option}`"))
            || commands.any(|command| helps.has_option(command, &option));
        assert!(is_there, "{skill}: no command here has {option}");
    }
}

/// The sidecar that the one on embedding shows is one that checks, decoders and all.
#[test]
fn the_sidecar_it_shows_checks() {
    let text = &skills()["tickwave-embed"];
    let (_, block) = text.split_once("```toml\n").unwrap();
    let id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";
    let shown = block.split("```").next().unwrap().replace("blake3:…", id);
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("x.tickwave");
    fs::copy("../../web/fixtures/identify-swd.tickwave", &recording).unwrap();
    fs::write(dir.path().join("x.annotations.toml"), shown).unwrap();
    let recording = recording.to_str().unwrap();
    // As its steps go: without the record the check says so by its status.
    let check = ["annotations", "check", recording, "--decode"];
    assert_eq!(tickwave(&check).status.code(), Some(3));
    said(&["decode", recording, "--record"]);
    said(&check);
}

/// Where Claude Code looks too, only if somebody there uses it. One of another version is replaced.
#[test]
fn they_are_installed_where_an_agent_looks() {
    let dir = tempfile::tempdir().unwrap();
    let at = |path: &str| dir.path().join(path);
    let install = |more: &[&str]| -> Vec<String> {
        let into = format!("--install={}", dir.path().display());
        let said = said(&[&["skill", &into], more].concat());
        said.lines().map(str::to_owned).collect()
    };
    let one = "tickwave-embed/SKILL.md";
    let count = skills().len();
    assert_eq!(install(&["tickwave-embed"]).len(), 1);
    let text = fs::read_to_string(at(".agents/skills").join(one)).unwrap();
    assert_eq!(text, said(&["skill", "tickwave-embed"]));
    assert!(!at(".claude").exists());

    fs::create_dir(at(".claude")).unwrap();
    fs::write(at(".agents/skills").join(one), "an older one").unwrap();
    let written = install(&[]);
    assert_eq!(written.len(), 2 * count);
    assert!(
        written.iter().all(|l| Path::new(l).is_file()),
        "{written:?}"
    );
    for folder in [".agents/skills", ".claude/skills"] {
        assert_eq!(fs::read_to_string(at(folder).join(one)).unwrap(), text);
        assert_eq!(fs::read_dir(at(folder)).unwrap().count(), count);
    }
    let again = install(&[]);
    assert!(
        again.iter().all(|l| l.ends_with("  (there already)")),
        "{again:?}"
    );
}

/// Without a folder it's the home folder.
#[test]
fn they_go_to_the_home_folder() {
    let home = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_tickwave"));
    let command = command.args(["skill", "--install"]);
    let out = command
        .env("HOME", home.path())
        .env("USERPROFILE", home.path());
    assert!(out.output().unwrap().status.success());
    let there = home.path().join(".agents/skills/tickwave-embed/SKILL.md");
    assert!(there.is_file());
}
