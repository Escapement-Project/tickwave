// The levels an analog channel's rises and falls are timed between, from testdata/view/levels.json,
// which present's tests read too.

import { after } from "node:test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { tickwaveCommand } from "./cli.ts";
import { saleaeAnalog } from "./saleae.ts";
import { runTable } from "./tables.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const OUT = mkdtempSync(join(tmpdir(), "tickwave-levels-"));
after(() => rmSync(OUT, { recursive: true, force: true }));
let made = 0;

/** A recording that goes from `least` to `greatest` and back in `unit`: in steps of `step`, as a
 * table's decimals are kept, or with one so small that it's kept as it came, in no steps. */
function recording(least: number, greatest: number, step: number | null, unit: string) {
  const dir = mkdtempSync(join(OUT, "in-"));
  const to = join(OUT, `${made++}.tickwave`);
  const values = [least, least + (step ?? (greatest - least) * 2 ** -20), greatest, least];
  if (step === null) writeFileSync(join(dir, "analog_0.bin"), saleaeAnalog(1_000_000, Float32Array.from(values)));
  else writeFileSync(join(dir, "table.csv"), `Time (s),OUT\n${values.map((v, i) => `${(i / 1e6).toFixed(6)},${v}\n`).join("")}`);
  const from = step === null ? ["saleae", dir, "--channel", "analog_0=OUT"] : ["csv", join(dir, "table.csv")];
  execFileSync(...tickwaveCommand("convert", ...from, ...(unit === "" ? [] : ["--unit", `OUT=${unit}`]), "-o", to), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
  return openTickwave(to);
}

runTable("levels", {
  typed: async (a, { shared }) => (await shared(a.unit, () => recording(0, 2, 0.01, a.unit))).level(0, a.text, a.shown)?.says ?? null,
  async on(a) {
    const r = await recording(a.least, a.greatest, a.step, a.unit ?? "V");
    const s = await r.swings(0, a.levels, 0, r.info.length, 10);
    return s.why ?? s.levels?.map((l) => [l.says, l.value]);
  },
});
