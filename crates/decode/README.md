# escapement-tickwave-decode

This crate holds the contract a protocol decoder is written against, and the host that runs decoders
over a recording. The reference decoders in `escapement-tickwave-decoders` use the contract alone,
as a decoder loaded at run time would. `DECODING.md`, at the repository's root, describes how an
analysis runs, with diagrams.

## A decoder

A decoder declares a `Definition`. It gives the decoder's name, its major version and the contract
version it targets. It lists the inputs the decoder takes: wire ports bound to a recording's
channels, or the output of another analysis it stacks on. It declares its settings, each with a
default. And it holds the `Schema` of what the decoder emits: kinds of item, their fields,
sequences, links and labels, and the rows and lanes a track draws them in. A port, a setting and an
input may each carry a sentence saying what it is, for a form that binds the decoder. A port that
several drivers take turns on, such as SWD's SWDIO, says so: a view draws its channel in the look of
whoever drives each part of the items.

A kind may declare a measure: a rate, a period or a duration on one of the wire ports, or for a
stacked decoder on a port of the wire analysis its chain starts at. The decoder computes no figure.
Whatever reads the recording takes it over each item's span, as an inset takes an annotation's.
`Schema::heading` gives the label a view heads an item with, and `Schema::value_text` a field's
value as a label writes it. A label may name a field of the item a link points to, which it shows
once that item has closed: `Schema::heading_with` takes a lookup of the closed items. A time setting
(`SettingDecl::time`) is given with its unit and binds to the nearest whole number of the timeline's
ticks, which `Bound::time` reads; `Source::tick` says how long a tick is. A setting's `label` is the
words a form names it by, while a recipe, a sidecar and a record give it by its name.

The `Decoder` a definition's factory makes runs a turn at a time. A turn takes the input that's
ready and emits operations: it opens items, gives them fields and sequences, links them to other
items and closes them. A decoder asks for its input and the host answers between turns, so a decoder
never blocks and never reads a file itself.

## The host

A `Host` adds analyses in order. A wire analysis reads channels of a recording, and a stacked one
reads the items another analysis completes. The host checks a definition when it is added, then
every operation against it and against the item's lifecycle. It admits a turn's output whole or
refuses it whole, and a run whose turn it refuses runs no more. A decoder that breaks a rule comes
back as a `Refusal` or a `BindError`, never a panic or a run left waiting, because a decoder loaded
at run time is untrusted input, as a file is to a reader. The host's bounds (items open at once, a
batch's size, a schema's names) refuse rather than grow, and a read gives a decoder a bounded span
of input however wide a window it asks for.

The forward pass runs each analysis from the start of the recording. A view sets what each analysis
keeps: whole items only where they meet a span it asked for, or none, with each item tallied as it
closes so a zoomed-out view can count without keeping. `hand_over` has the pass hand each item over
whole as it closes, for a program that reads every item without the store keeping any. As the pass
goes, the host keeps checkpoints within a byte budget. `derive` decodes a window again from the
nearest checkpoint before it, in a window chain of its own beside the forward pass, and stops once
nothing more will start in the window. A window the pass hasn't reached yet is decoded from its own
start, and its items are provisional: they say what they can't know without what came before.

`rebind` changes an analysis's settings and decodes its chain again from the start: the wire
analysis under it and everything stacked on that.

A chain's checkpoint can also be kept as data, as a decode record keeps it (FORMAT.md,
"Checkpoints"). `checkpoint_data` writes one where the chain is quiet, each decoder's state through
`write_state`. `checkpoint_from_data` makes a checkpoint from such data again: it holds each item to
its schema and makes each decoder through the restorer `set_restorer` gave its analysis.
`derive_from` derives a window from that checkpoint wherever the forward pass stands, and
`window_settled` says when the window chain takes no more turns. `hold` keeps a chain's forward runs
where they stand, taking no turns, for a view whose decode record gives what the pass would.

## Features

