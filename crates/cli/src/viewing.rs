//! `tickwave viewing`: what the viewers open on this computer show, asked of each now.
//!
//! It only reads: it moves no view, changes no setting and writes no file. What it can't say has an
//! exit status of its own, so that a program never takes one for another.

use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use escapement_tickwave_format::header::ContentId;
use escapement_tickwave_viewing::{
    Asked, At, CantLook, Channel, Cursors, Decoder, FORMAT, Found, Item, Persistence, Places, Seen,
    Shown, Span, Viewing, ask_in,
};
use serde_json::{Value, json};

use crate::recording::read_footer;
use crate::{Exit, ViewingArgs};

/// No viewer is open, or none on the recording named.
const NONE_OPEN: u8 = 3;
/// This program may not look, so it can't say whether one is.
const CANT_LOOK: u8 = 4;
/// One viewer answered, with nothing selected in it.
const NOTHING_SELECTED: u8 = 5;
/// More than one answered.
const SEVERAL: u8 = 6;
/// One is open with nothing to say: no recording, no page, or no answer.
const NOTHING_SAID: u8 = 7;

/// Asks this user's viewers, and prints what they say.
pub fn run(args: &ViewingArgs) -> Result<()> {
    let wanted = args.recording.as_deref().map(Wanted::read).transpose()?;
    let places = Places::of_user();
    let told = tell(ask_in(&places), &places, wanted.as_ref(), args);
    io::stdout().write_all(told.out.as_bytes())?;
    io::stderr().write_all(told.err.as_bytes())?;
    match told.status {
        0 => Ok(()),
        status => Err(Exit(status).into()),
    }
}

/// The recording a command names, as a viewer's is told from it.
struct Wanted {
    /// As it was given.
    given: String,
    path: Option<PathBuf>,
    id: Option<String>,
}

impl Wanted {
    /// `given`, a file or a content id. A copy of a recording is the same recording, so a file's
    /// content id counts as well as its place. A capture has none.
    fn read(given: &Path) -> Result<Self> {
        let said = given.display().to_string();
        if let Ok(id) = said.parse::<ContentId>() {
            return Ok(Self {
                given: said,
                path: None,
                id: Some(id.to_string()),
            });
        }
        let path = given
            .canonicalize()
            .with_context(|| format!("reading {said}"))?;
        let id = read_footer(&path).ok();
        Ok(Self {
            given: said,
            path: Some(path),
            id: id.map(|(_, _, footer)| footer.header.content_id.to_string()),
        })
    }

    fn is(&self, shown: &Shown) -> bool {
        let same_file = |at: &String| {
            let at = Path::new(at).canonicalize().ok();
            at.is_some() && at == self.path
        };
        (self.id.is_some() && self.id == shown.id)
            || (shown.path.iter().chain(&shown.made_of)).any(same_file)
    }
}

/// What the command prints, and its exit status.
struct Told {
    status: u8,
    out: String,
    err: String,
}

/// A viewer with nothing to say, or that said nothing.
struct Unanswered {
    pid: Option<u32>,
    why: String,
    recording: Option<Shown>,
    empty: bool,
}

/// What `found`, asked in `places`, says of the recording `wanted`, or of any.
fn tell(
    found: Result<Found, CantLook>,
    places: &Places,
    wanted: Option<&Wanted>,
    args: &ViewingArgs,
) -> Told {
    let found = match found {
        Ok(found) => found,
        Err(why) => {
            return Told {
                status: CANT_LOOK,
                out: String::new(),
                err: cant_look(&why, places),
            };
        }
    };
    let (mut viewers, mut unanswered) = (Vec::new(), Vec::new());
    for reply in found.replies {
        let pid = reply.pid;
        viewers.extend(reply.viewing.into_iter().map(|v| (pid, v)));
        unanswered.extend((reply.nothing.into_iter()).map(|asked: Asked| Unanswered {
            pid: Some(pid),
            why: asked.why,
            recording: asked.recording,
            empty: asked.empty,
        }));
    }
    unanswered.extend(found.silent.into_iter().map(|silent| Unanswered {
        pid: silent.pid,
        why: format!("It {}", silent.why),
        recording: None,
        empty: false,
    }));
    let mut others = Vec::new();
    if let Some(wanted) = wanted {
        (viewers, others) = viewers
            .into_iter()
            .partition(|(_, v)| wanted.is(&v.recording));
        // One that didn't say what it has open may have this.
        unanswered.retain(|u| match &u.recording {
            Some(shown) => wanted.is(shown),
            None => !u.empty,
        });
    }
    // The one its reader used last is the likeliest meant.
    viewers.sort_by_key(|(_, v)| std::cmp::Reverse(v.used()));

    let status = match &viewers[..] {
        [] if unanswered.is_empty() => NONE_OPEN,
        [] => NOTHING_SAID,
        [(_, one)] if args.recipe || one.selected() => 0,
        [_] => NOTHING_SELECTED,
        _ => SEVERAL,
    };
    let mut err = said_of(status, &viewers, &others, places, wanted, args);
    if !args.json {
        for u in &unanswered {
            err += &unanswered_line(u);
        }
    }
    let out = if args.json {
        in_json(&viewers, &unanswered)
    } else if args.recipe {
        match &viewers[..] {
            [(_, one)] => one.recipe.clone().unwrap_or_default(),
            _ => String::new(),
        }
    } else {
        let said: Vec<_> = viewers.iter().map(|(pid, v)| in_words(*pid, v)).collect();
        said.join("\n")
    };
    Told { status, out, err }
}

