// Runs recordings that must be refused through the WASM build, and checks each is refused with an
// error, never a panic: a panic traps the module, and with it every recording on the page.
//   node crates/wasm/refusals.mjs
// - Each file in web/fixtures/crafted/, read as a page reads it: refused somewhere on the way.
// - identify-swd.tickwave with a corrupt index page handed in: refused, and the recording then
//   answers every call with an answer or an error, and reads once the right page comes in.
// - Out-of-range channels, levels, groups and ticks asked of a good recording, and bytes handed in
//   that are not the ones asked for: an answer that holds nothing, or an error.
import { readFileSync, readdirSync } from "node:fs";
import { ask, open } from "./whole.mjs";
import { footerStart } from "./pkg/escapement_tickwave_wasm.js";

const fixtures = new URL("../../web/fixtures/", import.meta.url);
let failed = 0;

/// Runs `f`; a panic fails the check, an error is returned, anything else is `null`.
function attempt(what, f) {
  try {
    f();
    return null;
  } catch (e) {
    if (e instanceof WebAssembly.RuntimeError) {
      console.log(`${what}: PANICKED: ${e.message}`);
      failed++;
      return null;
    }
    return e;
  }
}

/// Everything a page reads of `file`: each channel's coarsest level, from the footer, then each
/// level below it and its items over the whole recording, with the gaps or breaks they need, a
/// digital channel's edges counted and its periods, the bundle and the annotation parts.
function readAll(file) {
  const rec = open(file);
  const header = JSON.parse(rec.header);
  const end = header.length;
  const call = (read) => ask(rec, file, read);
  const derived = (header.derived ?? []).map(() => ({ kind: "derived" }));
  for (const [o, c] of [...header.channels, ...derived].entries()) {
    call(() => rec.overview(o, 0, end, Infinity));
    for (let shift = 62; shift >= 0; shift--) call(() => rec.overview(o, 0, end, 2 ** shift));
    if (c.kind !== "digital") {
      call(() => rec.samples(o, 0, end));
      continue;
    }
    call(() => rec.edges(o, 0, end));
    call(() => rec.edgeCount(o, 1, end - 1));
    const periods = call(() => rec.periods(o, 0, end, 2 ** 20, 2 ** 21));
    do {
      for (let g = 0; g < periods.groups; g++) {
        call(() => rec.readPeriods(periods, g));
        periods.count();
      }
    } while (periods.passed());
    periods.stats();
    periods.free();
  }
  if (rec.bundled()) {
    const include = Object.keys(JSON.parse(call(() => rec.bundleFiles()))).filter((name) => !name.endsWith(".toml"));
    const hand = JSON.stringify({ format: "tickwave-annotations/1", recording_id: header.content_id, include });
    const read = JSON.parse(call(() => rec.annotations(hand, -(2 ** 53), 2 ** 53)));
    if (!read.complete || read.list.length === 0) throw new Error("its annotations didn't all read");
  }
  rec.free();
}

for (const name of readdirSync(new URL("crafted/", fixtures)).filter((n) => n.endsWith(".tickwave")).sort()) {
  const e = attempt(name, () => readAll(readFileSync(new URL(`crafted/${name}`, fixtures))));
  console.log(e ? `${name}: refused: ${e.message}` : `${name}: READ THROUGH`);
  if (!e) failed++;
}
// The good fixtures read through, energy's bundle and derived channel and paged-gaps' list among
// them.
for (const name of ["identify-swd.tickwave", "identify-jtag.tickwave", "swd50-cut.tickwave", "energy.tickwave", "paged-gaps.tickwave"]) {
  const e = attempt(name, () => readAll(readFileSync(new URL(name, fixtures))));
  console.log(`${name}: ${e ? `REFUSED: ${e.message}` : "read"}`);
  if (e) failed++;
}

