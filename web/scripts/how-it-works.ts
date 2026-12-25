// Makes what the figures of site/docs/how-it-works.md draw from real recordings, and holds the
// fetching figure's rules to what the web reader asks for. Run from web/, with the WebAssembly
// built, giving the folder that holds the recordings of
// https://github.com/Escapement-Project/mculink-recordings:
//
//     node scripts/how-it-works.ts ../../mculink-recordings/2026-11-04
//
// It writes site/how-it-works/data/, which site.ts puts beside the page, and
// fixtures/how-it-works-requests.json, which test/how-it-works.test.ts holds the rules to since the
// recordings aren't in the repository.

import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";
import { FIRST_READ, needs, reads, requests, type Part } from "../../site/how-it-works/reader.ts";
import { Recording } from "../../site/how-it-works/trace.ts";
import { MemoryBytes } from "../src/wasm/bytes.ts";
import { openTickwave } from "./node-wasm.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const from = process.argv[2];
if (!from) throw new Error("how-it-works.ts wants the folder of the recordings");
const data = join(repo, "site/how-it-works/data");
mkdirSync(data, { recursive: true });

/** Runs an example of a crate's in release and gives back the files it writes in the folder it's given. */
function example(crate: string, files: string[], args: (dir: string) => string[]): Buffer[] {
  const dir = mkdtempSync(join(tmpdir(), "how-it-works-"));
  try {
    execFileSync("cargo", ["run", "--release", "-q", "-p", crate, "--example", "how_it_works", "--", ...args(dir)], { cwd: repo, stdio: "inherit" });
    return files.map((f) => readFileSync(join(dir, f)));
  } finally {
    rmSync(dir, { recursive: true });
  }
}

const OSCAN1 = join(from, "gcc-oscan1-probe-rs.tickwave");
const [drawn] = example("escapement-tickwave-format", ["oscan1.bin"], (dir) => [OSCAN1, "TCKC", join(dir, "oscan1.bin"), "652ms", "14885ms", "22090ms", "26690ms", "28720ms"]);
writeFileSync(join(data, "oscan1.bin.gz"), gzipSync(drawn, { level: 9 }));

const SWD = join(from, "gcc-swd-reads.tickwave");
const [passage, checkpoints] = example("escapement-tickwave-decoders", ["stack.json", "jump.json"], (dir) => [SWD, dir, "392705800", "392727950"]);
writeFileSync(join(data, "stack.json.gz"), gzipSync(passage, { level: 9 }));
writeFileSync(join(data, "jump.json.gz"), gzipSync(checkpoints, { level: 9 }));

// ---- What the reader asks for, view by view ----

/** A recording's bytes, keeping what was asked of them. */
class Asked extends MemoryBytes {
  ranges: [number, number][] = [];
  override read(from: number, to: number, signal?: AbortSignal): Promise<Uint8Array> {
    this.ranges.push([from, to]);
    return super.read(from, to, signal);
  }
}

/** Views as `[from, width, columns]`: a dive to 5 ms at the clock's faster half, a pan there, one
 * back out, and others elsewhere. */
const VIEWS: [number, number, number][] = [
  [0, 29_475_994_970, 1600],
  [14e9, 1e9, 1600],
  [14.9e9, 1e8, 1600],
  [14.95e9, 5e6, 1600],
  [14.953e9, 5e6, 1600],
  [14.99e9, 5e6, 1600],
  [12e9, 6e9, 700],
  [26.6e9, 2e8, 700],
  [0, 1e6, 700],
  [29.47e9, 5e6, 1000],
  [14.893e9, 2000, 1400],
];

const recording = new Recording(drawn);
const bytes = new Asked(readFileSync(OSCAN1), "gcc-oscan1-probe-rs.tickwave");
const opened = await openTickwave(OSCAN1, bytes, FIRST_READ);
const held = new Set<number>([]);
const recorded: { view: [number, number, number]; asked: [number, number][] }[] = [];
bytes.ranges = [];
for (const view of VIEWS) {
  const [at, width, columns] = view;
  const per = width / columns;
  const { length } = recording.head;
  await Promise.all(
    recording.channels.map(async (_, c) => {
      const [lo, hi] = reads(at, at + width, length);
      if (!(await opened.overview(c, lo, hi, per))) await opened.edges(c, lo, hi);
    }),
  );
  const asked = bytes.ranges.sort((a, b) => a[0] - b[0]);
  bytes.ranges = [];
  // The figure's rules, a round for the index pages and one for what they place.
  const wants = recording.channels.map((trace, c) => needs(trace, c, ...reads(at, at + width, length), per));
  const lacking = (parts: Part[]) => parts.filter((p) => !held.has(p.from));
  const rounds = [lacking(wants.flatMap((w) => w.pages)), lacking(wants.flatMap((w) => w.parts))];
  const ruled = rounds.flatMap(requests).sort((a, b) => a[0] - b[0]);
  for (const p of rounds.flat()) held.add(p.from);
  if (JSON.stringify(asked) !== JSON.stringify(ruled)) throw new Error(`the view ${view.join(" ")}: the reader asks for ${JSON.stringify(asked)}, the figure for ${JSON.stringify(ruled)}`);
  recorded.push({ view, asked });
}
writeFileSync(join(repo, "web/fixtures/how-it-works-requests.json"), `${JSON.stringify(recorded, null, 1)}\n`);
