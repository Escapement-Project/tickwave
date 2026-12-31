// The picture of the app on its docs page: its window on a display of its own, with the example that
// the app starts with, by day and by night. Run it again when the window's look changes, on Linux,
// after `cargo build --release -p escapement-tickwave-viewer`:
//
//   node scripts/app-figure.ts
//
// It writes site/docs/img/native-viewer/window-day.webp and -night.webp. It needs Xvfb and xdotool, and
// ffmpeg with libwebp.

import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as after } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const repo = fileURLToPath(new URL("../..", import.meta.url));
const app = join(repo, "target/release/tickwave-viewer");
const out = join(repo, "site/docs/img/native-viewer");
const recording = join(repo, "web/fixtures/identify-swd.tickwave");
const sidecar = join(repo, "crates/viewer/src/examples/identify-swd.annotations.toml");
/** The first read of the recording, which the app opens at with its card. */
const AT = "swd/transfer/377095057";
/** The window, and its pixels to a point: as the other figures (doc-figures.ts). */
const [WIDE, HIGH, SCALE] = [900, 770, 3];
/** The display's width, whose middle is beside the window, also while that has the size it opens in: the
 * pointer starts there. */
const DISPLAY_WIDE = 2600 * SCALE;
/** Where the pointer rests. */
const ASIDE = [String(DISPLAY_WIDE - SCALE), "0"];

const scratch = mkdtempSync(join(tmpdir(), "tickwave-app-figure-"));
const running: ChildProcess[] = [];
process.on("exit", () => {
  for (const p of running) p.kill();
  rmSync(scratch, { recursive: true, force: true });
});

const [wide, high] = [WIDE * SCALE, HIGH * SCALE];
const xvfb = spawn("Xvfb", ["-displayfd", "3", "-screen", "0", `${DISPLAY_WIDE}x${high}x24`, "-nolisten", "tcp"], { stdio: ["ignore", "ignore", "ignore", "pipe"] });
running.push(xvfb);
const DISPLAY = `:${String(await new Promise((there) => xvfb.stdio[3]!.once("data", there))).trim()}`;
const xdotool = (...args: string[]) => execFileSync("xdotool", args, { env: { ...process.env, DISPLAY }, encoding: "utf8" }).trim();
const grab = (...as: string[]) => execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "x11grab", "-draw_mouse", "0", "-video_size", `${wide}x${high}`, "-i", DISPLAY, "-frames:v", "1", ...as]);

/** Waits for the window to stay as it is. */
async function settled(): Promise<void> {
  const now = join(scratch, "now.bmp");
  let was = Buffer.alloc(0);
  for (let tries = 0; tries < 40; tries++) {
    grab(now);
    const is = readFileSync(now);
    if (is.equals(was)) return;
    was = is;
    await after(1000);
  }
  throw new Error("app-figure: the window doesn't come to rest");
}

mkdirSync(out, { recursive: true });
for (const face of ["day", "night"]) {
  // Its settings and its lists are its own, and it finds no other window to hand the recording to.
  const home = join(scratch, face);
  mkdirSync(join(home, "tickwave"), { recursive: true });
  writeFileSync(join(home, "tickwave/tickwave-viewer.json"), JSON.stringify({ face }));
  const { WAYLAND_DISPLAY: _, ...env } = process.env;
  const folders = Object.fromEntries(["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"].map((name) => [name, home]));
  const viewer = spawn(app, ["--new-window", recording, "--sidecar", sidecar, "--at", AT], {
    env: { ...env, ...folders, DISPLAY, WINIT_X11_SCALE_FACTOR: String(SCALE), LIBGL_ALWAYS_SOFTWARE: "1", DBUS_SESSION_BUS_ADDRESS: "unix:path=/nonexistent" },
    stdio: "ignore",
  });
  running.push(viewer);
  const id = execFileSync("timeout", ["30", "xdotool", "search", "--sync", "--onlyvisible", "--name", "tickwave"], { env: { ...process.env, DISPLAY }, encoding: "utf8" }).trim().split("\n")[0];
  xdotool("windowmove", id, "0", "0", "windowsize", "--sync", id, String(wide), String(high));
  await settled();
  // It opens with the read's wires in sight: the decoder's own row is over them.
  xdotool("mousemove", String(100 * SCALE), String(280 * SCALE), "sleep", "0.5", "click", "--repeat", "10", "--delay", "50", "4");
  xdotool("mousemove", ...ASIDE);
  await settled();
  const file = join(out, `window-${face}.webp`);
  grab("-c:v", "libwebp", "-lossless", "1", "-quality", "100", "-compression_level", "6", file);
  console.log(file);
  const over = new Promise((gone) => viewer.once("exit", gone));
  viewer.kill();
  await over;
}
process.exit(0);
