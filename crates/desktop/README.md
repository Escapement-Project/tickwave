# escapement-tickwave-desktop

This is the Escapement Project's face for its desktop apps in egui: tickwave's native viewer, and
Verge's window. It holds the project's design tokens and fonts, sets egui's widgets in them, and
follows the desktop's day or night and its reduced-motion setting. It also has two pieces of
plumbing both apps need: a job on its own thread that the window polls, and a file dialog the
window keeps drawing behind.

tickwave's renderer, escapement-tickwave-egui, has no colours of its own. Its `face` feature adds
`Palette::from(&Face)`, which draws the graph in one of this crate's faces.

## Adding it

The crate isn't on crates.io, so depend on it by git, at a release's tag:

```toml
[dependencies]
escapement-tickwave-desktop = { git = "https://github.com/Escapement-Project/tickwave", tag = "vX.Y.Z" }
```

It draws with egui 0.37, so you build against that egui too.

## Using it

Call `install` once with the window's egui context. It sets the fonts, a text style for each
`Role`, and both faces' visuals. The window's theme picks the face: light wears the day, dark the
night. `face(ctx)` gives the colours of the face on show, and `text(role, words)` sets words in a
role.

With the `buttons` feature, `raise_buttons` has the window's buttons stand up off their ground, as those of
tickwave's viewer do. Call it after `install`. Give the button that does what a window is for the class
`PRIMARY`, and it's filled with ink. The feature turns on egui's `experimental`, which has the hook for it.

`follow_desktop_face` and `follow_desktop_motion` follow the desktop's settings for as long as the
window runs. winit reports no system theme on Linux, so there the first reads the XDG portal's
colour scheme; elsewhere egui follows the system's theme itself. A `KeptFace` wears what the user
chose, Desktop, Day or Night, and keeps the choice as the `face` key of a JSON file the app names,
leaving the file's other keys, so the file can hold the app's other settings too. The app keeps its
own settings there with `kept` and `keep`, which read and write the keys a serde type names. `keep`
makes the file and its folder where there are none, leaves a file that isn't a JSON object as it is,
and writes a new file beside the old one and renames it into place, so a crash while it writes
leaves the old file whole. A settings file that is a link stays one: the file it leads to takes the
keys.

Call `KeptFace`'s `wear` once a frame. When the user chooses the other face, the window dips to its
page colour and comes back up in it, as the project's pages do. `KeptFace::switch` draws the pages'
day and night switch in a bar of the app's, and it rides over that dip as theirs does. Pressed, it
goes to the other face. Where the desktop wears that one, the window follows the desktop again, and
a small screen beside the switch says so.

While the desktop asks for reduced motion, egui's own animations finish at once, and `motion(ctx)`
is false, for the app's own animations and the renderer's `Graph::motion`.

Call `focus_ring` last in each frame. It draws an ink ring just outside the widget with keyboard
focus, over everything else on its layer. It follows the last input, as a page's `:focus-visible`
does: a key press or an AccessKit action shows it, and a pointer press hides it, whichever frame the
focus moved in. A focused text edit has it whatever the last input was, as a page's text input
does. `install` registers the egui plugin that watches the input for it.

`Pending::spawn` runs a job on a named thread and asks for a frame when the job ends, so poll it
once a frame. `Pending::cancellable` hands the job a flag that `cancel` sets, and so does dropping
the `Pending`. `picker::pick_file`, `picker::pick_files`, `picker::pick_folder` and
`picker::save_file` show rfd's dialog and wait for the answer on a `Pending`, so the window keeps
drawing while the dialog is open. The answer is `None` where the user cancels. Call them on the
window's thread, as macOS shows a dialog only from there.

## The fonts

These are copies of the files the site repository, `escapement-project.github.io`, generates in
`design/out/fonts/`. Its `design/build.py` takes each family's variable font from google/fonts, at
the commit its `design/tokens.toml` pins, and fixes its axes at the values below, because egui has
no variable axes. Unlike the site's web fonts, these aren't subset.

| File | Role | Axes |
| --- | --- | --- |
| `Saira-Expanded-Medium.ttf` | Display and Title, and egui's headings | width 125, weight 500 |
| `HankenGrotesk-Regular.ttf` | Body, and egui's proportional text | weight 400 |
| `HankenGrotesk-Medium.ttf` | Action and Label | weight 500 |
| `HankenGrotesk-SemiBold.ttf` | Instruction | weight 600 |
| `MartianMono-SemiExpanded-Medium.ttf` | Figures and Tally: figures that change in place | width 112.5, weight 500 |
| `MartianMono-Medium.ttf` | Code, and egui's monospace text | width 100, weight 500 |

`install` puts them in front of egui's own fonts, which stay as fallbacks for any glyph they lack.
Hanken Grotesk has ← and → but not ↑ or ↓, and nor have egui's own proportional fonts, so each
Hanken Grotesk family takes `MartianMono-Medium.ttf` next, ahead of egui's, for the arrows the
apps name keys with.

All three families are under the SIL Open Font License 1.1, with no Reserved Font Name. Each
family's licence text sits beside its files, `saira-OFL.txt`, `hanken-grotesk-OFL.txt` and
`martian-mono-OFL.txt`, and `FONT_LICENCES` gives them for an About window. So the crate's
licence is `(MIT OR Apache-2.0) AND OFL-1.1`.

## Taking a new build

`src/tokens.rs` and the fonts are build.py's outputs, byte for byte, so don't edit them. To take a
new build, copy them over from the site repository's `design/out/` and check every copy from
there:

```sh
uv run design/build.py --check ../tickwave/crates/desktop/src/tokens.rs \
    ../tickwave/crates/desktop/fonts/*.ttf ../tickwave/crates/desktop/fonts/*-OFL.txt
```

It compares each copy with the output of the same name. tickwave's CI runs the same check, with
the site's copies, on every push to main and every pull request.
