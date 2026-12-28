// The export form: "Export…" in the ⋯ menu opens it to write what the view shows as a VCD or a sigrok
// session file, the words as the native viewer has them (crates/viewer/src/export_form.rs).

import { exportRecording } from "../convert/export.ts";
import type { ExportFormat } from "../convert/protocol.ts";
import { formatBytes } from "../readouts.ts";
import type { WasmSource } from "../wasm/client.ts";
import { download, el, held } from "./dom.ts";

/** What the view shows, for the form to export of it. */
export interface Exportable {
  readonly source: WasmSource;
  /** The recording's file name without its extension. */
  readonly name: string;
  /** Those with a row, from the top. */
  readonly channels: string[];
  readonly hidden: number;
  /** The spans of time to choose from beside the whole, in ticks. */
  readonly screen: [number, number] | null;
  /** From A to B. */
  readonly between: [number, number] | null;
}

// Its look is the decoder dialog's (DIALOG_CSS).
export const EXPORT_CSS = `
.export-dialog input::placeholder { font-family: var(--font-text, system-ui, sans-serif); }
.export-dialog input:disabled { background: none; border-color: var(--hair, GrayText); }
.export-dialog .buttons { padding: 6px 0; }
.export-dialog .buttons .held { display: inline-grid; justify-items: center; }
.export-dialog .buttons .held > span { grid-area: 1 / 1; }
.export-dialog .buttons .held > .widest { visibility: hidden; }
.export-dialog button[aria-disabled=true] { opacity: .45; cursor: default; }
/* One line, as what comes in its place is. */
.export-dialog .bar { display: flex; align-items: center; gap: 8px; height: 18px; font-variant-numeric: tabular-nums; }
.export-dialog .bar .held { display: inline-grid; }
.export-dialog .bar .held > span { grid-area: 1 / 1; }
.export-dialog .bar .held > .widest { visibility: hidden; }
.export-dialog .bar progress { flex: 1; min-width: 0; height: 10px; accent-color: var(--ink, CanvasText); }
.export-dialog .bar .percent { min-width: 4ch; text-align: right; }
.export-dialog .bar[hidden] { display: none; }
`;

const LOWEST = "the lowest that keeps every edge";
const NO_RATE = "not for a VCD";
const CLOSES = ["Cancel", "Close"];
const DOES = ["Fetching", "Writing"];

/** Opens the form over the view whose shadow root is `into`; it is in the page only while it is
 * open. `closed` runs once it closes. Gives what closes it. */
export function openExport(into: ShadowRoot, of: Exportable, closed: () => void): () => void {
  const dialog = el("dialog", "decoder-dialog export-dialog");
  dialog.setAttribute("part", "export-dialog");
  dialog.setAttribute("aria-label", `Export ${of.name}`);

  const field = <T extends HTMLElement>(label: string, control: T): T => {
    const l = el("label", null, label);
    l.htmlFor = control.id = `export-${label.toLowerCase().replace(" ", "-")}`;
    grid.append(l, control);
    return control;
  };
  const grid = el("div", "grid");
  const format = field("Format", el("select", null));
  format.append(new Option("VCD", "vcd"), new Option("sigrok session (.sr)", "sr"));
  const time = field("Time", el("select", null));
  const spans = [
    { label: "The whole recording", window: null },
    ...(of.screen ? [{ label: "What's on screen", window: of.screen }] : []),
    ...(of.between ? [{ label: "A to B", window: of.between }] : []),
  ];
  time.append(...spans.map((s, i) => new Option(s.label, String(i))));
  if (of.between) time.selectedIndex = spans.length - 1;
  const rate = field("Sample rate", el("input", null));
  rate.type = "text";
  rate.spellcheck = false;

  const button = (key: string, click: () => void) => {
    const b = el("button", null);
    b.type = "button";
    b.dataset.key = key;
    b.addEventListener("click", click);
    return b;
  };
  const cancel = button("cancel", () => (running ? running.abort() : close()));
  const go = button("export", () => void run());
  go.textContent = "Export";
  const buttons = el("div", "buttons");
  buttons.append(cancel, go);

  const bar = el("div", "bar");
  const progress = el("progress", null);
  progress.max = 100;
  const percent = el("span", "percent");
  const said = el("div", "status");
  said.setAttribute("aria-live", "polite");

  let running: AbortController | null = null;
  /** The recording's file, once read: another export of it reads nothing again. */
  let file: File | null = null;

  const word = (w: string) => cancel.replaceChildren(held(w, CLOSES));
  const draw = () => {
    format.disabled = time.disabled = running !== null;
    rate.disabled = running !== null || format.value === "vcd";
    rate.placeholder = format.value === "vcd" ? NO_RATE : LOWEST;
    // Not disabled, which would take the focus from it.
    go.setAttribute("aria-disabled", String(running !== null));
    bar.hidden = running === null;
    said.hidden = running !== null;
  };
  const step = (does: string, share: number) => {
    if (bar.firstChild?.firstChild?.textContent !== does) bar.replaceChildren(held(does, DOES), progress, percent);
    progress.setAttribute("aria-label", does);
    progress.value = share;
    percent.textContent = `${share}%`;
  };
  const say = (...lines: string[]) => said.replaceChildren(...lines.map((l) => el("div", "line", l)));

  async function run(): Promise<void> {
    if (running) return;
    const { signal } = (running = new AbortController());
    say();
    word("Cancel");
    go.focus();
    draw();
    try {
      step("Fetching", 0);
      file ??= await of.source.whole((read, size) => step("Fetching", Math.floor((100 * read) / size)), signal);
      step("Writing", 0);
      const sr = format.value === "sr";
      const ask = { format: format.value as ExportFormat, channels: of.channels, window: spans[time.selectedIndex].window, rate: (sr && rate.value.trim()) || null };
      const exported = await exportRecording(file, ask, (share) => step("Writing", share), signal);
      if ("file" in exported) {
        const name = `${of.name}.${ask.format}`;
        download(into, name, exported.file);
        say(`Saved ${name}, ${formatBytes(exported.file.size)}`, ...exported.missing);
        word("Close");
      } else {
        rate.value = exported.rate;
        say(`Not done: ${exported.why}`);
      }
    } catch (e) {
      if (!signal.aborted) say(`Not done: ${e instanceof Error ? e.message : e}`);
    } finally {
      running = null;
      draw();
    }
  }

  function close(): void {
    if (!dialog.isConnected) return;
    running?.abort();
    dialog.remove();
    closed();
  }

  format.addEventListener("change", draw);
  rate.addEventListener("keydown", (e) => {
    if (e.key === "Enter") void run();
  });
  dialog.addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    e.preventDefault();
    close();
  });
  dialog.addEventListener("cancel", (e) => {
    e.preventDefault();
    close();
  });

  word("Cancel");
  draw();
  dialog.append(el("div", "title", `Export ${of.name}`), grid);
  if (of.hidden > 0) dialog.append(el("div", "quiet", `${of.hidden} hidden ${of.hidden === 1 ? "channel is" : "channels are"} left out`));
  dialog.append(buttons, bar, said);
  into.append(dialog);
  dialog.showModal();
  return close;
}
