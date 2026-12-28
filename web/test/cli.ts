// The converter's command line, for the tests that compare what the browser writes with what it does.

import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const REPO = new URL("../..", import.meta.url).pathname;

/** The program and arguments that run `tickwave` with `args`: the binary TICKWAVE_CLI names, an
 * absolute path, as CI gives the one it has built, or else cargo's, built first where its source has
 * changed. Run from the repository's root. */
export function tickwaveCommand(...args: string[]): [string, string[]] {
  const built = process.env.TICKWAVE_CLI;
  return built ? [built, args] : ["cargo", ["run", "-q", "--release", "-p", "escapement-tickwave-cli", "--", ...args]];
}

/** What `args` write into a file called `name`, and what the command says of it. Paths in them are
 * from the repository's root. */
export function commandWrites(name: string, ...args: string[]): { bytes: Buffer; says: string } {
  const dir = mkdtempSync(join(tmpdir(), "tickwave-writes-"));
  try {
    const to = join(dir, name);
    const [program, given] = tickwaveCommand(...args, "-o", to);
    const { status, stderr } = spawnSync(program, given, { cwd: REPO, encoding: "utf8" });
    if (status !== 0) throw new Error(stderr);
    return { bytes: readFileSync(to), says: stderr };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