/// The line that says why the status isn't 0, or what else a reader of the output must know.
fn said_of(
    status: u8,
    viewers: &[(u32, Viewing)],
    others: &[(u32, Viewing)],
    places: &Places,
    wanted: Option<&Wanted>,
    args: &ViewingArgs,
) -> String {
    let mut said = match status {
        NONE_OPEN => match wanted {
            Some(wanted) => {
                let mut said = format!("No open viewer shows {}.", plain(&wanted.given));
                for (pid, v) in others {
                    let (name, at) = (plain(&v.recording.name), place(&v.recording));
                    let viewer = v.viewer.name();
                    let _ = write!(said, "\n{viewer} (process {pid}) shows {name}{at}.");
                }
                if others.is_empty() {
                    let _ = write!(said, " Looked in {}.", places.listed());
                }
                said
            }
            None => format!(
                "No viewer is open: neither tickwave-viewer nor a page of `tickwave open`. \
                 Looked in {}. A viewer older than this command doesn't answer it.",
                places.listed()
            ),
        },
        NOTHING_SAID => "A viewer is open, with nothing to say of what it shows:".into(),
        NOTHING_SELECTED => "Nothing is selected in it.".into(),
        SEVERAL if args.recipe => {
            let mut said = String::from(
                "More than one viewer is open, so there's no one recipe. Name the recording, \
                 or read each viewer's with --json:",
            );
            for (pid, v) in viewers {
                let (name, at) = (plain(&v.recording.name), place(&v.recording));
                let _ = write!(said, "\n{name}{at}, in {} (process {pid})", v.viewer.name());
            }
            said
        }
        SEVERAL => format!(
            "{} viewers answered, the one last used first.",
            viewers.len()
        ),
        _ => match viewers {
            [(_, one)] if args.recipe && one.recipe.is_none() => {
                "It runs no decoders, so its recipe is empty.".into()
            }
            _ => return String::new(),
        },
    };
    said.push('\n');
    said
}

fn unanswered_line(u: &Unanswered) -> String {
    let who = match u.pid {
        Some(pid) => format!("The viewer of process {pid}"),
        None => "A viewer".into(),
    };
    let on = match &u.recording {
        Some(shown) => format!(", on {}{}", plain(&shown.name), place(shown)),
        None => String::new(),
    };
    format!("{who}{on}: {}.\n", plain(&u.why))
}

/// That this program may not look, and how its reader lets it.
fn cant_look(why: &CantLook, places: &Places) -> String {
    let mut said = format!(
        "Can't look for open viewers ({}), so this doesn't say that none is open.\n",
        plain(&why.what)
    );
    if why.refused {
        said += &format!(
            "A sandbox refuses this. Run `tickwave viewing` outside it, or allow it Unix sockets. \
             Viewers listen in {}.\n",
            places.listed()
        );
    }
    said
}

fn in_json(viewers: &[(u32, Viewing)], unanswered: &[Unanswered]) -> String {
    let viewers = viewers.iter().map(|(pid, v)| {
        let mut one = json!({ "pid": pid, "selected": v.selected() });
        if let (Some(one), Ok(Value::Object(v))) = (one.as_object_mut(), serde_json::to_value(v)) {
            one.extend(v);
        }
        one
    });
    let unanswered = unanswered
        .iter()
        .map(|u| json!({ "pid": u.pid, "why": u.why, "recording": u.recording }));
    let all = json!({
        "format": FORMAT,
        "viewers": viewers.collect::<Vec<_>>(),
        "unanswered": unanswered.collect::<Vec<_>>(),
    });
    format!("{all:#}\n")
}

