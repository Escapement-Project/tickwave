// A form over a view that writes a file from its recording: it fetches one at an address whole,
// says how far it is, can be stopped, hands the file over as a download, and says what it did.

import { formatBytes } from "../readouts.ts";
import type { WasmSource } from "../wasm/client.ts";
import { download, el, held } from "./dom.ts";
import { englishOf, type Marked, of, tr, trMark } from "../tr.ts";

/** A file written, and what to say of it, a line each. */
export interface Written {
  readonly name: string;
  readonly file: Blob;
  readonly says: readonly string[];
}

export interface FormOf {
  /** What its part, its fields and its button are named by. */
  readonly key: string;
  readonly title: string;
  /** The word on the button that writes. */
  readonly does: string;
  readonly source: WasmSource;
  /** Writes the file from the recording's, `on` told how far it is, in percent, null for what can't say,
   * and whether its `notes` are going in; it rejects with why there is none. */
  write(file: File, on: (percent: number | null, notes?: boolean) => void, signal: AbortSignal): Promise<Written>;
  closed(): void;
}

// Over `DIALOG_CSS`.
export const FILE_FORM_CSS = `
.file-form input::placeholder { font-family: var(--font-text, system-ui, sans-serif); }
.file-form input:disabled { background: none; border-color: var(--hair, GrayText); }
.file-form output { font-family: var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums; }
.file-form .held { display: inline-grid; }
.file-form .held > span { grid-area: 1 / 1; }
.file-form .held > .widest { visibility: hidden; }
.file-form .buttons { padding: 6px 0; }
.file-form .buttons .held { justify-items: center; }
.file-form button[aria-disabled=true] { opacity: .45; cursor: default; }
/* One line, as what comes in its place is. */
.file-form .bar { display: flex; align-items: center; gap: 8px; height: 18px; font-variant-numeric: tabular-nums; }
.file-form .bar progress { flex: 1; min-width: 0; height: 10px; accent-color: var(--ink, CanvasText); }
.file-form .bar .percent { min-width: 4ch; text-align: right; }
.file-form .bar[hidden] { display: none; }
`;

const CLOSES = [trMark("Cancel"), trMark("Close")];
const DOES = [trMark("Fetching"), trMark("Writing"), trMark("Putting its notes in")];

export class FileForm {
  readonly #of: FormOf;
  readonly #dialog: HTMLDialogElement;
  readonly #grid = el("div", "grid");
  readonly #cancel: HTMLButtonElement;
  readonly #go: HTMLButtonElement;
  readonly #bar = el("div", "bar");
  readonly #progress = el("progress", null);
  readonly #percent = el("span", "percent");
  readonly #said = el("div", "status");
  /** Whether each field can be changed, but for while it writes. */
  readonly #fields = new Map<HTMLInputElement | HTMLSelectElement, () => boolean>();
  #running: AbortController | null = null;
  /** The recording's file, once read: another file from it reads nothing again. */
  #file: File | null = null;

  constructor(of: FormOf) {
    this.#of = of;
    const dialog = (this.#dialog = el("dialog", "modal file-form"));
    dialog.setAttribute("part", `${of.key}-dialog`);
    dialog.setAttribute("aria-label", of.title);
    this.#cancel = this.#button("cancel", () => (this.#running ? this.#running.abort() : this.close()));
    this.#go = this.#button(of.key, () => void this.run());
    this.#go.textContent = of.does;
    const buttons = el("div", "buttons");
    buttons.append(this.#cancel, this.#go);
    this.#progress.max = 100;
    this.#said.setAttribute("aria-live", "polite");
    dialog.append(el("div", "title", of.title), this.#grid, buttons, this.#bar, this.#said);
    for (const type of ["keydown", "cancel"] as const) {
      dialog.addEventListener(type, (e) => {
        if (e.defaultPrevented || (e instanceof KeyboardEvent && e.key !== "Escape")) return;
        e.preventDefault();
        this.close();
      });
    }
    this.#word("Cancel");
  }

  /** Adds a field, or what stands in one's place, under `label`; `open` says whether the reader can
   * change it. */
  field<T extends HTMLInputElement | HTMLSelectElement | HTMLOutputElement>(label: Marked, control: T, open: () => boolean = () => true): T {
    const l = el("label", null, of(label));
    l.htmlFor = control.id = `${this.#of.key}-${englishOf(label).toLowerCase().replace(" ", "-")}`;
    this.#grid.append(l, control);
    if (control instanceof HTMLOutputElement) return control;
    this.#fields.set(control, open);
    if (control instanceof HTMLInputElement) {
      control.type = "text";
      control.spellcheck = false;
      control.addEventListener("keydown", (e) => {
        if (e.key === "Enter") void this.run();
      });
    }
    return control;
  }

  /** Says `text` under the fields. */
  note(text: string): void {
    this.#cancel.parentElement!.before(el("div", "quiet", text));
  }

  /** Shows it over the view whose shadow root is `into`. It is in the page only while open. */
  open(into: ShadowRoot): void {
    this.draw();
    into.append(this.#dialog);
    this.#dialog.showModal();
  }

  close(): void {
    if (!this.#dialog.isConnected) return;
    this.#running?.abort();
    this.#dialog.remove();
    this.#of.closed();
  }

  /** Has its fields and buttons stand as they can be used now. */
  draw(): void {
    const running = this.#running !== null;
    for (const [field, open] of this.#fields) field.disabled = running || !open();
    // Not disabled, which would take the focus from it.
    this.#go.setAttribute("aria-disabled", String(running));
    this.#bar.hidden = !running;
    this.#said.hidden = running;
  }

  async run(): Promise<void> {
    if (this.#running) return;
    const { signal } = (this.#running = new AbortController());
    this.#say();
    this.#word("Cancel");
    this.#go.focus();
    this.draw();
    try {
      this.#step("Fetching", 0);
      this.#file ??= await this.#of.source.whole((read, size) => this.#step("Fetching", Math.floor((100 * read) / size)), signal);
      this.#step("Writing", 0);
      const { name, file, says } = await this.#of.write(this.#file, (percent, notes = false) => this.#step(notes ? "Putting its notes in" : "Writing", percent), signal);
      download(name, file);
      this.#say(tr("Saved {file}, {size}", { file: name, size: formatBytes(file.size) }), ...says);
      this.#word("Close");
    } catch (e) {
      if (!signal.aborted) this.#say(tr("Not done: {why}", { why: e instanceof Error ? e.message : String(e) }));
    } finally {
      this.#running = null;
      this.draw();
    }
  }

  #button(key: string, click: () => void): HTMLButtonElement {
    const b = el("button", null);
    b.type = "button";
    b.dataset.key = key;
    b.addEventListener("click", click);
    return b;
  }

  #word(w: string): void {
    this.#cancel.replaceChildren(held(of(w), CLOSES.map(of)));
  }

  #step(does: string, percent: number | null): void {
    if (this.#bar.dataset.does !== does) {
      this.#bar.dataset.does = does;
      this.#bar.replaceChildren(held(of(does), DOES.map(of)), this.#progress, this.#percent);
    }
    this.#progress.setAttribute("aria-label", of(does));
    if (percent === null) this.#progress.removeAttribute("value");
    else this.#progress.value = percent;
    this.#percent.textContent = percent === null ? "" : `${percent}%`;
  }

  #say(...lines: string[]): void {
    this.#said.replaceChildren(...lines.map((l) => el("div", "line", l)));
  }
}
