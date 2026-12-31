# AGENTS.md

Agent rules for tickwave, the Escapement Project's logic and MSO capture viewer for the web.
tickwave is built to sit inside a page: a custom element that takes the host page's styles, sizes
with its layout, and answers its text. It is static (no server) and also opens local files. Digital
and analog channels share one time axis.

## Rules

**tickwave owns its recording format, and other tools depend on it.** Readers for Saleae Logic 2's
binary export, sigrok `.sr`, VCD and CSV convert into it, and the Escapement Project's pages publish
recordings in it. Give the format a version and a written specification in this repository, and
change either deliberately: a change that breaks published recordings needs a reader for the old
version.

**Store what the instrument recorded, exactly.** Never resample, smooth or round a time in a way
that implies better resolution than the source had. The header records the source's resolution,
and a readout never shows more digits than it carries.

**Load lazily by construction.** A recording is independent compressed blocks behind an index that
a reader fetches first, so a view fetches only the blocks it covers. Nothing loads until the page
shows a reference to a recording or the reader opens it.

**Plotting costs as little as it can.** Captures get very large, and the viewer runs inside other
pages on less powerful machines. A view's work stays off the page's main thread where it can, and
what is left fits well inside a frame at 6x CPU throttle. Latency from input or from new data to
the screen is measured, stated and kept down: it feels worse than it measures. A change to drawing
or querying comes with its frame-time and latency figures.

**Reading never panics.** Any bytes handed to a reader, whether a recording cut off, corrupted or
crafted, come back as an error the caller can act on: no panic, no abort, and no allocation the
file alone can make unbounded. In the browser a panic ends every recording on the page. Every
length and count read from a file is held against what the bytes can hold, and the readers are
fuzzed.

**One core, two consumers.** A Rust crate owns encoding, decoding and the block index. The browser
uses it compiled to WASM, the converter CLI natively. A second implementation of the decoder comes
only if a benchmark on real recordings shows the WASM cost matters; record the numbers.

**Style from the host page's tokens.** The project's design system (colour roles by day and night,
data colours, line patterns, type roles) lives in the site repository,
`escapement-project.github.io`; its `design/README.md` explains it. Read the host page's CSS
variables (`--ink`, `--series-verge`, ...) rather than shipping tickwave's own colours. A
recording's declared role looks and its stored trace colour are the fallback under the page's
tokens. tickwave's own site keeps copies of the site's `static/tokens.css` and `static/fonts/`, and
of the project's shared header, footer and base sheet, checked with
`uv run design/build.py --check <copies>` run from the site repository. `crates/desktop` keeps
build.py's `tokens.rs` and fonts for the desktop apps the same way, and CI's `design` job runs that
check on every copy, the site's and the crate's. Interaction is hue-free:
an ink focus ring, an ink wash under the pointer.

**Nothing moves under the reader.** A readout's words and figures hold their places as values
change: figures are tabular, and a word that changes is set as wide as its widest form ("low" as
wide as "high"). A label keeps off what it reads, and stays beside it, on screen. An inset or
chart keeps its height once laid out. A control stays where the reader pressed it. One that opens
or switches something undoes it when pressed again: Open becomes Close. The user corrected each of
these once; apply the rule unasked.

**A text that a reader sees goes through `tr!`** (Rust, `crates/words`) or `tr` (`web/src/tr.ts`), a whole
sentence at a time and the same in both viewers, so that a language can have its own words for it.
`crates/words/README.md` has the rest. The command, the docs, decoders' labels and whatever is written into a
file stay English.

**Annotations live beside the recording**, in a text sidecar named after it. Ids stay stable when
a decoder reruns, and generated annotations are told apart from hand-written ones.

**Evidence on request, not centre stage.** The host page's prose carries the argument. A reference
in the text opens a small inset of the annotated span on hover; the full capture stays collapsed
until the reader opens it.

**Anything presented within a tickwave measurement should be backed by a native tickwave feature
that works with a .tickwave file opened externally, not a special case we built for this specific
page.** That way users could download our tickwave measurements and view them locally, and get
accurate views.

**Licence: MIT OR Apache-2.0.**

## Code a person can follow

The user answers for the core, so has to be able to follow it, and leaves the drawing and the web to
agents. The core is `crates/format`, `crates/view` and `crates/decode`, with `FORMAT.md`,
`DECODE-RECORD.md`, `ANNOTATIONS.md` and `DECODING.md`. These rules keep it small enough to hold in one head.

**A change to the core waits for the user.** Say what a caller could rely on before, what they can
rely on now, and which one or two functions to read first. Don't merge it until the user says they
have read it. A passing build isn't that, and neither is another agent's review. A change to what a
document above promises is agreed with the user before the code is written.

**Keep a change to the core small.** CI fails one that adds over 400 lines of code there, tests and
moved lines left out. Move code in one change and alter it in another.

**Modules depend one way.** A type, constant or helper that two modules need goes in the lower one,
or in a module beneath both. CI fails a new loop between a core crate's modules.

**A function does one thing a reader can name.** In the core, CI fails a new one over 80 lines of
code, or a longer one that grows. Split it at its steps, and pass what a step needs. Splitting only
to pass, into parts that make sense only together, is worse than the long function: ask instead.

**Say a rule once.** Both viewers stay, and share what they can. What a recording says is worked out
in `view` or `present`, and each viewer draws it. Ask before writing a second copy of a rule, in
TypeScript or in Rust.

**Take the simpler way, and say what the other would buy.** Don't add an option, a trait or a layer
for a use nobody has yet. Where speed or safety needs the harder way, give the figure or the case
that shows it.

**Comments start from what a newcomer knows.** A module's first lines say what it's for, what it
relies on and where to start reading. Explain why, and leave what the code already says.

`.github/scripts/simple.py check` runs CI's check, and `.github/simple.json` lists what breaks these
rules today. For another crate it says what is new or has grown, and passes: fix it where it's yours.
Run `simple.py update` when either changes. Only the user agrees to add to the core's part of the
list, with `update --accept`.

## Peers

The Escapement Project session oversees the project and owns the pages that embed tickwave and the
converted recordings. Send it any plan that crosses into its side (the element's API, the
converter's interface, the sidecar format its scripts will write) before building it, and ask it
to confirm findings about the recordings before stating them. It does the same with plans that
touch tickwave.