/// `text` for a terminal: what a recording or a page names itself can't move the cursor, colour
/// what follows, or turn it round.
fn plain(text: &str) -> String {
    let hides = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let mut said = String::with_capacity(text.len());
    for c in text.chars() {
        match hides(c) {
            true => said.extend(c.escape_unicode()),
            false => said.push(c),
        }
    }
    said
}

/// Where a recording is, to follow its name.
fn place(shown: &Shown) -> String {
    match shown.path.as_ref().or(shown.from.as_ref()) {
        Some(at) => format!(" at {}", plain(at)),
        None => String::new(),
    }
}

/// One view's answer, a line for each thing it says.
fn in_words(pid: u32, v: &Viewing) -> String {
    let mut out = format!(
        "{}, in {} (process {pid})\n",
        plain(&v.recording.name),
        v.viewer.name()
    );
    let mut line = |name: &str, said: &str| {
        let _ = writeln!(out, "  {name:<12}{said}");
    };
    line("Asked", &plain(&v.at));
    let used = v.last_used.as_deref();
    line("Last used", &plain(used.unwrap_or("not since it opened")));
    if let Some(path) = &v.recording.path {
        line("Path", &plain(path));
    }
    if let Some(from) = &v.recording.from {
        line("From", &plain(from));
    }
    if !v.recording.saved {
        line("Saved", "no, it's made as it's shown from:");
        for file in &v.recording.made_of {
            line("", &plain(file));
        }
    }
    if let Some(id) = &v.recording.id {
        line("Content id", &plain(id));
    }
    line("Window", &span(&v.window));
    if let Some(selection) = &v.selection {
        line("Selection", &span(selection));
    }
    if let Some(selected) = &v.item {
        line("Item", &item(selected));
    }
    if v.selection.is_none() && v.item.is_none() {
        line("Selection", "none");
    }
    line("Cursors", &cursors(&v.cursors));
    let channels: Vec<_> = v.channels.iter().map(channel).collect();
    line("Channels", &or_none(&channels.join(", ")));
    match &v.decoders[..] {
        [] => line("Decoders", "none"),
        decoders => {
            for (k, d) in decoders.iter().enumerate() {
                line(if k == 0 { "Decoders" } else { "" }, &decoder(d));
            }
        }
    }
    line("Notes", &notes(v.unsaved_notes, v.removed_notes));
    if let Some(p) = &v.persistence {
        for (name, said) in persistence(p) {
            line(name, &said);
        }
    }
    out += &commands(v);
    out
}

fn or_none(text: &str) -> String {
    match text {
        "" => "none".into(),
        text => text.into(),
    }
}

fn at(at: &At) -> String {
    format!("{} (tick {})", plain(&at.time), at.tick)
}

fn span(s: &Span) -> String {
    let [start, end, length] = [&s.start, &s.end, &s.length].map(|at| plain(&at.time));
    let (from, to) = (s.start.tick, s.end.tick);
    format!("{start} to {end}, {length} long (ticks {from} to {to})")
}

fn item(i: &Item) -> String {
    let mut said = match &i.citation {
        Some(citation) => plain(citation),
        None => "one whose decoder is starting again".into(),
    };
    if let Some(label) = &i.label {
        let _ = write!(said, ", {}", plain(label));
    }
    match (&i.start, &i.end) {
        (Some(start), Some(end)) => {
            let (from, to) = (start.tick, end.tick);
            let [start, end] = [start, end].map(|at| plain(&at.time));
            let _ = write!(said, ", {start} to {end} (ticks {from} to {to})");
        }
        (Some(start), None) => {
            let _ = write!(said, ", from {}, with no end", at(start));
        }
        _ => {}
    }
    said
}

fn cursors(c: &Cursors) -> String {
    let one = |name: &str, c: &Option<At>| match c {
        Some(c) => format!("{name} at {}", at(c)),
        None => format!("{name} not placed"),
    };
    format!("{}, {}", one("A", &c.a), one("B", &c.b))
}