const swd = readFileSync(new URL("identify-swd.tickwave", fixtures));
// Each range with its last entry's byte changed, a copy: its check no longer matches.
const corrupt = (b) => {
  const c = new Uint8Array(b);
  c[c.length - 9] ^= 0x40;
  return c;
};
const rec = open(swd);
const refused = attempt("a corrupt page", () => ask(rec, swd, () => rec.edges(0, 0, 1000), corrupt));
console.log(`a corrupt page: ${refused ? `refused: ${refused.message}` : "READ THROUGH"}`);
if (!refused) failed++;
const calls = {
  "edges": () => rec.edges(0, 0, 1000),
  "edgeCount": () => rec.edgeCount(0, 5, 1000),
  "periods": () => rec.periods(0, 0, 1000, 2 ** 20, 2 ** 21),
  "overview": () => rec.overview(0, 0, 1000, Infinity),
  "missing": () => rec.missing(),
  "header": () => rec.header,
};
for (const [what, f] of Object.entries(calls)) {
  const e = attempt(`after a corrupt page, ${what}`, f);
  console.log(`after a corrupt page, ${what}: ${e ? `error: ${e.message}` : "answered"}`);
}
// The right pages in place of the corrupt ones: the recording reads.
const e = attempt("the right pages after a corrupt one", () => {
  if (ask(rec, swd, () => rec.edges(0, 0, 2 ** 40)).ticks.length < 1) throw new Error("no edge");
});
console.log(`the right pages after a corrupt one: ${e ? `error: ${e.message}` : "read"}`);
if (e) failed++;

const good = open(swd);
const energy = readFileSync(new URL("energy.tickwave", fixtures));
const bundled = open(energy);
const call = (read, edit) => ask(good, swd, read, edit);
const short = (b) => b.subarray(0, b.length - 1);
const periods = call(() => good.periods(0, 0, 1000, 2 ** 20, 2 ** 21));
const wrong = {
  "edges(99, ..)": () => call(() => good.edges(99, 0, 1)),
  "edgeCount(99, ..)": () => call(() => good.edgeCount(99, 0, 1)),
  "periods(99, ..)": () => call(() => good.periods(99, 0, 1, 1, 1)),
  "samples(99, ..)": () => call(() => good.samples(99, 0, 1)),
  "samples(0, ..), a digital channel": () => call(() => good.samples(0, 0, 1)),
  "overview(99, ..)": () => call(() => good.overview(99, 0, 1, Infinity)),
  "readPeriods(.., 99)": () => call(() => good.readPeriods(periods, 99)),
  "edges(1, ..), every range a byte short": () => call(() => good.edges(1, 0, 1000), short),
  "bundleFiles(), no bundle": () => call(() => good.bundleFiles()),
  "annotations(..), no bundle": () => call(() => good.annotations("{}", 0, 1)),
  "footerStart(a byte past the trailer)": () => footerStart(swd.subarray(0, swd.length - 1), swd.length - 1),
};
for (const [what, f] of Object.entries(wrong)) {
  const e = attempt(what, f);
  console.log(`${what}: ${e ? `error: ${e.message}` : "ANSWERED"}`);
  if (!e) failed++;
}
// Ticks no recording holds: an answer that holds nothing past it.
for (const [s, e] of [[-1e300, 1e300], [Infinity, Infinity], [NaN, NaN], [2 ** 60, -(2 ** 60)]]) {
  for (const [what, f] of Object.entries({
    edges: () => call(() => good.edges(0, s, e)),
    edgeCount: () => call(() => good.edgeCount(0, s, e)),
    periods: () => call(() => good.periods(0, s, e, NaN, 0)),
    overview: () => call(() => good.overview(0, s, e, 2 ** 40)),
    annotations: () => ask(bundled, energy, () => bundled.annotations("not JSON", s, e)),
  })) {
    const why = attempt(`${what} over [${s}, ${e})`, f);
    if (why) {
      console.log(`${what} over [${s}, ${e}): REFUSED: ${why.message}`);
      failed++;
    }
  }
}
if (failed > 0) {
  console.log(`${failed} failed`);
  process.exit(1);
}
