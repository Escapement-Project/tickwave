# Capture fixtures

The captures here are sigrok sessions and VCD files, which import's tests, the CLI's and the web's
convert. A session's `.oracle.txt` is what libsigrok reads from it, and each `.vcd` beside a `.sr`
is sigrok-cli's VCD of it. `make-oracles.py` writes both, and says where each session and CSV came
from. The Saleae exports are in `testdata/saleae/`.

Two files hold cases that every converter reads, so each is held to the same answers:

| File | Holds | Readers |
| --- | --- | --- |
| `described.json` | what each capture fixture offers to convert, as the Open page lists it: its channels, what the reader left out and why, and whether a Saleae export records no sample rate | `import::capture`'s `describe`, in `crates/import/tests/capture.rs`; convert-wasm's `describe`, in `web/test/convert.test.ts` |
| `converted.json` | conversions of the fixtures with settings as the Open page sends them and as `tickwave convert` takes them, and the facts of the recording each one writes: its content id, title, metadata, the converter's settings, where its sample rate came from, and each analog channel's codes | `import::capture`'s `convert`, in `crates/import/tests/capture.rs`; convert-wasm's `convert` and the CLI, in `web/test/convert.test.ts`, which also holds their bytes equal; the native viewer's conversion of a capture as it opens, every channel under its own name, in `crates/viewer/src/tests/converting.rs`, and its Save with the list set as each case's settings say, in `crates/viewer/src/tests/saving.rs` |

Each file's `about` says what a case's fields mean.

Where the expected values come from:

- A Saleae channel's count is the edges or samples its file's header records, and a sigrok or VCD
  channel's is what the session's oracle holds. The words a reader leaves a file or signal out with
  are its own.
- A conversion's title, metadata, converter settings and rate origin follow from its settings.
- A content id and an analog channel's codes can't be worked by hand. They are the facts of the
  CLI's conversion at the commit the case was added in, which the browser's converter writes byte
  for byte too.
