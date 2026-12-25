// The converter's command line, for the tests that compare what the browser writes with what it does.

/** The program and arguments that run `tickwave` with `args`: the binary TICKWAVE_CLI names, an
 * absolute path, as CI gives the one it has built, or else cargo's, built first where its source has
 * changed. Run from the repository's root. */
export function tickwaveCommand(...args: string[]): [string, string[]] {
  const built = process.env.TICKWAVE_CLI;
  return built ? [built, args] : ["cargo", ["run", "-q", "--release", "-p", "escapement-tickwave-cli", "--", ...args]];
}