- `wire` (default): a wire analysis's input read from a recording through the view core's
  cursors, merged in exact time order. Blocks come through the recording's cache, so the graph and
  a window's decode share what either decoded. The forward pass reads each block once and keeps
  none there, so it crowds no window's out. A wire analysis reads its ports on one source's
  timeline: channels of different sources are refused (`BindWire::Sources`), and so are channels of
  one source that a recording read moved (`Recording::moved`) puts apart by part of its tick
  (`BindWire::Apart`). Its binding holds where each port lies, so a checkpoint restores only onto
  the recording read with its ports where they lay when it was taken.
- `live` (default): wire input from a recording a writer in the same process is still writing.
- `recipe`: the analyses to run over a recording, as a recipe's `[[decode]]` tables name them,
  bound through a `Registry` of decoders the host application passes. `Recipe::from_tables` reads
  a recipe from a sidecar's or a recipe file's tables, and `Recipe::to_tables` writes one back as
  tables, as a host does to put a reader's decoder changes into a sidecar. `recipe::reading` takes a
  kind's measure over an item's span on the channel its port is bound to.
- `record`: the decode record (FORMAT.md, "Decode record"), with `recipe`. `record::write` runs
  the forward pass that writes a recipe's record over a recording. `record::Reading` takes what a
  reader uses of a record, as "Using a record" says: each analysis's summaries and density
  overview, and the checkpoints a window is derived from. `summary_store` holds an analysis's
  summaries in a store of their own, and `close_summaries` puts the record's closed summary items
  in place of those a settled window chain holds open across its end. `Host::close_open` does the
  same with closed items from elsewhere, such as those a forward pass hands over. Both drop an item
  open from past the window's end. The format crate's `decode_record` holds the record's encoding
  and its bounds.

With no default features, the crate is the contract and the host alone, and builds for wasm32. The
output's types (`Id`, `Span`, `Value`, `Element` and the rest) have serde's `Serialize` and
`Deserialize` in every build, for a decoder that writes its state with it.

## Recipes

A recipe is a TOML file of `[[decode]]` tables, one per analysis:

```toml
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }
```

`id` names the analysis, as citations do. `decoder` and `version` name its definition, by name and
major version. `label` names its track; without one, the registry's name for the decoder does.
`inputs` binds each port by the definition's name for it: a wire port to a channel by the channel's
name, or a stacked input to another analysis by its id. An optional port may be left out. `settings`
gives the definition's settings by name. A choice is given by its name, and a time as text with its
unit (`pause = "20 ms"`). A setting left out takes its default.

## Versions

The contract is versioned on its own, apart from how the host schedules, stores and keeps
checkpoints. `CONTRACT` is the version this host runs. A host whose contract is `M.h` runs a decoder
that targets `M.m` for any `m` up to `h`, since a minor version only adds. A host refuses a decoder
that targets any other when the decoder is added, never mid-run. Version 1.1 adds measures on kinds,
a stacked kind's measure on its chain's wire port, time and decimal settings, counts with their
thousands marked (`Notation::Grouped`), labels that name a linked item's field, and what a decode
record needs (below). A decoder that declares any of them targets 1.1. Version 1.2 adds the fields a
stacked input reads of a kind (`UpstreamDecl::with_fields`), which are all the host delivers of it,
and settings that change only what a decoder emits (`SettingDecl::output_only`). A decoder that
declares either targets 1.2. A decoder that targets 1.2 receives its upstream's items without who
drives each field; one that targets an earlier version receives them. A decoder's own major version
is its output schema's: its kinds and fields keep their meaning within it. A recipe names the major
version it binds.

`Definition::with_versions` gives a decoder's output and state versions, as `DECODING.md` defines
them ("Versions and state as data"). `KindDecl::as_summary` marks a summary kind, whose parents
are summary kinds too. A decoder with a state version writes its state as bytes between turns
(`Decoder::write_state`). Its `Restorer`, given beside its factory, makes a decoder from those
bytes and a binding, or a `StateError` from bytes that make no state. A registry's `Entry` holds
one (`Entry::with_restorer`). `Decoder::save` copies a state for the host's checkpoints in
memory.
