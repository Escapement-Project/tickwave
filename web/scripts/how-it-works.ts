// Makes what the figures of site/how-it-works/ draw from a real recording. Run from web/, giving the
// folder that holds the recordings of https://github.com/Escapement-Project/mculink-recordings:
//
//     node scripts/how-it-works.ts ../../mculink-recordings/2026-11-04
//
// It writes site/how-it-works/data/, which site.ts puts beside the page.

import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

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
