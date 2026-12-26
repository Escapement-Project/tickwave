# Capture fixtures

The captures here are sigrok sessions, VCD files and CSV tables, which import's tests, the CLI's,
the web's and the native viewer's convert. A session's `.oracle.txt` is what libsigrok reads from it, and each
`.vcd` beside a `.sr` is sigrok-cli's VCD of it. `make-oracles.py` writes both, and says where each
session and CSV came from. `empty-cells.csv` is made by hand. The Saleae exports are in
`testdata/saleae/`: `two-starts` is made by hand, as a Logic MSO's two ports exported apart, and the
others come from captures.

Four files hold cases that every converter or merge reads, so each is held to the same answers:

| File | Holds | Readers |
| --- | --- | --- |
| `described.json` | what each capture fixture offers to convert, as the Open page lists it: its channels, what the reader left out and why, what else there is to say of its files, and whether a Saleae export records no sample rate | `import::capture`'s `describe`, in `crates/import/tests/capture.rs`; convert-wasm's `describe`, in `web/test/convert.test.ts` |
| `converted.json` | conversions of the fixtures with settings as the Open page sends them and as `tickwave convert` takes them, and the facts of the recording each one writes: its content id, title, metadata, the converter's settings, where its sample rate came from, and each analog channel's codes | `import::capture`'s `convert`, in `crates/import/tests/capture.rs`; convert-wasm's `convert` and the CLI, in `web/test/convert.test.ts`, which also holds their bytes equal; the CLI, in `crates/cli/tests/convert.rs`; the native viewer's conversion of a capture as it opens, every channel under its own name, in `crates/viewer/src/tests/converting.rs`, and its Save with the list set as each case's settings say, in `crates/viewer/src/tests/saving.rs` |
| `merge.json` | the axis a merge of recordings with no settings puts them on: its rate, each input's ticks in merged ticks, the length, each channel's merged name and input, the sources restated, and derived channels' operands renamed | the Open page's preview, `MergedSource`, in `web/test/merged-source.test.ts`; `import::merge`, in `crates/import/tests/merge_tables.rs` |
| `merged.json` | merges of `web/fixtures`' recordings with settings as the Open page sends them and as `tickwave merge` takes them, and the facts of the recording each one writes: its content id, title and metadata, each source's files, title, converter, origin and align, and the files it bundles | `import::merge`, in `crates/import/tests/merge_tables.rs`; convert-wasm's `merge` and the CLI, in `web/test/convert.test.ts`, which also holds their bytes equal; the CLI, in `crates/cli/tests/merge.rs`; the native viewer's Add, in `crates/viewer/src/tests/adding.rs`, and its Save, set through its list, in `crates/viewer/src/tests/merging.rs` |

Each file's `about` says what a case's fields mean.

Where the expected values come from:

- A Saleae channel's count is the edges or samples its file's header records, and a sigrok or VCD
  channel's is what the session's oracle holds. The words a reader leaves a file or signal out with
  are its own.
- A conversion's title, metadata, converter settings and rate origin follow from its settings.
- A content id and an analog channel's codes can't be worked by hand. They are the facts of the
  CLI's conversion at the commit the case was added in, which the browser's converter writes byte
  for byte too.
- A merge's axis, names and sources are worked by hand from the inputs.
- A merge's content id can't be worked by hand either. It is the CLI's merge's at the commit the
  case was added in, which the browser's merge writes byte for byte too. Its title, metadata,
  sources and bundled files follow from its inputs and settings.
