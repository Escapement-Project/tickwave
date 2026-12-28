---
name: tickwave-development
description: Work on tickwave itself, in its own repository. Which build and tests a change needs, in which order, what passes without having run, which files have to change together, and which expected answers to write again. Use it before changing code, docs, fixtures or tests in this repository, when setting up a fresh checkout or worktree, and when a check fails in CI but not here.
---

# Working on tickwave

`AGENTS.md` has the rules, `ARCHITECTURE.md` says where things are, and the README's "Checks for a change" lists all that CI runs. This says which part of that a change needs, and what goes wrong without a word.

## A fresh checkout

In this order, as each uses the one before:

1. `crates/wasm/build.sh`, `crates/convert-wasm/build.sh` and `crates/decode-wasm/build.sh`
2. `cd web && npm ci && npm run build`
3. `cargo build --release -p escapement-tickwave-cli --features viewer`
4. `cd web && npm run generate`

Until then a green `cargo test` means less than it looks: tests that need a generated recording in `web/fixtures` skip without failing. A Rust test that reads one has to skip in the same way, as CI's rust job has none of them. Its `web-viewer` job runs them.

One target folder for each worktree. Two that share one take each other's crates for their own.

## What a change needs

| Changed | Run |
| --- | --- |
| any Rust | `cargo fmt --check`, clippy with the newest stable, and the tests of the crate and of those above it |
| `crates/view`, `present`, `decode` or `decoders` | the three `build.sh` again as well, then the web's tests: the browser runs its own build of them, and an old one says nothing |
| `crates/egui` | `-p escapement-tickwave-egui --features decode`; without the feature most of its tests aren't there |
| `crates/decoders` | `-p escapement-tickwave-decoders --all-features`; without it, the test of the expected output isn't there |
| a public signature | `cargo clippy --manifest-path fuzz/Cargo.toml --bins`: the fuzz crate is a workspace of its own |
| doc comments, help texts | `cargo doc` with the README's flags; `[[table]]` outside code reads as a broken link |
| `web/src` | `npm run typecheck`, `npm run lint`, `npm test`, then `npx playwright test <spec>` in both browsers |
| anything drawn | look at it, by day and night, and at 320 and 390 px on the web |
| `site/` or any Markdown the site takes | `npm run build`, which fails on a dead link |
| code of any kind | `.github/scripts/simple.py check` |

`npx playwright test` builds the page and starts its own server. It uses ports 8124 to 8126, and fails if a server has them.

CI's browsers have DejaVu Sans in place of a system font, which is wider. Text that just fits here doesn't there.

## What changes together

- **A rule that both viewers have:** its table in `testdata/view/` first, then the TypeScript and the Rust. Their READMEs say which modules read which table.
- **A command or an option:** its doc comment in `crates/cli/src/main.rs`, which is its help, `site/docs/converter.md`, and for a new command the examples on the help's first page. A key in `--json` goes into `ANSWERS.md`, which a test holds to real answers. What `skills/` says of a command is held to its help.
- **What a decoder puts out, or keeps between edges:** its `output` or `state` version (`DECODING.md`, "Versions and state as data"). Recordings hold decode records that depend on it.
- **The format or the sidecar:** `FORMAT.md` or `ANNOTATIONS.md`, with a version, agreed with the user first.
- **What the viewer or a figure looks like:** the pictures in the docs, `npm run figures -- <page>`.
- **Anything a user notices:** a line in `CHANGELOG.md` under Unreleased. It says what they can do, not how it works.

## Expected answers

Read the difference before writing any of them again.

| Of | Write them with |
| --- | --- |
| the decoders | `TICKWAVE_EXPECTED=write cargo test -p escapement-tickwave-decoders --all-features --test expected`; `overwrite` where neither output nor state changed |
| `tickwave look` | `TICKWAVE_EXPECTED=overwrite cargo test -p escapement-tickwave-cli --test look --test against` |
| `tickwave render` | `TICKWAVE_EXPECTED=write cargo test -p escapement-tickwave-render --test svg` |

## Tests and figures

- Break the new behaviour on purpose and see its test fail. A test that needs a file, a feature or a browser it doesn't have may have passed without running.
- Count speed in instructions: `cargo bench -p escapement-tickwave-bench`, whose README says how. Identical code can differ by a percent or so where inlining falls out differently.
- A browser test that fails once in many: `--repeat-each 20 --workers` with more than usual, and look for the wait it lacks. Don't lengthen a timeout.