fn channel(c: &Channel) -> String {
    let mut said = plain(&c.name);
    if let Some(shown) = &c.shown_as {
        let _ = write!(said, " shown as {}", plain(shown));
    }
    if let Some(by) = &c.moved {
        let _ = write!(said, " moved by {}", at(by));
    }
    if let Some(kept) = &c.kept {
        let _ = write!(said, " trimmed to {}", span(kept));
    }
    said
}

fn decoder(d: &Decoder) -> String {
    let mut said = format!("{} ({})", plain(&d.id), plain(&d.decoder));
    if d.saved {
        said += ", as saved";
    } else if d.changed.is_empty() {
        said += ", added and not saved";
    } else {
        said += ", changed and not saved:";
        let changes: Vec<_> = (d.changed.iter())
            .map(|(key, Seen { shown, saved })| {
                let value = |v: &Option<Value>| match v {
                    Some(v) => plain(&v.to_string()),
                    None => "the decoder's own".into(),
                };
                format!(" {} {}, saved {}", plain(key), value(shown), value(saved))
            })
            .collect();
        said += &changes.join(";");
    }
    if let Some(why) = &d.stopped {
        let _ = write!(said, ". It doesn't run: {}", plain(why));
    }
    said
}

fn notes(unsaved: usize, removed: usize) -> String {
    match (unsaved, removed) {
        (0, 0) => "all saved".into(),
        (n, 0) => format!("{n} not saved"),
        (0, n) => format!("{n} removed, and that not saved"),
        (n, m) => format!("{n} not saved, and {m} removed"),
    }
}

fn persistence(p: &Persistence) -> Vec<(&'static str, String)> {
    let label = p.label.as_deref().map(plain).filter(|l| !l.is_empty());
    let named = match label {
        Some(label) => format!("{}, {label}", plain(&p.id)),
        None => plain(&p.id),
    };
    let mut said = vec![(
        "Persistence",
        format!("{named}, in the timeline's place. Its times count from each occurrence:"),
    )];
    if let Some(window) = &p.window {
        said.push(("", format!("window {}", span(window))));
    }
    let selection = p.selection.as_ref().map_or("none".into(), span);
    said.push(("", format!("selection {selection}")));
    said.push(("", format!("cursors {}", cursors(&p.cursors))));
    said
}

/// The commands that decode what the view shows, with its settings as they are: the item or the
/// span selected, else the window. Nothing for a view without decoders, or a recording no command
/// can open.
fn commands(v: &Viewing) -> String {
    let Some(path) = v.recording.path.as_deref().filter(|_| v.recording.saved) else {
        return String::new();
    };
    // A name that isn't text, or that a terminal would act on, has no command that names it.
    if v.recipe.is_none() || plain(path) != path || path.contains('\u{fffd}') {
        return String::new();
    }
    let item = (v.item.as_ref()).and_then(|i| Some((i.start.as_ref()?.tick, i.end.as_ref())));
    let span = |s: &Span| (s.start.tick, Some(s.end.tick));
    let (from, to) = match (&v.selection, item) {
        // Its times are no recording's.
        _ if v.persistence.is_some() => (None, None),
        (Some(selection), _) => some_from(span(selection)),
        (None, Some((start, end))) => some_from((start, end.map(|end| end.tick))),
        (None, None) => some_from(span(&v.window)),
    };
    let quoted = quoted(path);
    let mut decode = String::from("tickwave decode --json --recipe shown.toml");
    if let Some(from) = from {
        let _ = write!(decode, " --from={from}");
    }
    if let Some(to) = to {
        let _ = write!(decode, " --to={to}");
    }
    format!(
        "\n  To decode what it shows:\n    tickwave viewing --recipe {quoted} > shown.toml\n    \
         {decode} {quoted}\n"
    )
}

/// `--from` and `--to` for the items on `start` to `end`: a command takes those that end after
/// one and start before the other, so a point's reach a tick either side of it.
fn some_from((start, end): (i64, Option<i64>)) -> (Option<i64>, Option<i64>) {
    match end {
        Some(end) if end == start => (Some(start.saturating_sub(1)), end.checked_add(1)),
        end => (Some(start), end),
    }
}

/// `path` as a shell takes it whole.
fn quoted(path: &str) -> String {
    let bare = |c: char| c.is_ascii_alphanumeric() || "/._-+:@%".contains(c);
    if !path.is_empty() && !path.starts_with('-') && path.chars().all(bare) {
        path.into()
    } else if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests;
