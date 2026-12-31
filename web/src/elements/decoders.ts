// The sheet for a view's decoders. `+ Row` drops it down on the list of what can be added
// (add-list.ts), where a decoder picked gives way to its form; a decoder's name, on that decoder's
// own form (decoder-form.ts).

import { ADD_LIST_CSS, AddList, type AddListHost } from "./add-list.ts";
import { DECODER_FORM_CSS, DecoderForm, citedLines, type DecoderFormHost } from "./decoder-form.ts";
import { el } from "./dom.ts";
import { icon } from "./icons.ts";
import { Sheet } from "./sheet.ts";
import { tr } from "../tr.ts";

export interface DecodersHost extends Omit<AddListHost, "analyses">, DecoderFormHost {
  /** What stands for the recording now, which the settings let go of are kept for. */
  recording(): object | null;
}

/** Fields in a sheet of the view. */
export const DECODERS_CSS = `
.pop .quiet { color: var(--ink-2, GrayText); }
.pop :is(input[type=text], select) { box-sizing: border-box; width: 100%; min-width: 0; max-width: 100%; height: 30px; padding: 2px 8px;
  border: 1px solid var(--rule, GrayText); border-radius: 6px; background: var(--raised, Canvas); color: inherit; font: inherit; }
.pop input[type=checkbox] { width: 16px; height: 16px; margin: 4px 0; accent-color: var(--ink, CanvasText); }
.pop input[aria-invalid=true] { border-color: var(--fault-ink, CanvasText); }
.pop :focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 1px; }
.decoder-dialog .top { justify-content: flex-start; gap: 4px; }
.decoder-dialog .top h2 { flex: 1; min-width: 0; }
/* Its arrow, not its ground, stands on the sheet's edge. */
.decoder-dialog .back { margin-left: -6px; }
.decoder-dialog .back[hidden] { display: none; }
.decoder-dialog .body, .decoder-dialog .form-of { display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; }
.decoder-dialog .setting input { font-family: var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums; }
.decoder-dialog .status { color: var(--ink, CanvasText); overflow-wrap: anywhere; }
.decoder-dialog .status:empty { display: none; }
.decoder-dialog .entries { margin-top: -2px; }
@media (max-width: 640px) {
  .decoder-dialog .back { margin-left: -12px; }
  .pop :is(input[type=text], select) { height: 42px; }
  .pop input[type=checkbox] { width: 22px; height: 22px; }
}
${ADD_LIST_CSS}${DECODER_FORM_CSS}`;

export class DecoderSheet {
  readonly el = el("div", "pop decoder-dialog");
  readonly #host: DecodersHost;
  readonly #sheet: Sheet;
  readonly #title = el("h2", null);
  /** From the form of what is being added to the list it was picked in. */
  readonly #back = Object.assign(el("button", "close back"), { type: "button", title: tr("Back to the list"), ariaLabel: tr("Back to the list"), hidden: true });
  readonly #body = el("div", "body");
  /** Makes a change: answered once it is made or refused. */
  readonly change: DecodersHost["change"];
  readonly #list: AddList;
  readonly #cited = el("div", null);
  #form: DecoderForm | null = null;
  #opener: () => HTMLElement = () => this.el;
  /** By recording, the settings the reader had before they went to the recording's, by decoder. */
  readonly #yours = new WeakMap<object, Map<string, Record<string, unknown>>>();

  constructor(host: DecodersHost) {
    [this.#host, this.change] = [host, host.change];
    const said = { role: "dialog", part: "decoder-dialog", tabindex: "-1" };
    for (const [name, value] of Object.entries(said)) this.el.setAttribute(name, value);
    this.el.hidden = true;
    const top = el("div", "top");
    this.#back.append(icon("back"));
    this.#back.addEventListener("click", () => this.#adding());
    top.append(this.#back, this.#title);
    this.el.append(top, this.#body);
    this.el.addEventListener("pointerdown", (e) => (e.target as Element).closest("button") && this.#form?.hold());
    this.#list = new AddList({ ...host, analyses: () => host.decoding().analyses }, (add) => this.#put(new DecoderForm(host, add, new Map(), () => this.close())), () => this.close());
    this.#sheet = new Sheet(this.el, () => this.#opener(), () => this.#opener(), "right-start", () => {}, {
      first: () => (this.#form ? (this.#form.id === null ? this.#form.first : null) : this.#list.field),
      onEscape: () => this.#form?.letGo(),
      onShut: (focus) => {
        this.#form?.leave();
        this.#form = null;
        this.#body.replaceChildren();
        if (focus) this.#opener().scrollIntoView({ block: "nearest" });
      },
    });
  }

  get open(): boolean {
    return this.#sheet.open;
  }

  /** Opened on the list of what can be added, its field focused; shut, where it is open there. */
  openAdd(opener: () => HTMLElement): void {
    if (this.open && opener() === this.#opener()) return this.close();
    this.#moveTo(opener);
    this.#adding();
    this.#sheet.show();
  }

  /** Opened on analysis `k`'s form; shut, where it is open there. */
  openEdit(k: number, opener: () => HTMLElement): void {
    const info = this.#host.decoding().analyses?.analyses[k];
    if (!info) return;
    if (this.open && this.#form?.id === info.id) return this.close();
    this.#moveTo(opener);
    this.#put(new DecoderForm(this.#host, info.id, this.#kept(), () => this.close()));
    this.#sheet.show();
  }

  /** Put away, the focus back on what opened it. */
  close(): void {
    this.#sheet.shut(true);
  }

  /** What the decode holds changed: drawn again where open, the passes' progress in place. */
  refresh(): void {
    if (!this.open) return;
    // The analysis the form is of is gone: nothing is left to say of it.
    if (this.#form?.gone) return this.close();
    if (this.#form) {
      this.#form.draw();
      this.#entitle(this.#form);
    } else {
      this.#list.refresh();
      this.#orphans();
    }
    this.#sheet.follow();
  }

  /** The window moved, which the small traces are of. */
  follow(): void {
    if (this.open) this.#form?.follow();
  }

  #moveTo(opener: () => HTMLElement): void {
    this.#sheet.shut(false);
    this.#opener = opener;
  }

  #kept(): Map<string, Record<string, unknown>> {
    const of = this.#host.recording();
    let kept = of && this.#yours.get(of);
    if (of && !kept) this.#yours.set(of, (kept = new Map()));
    return kept ?? new Map();
  }

  #adding(): void {
    this.#form?.leave();
    this.#form = null;
    this.#title.textContent = tr("Add a row");
    this.#back.hidden = true;
    this.el.setAttribute("aria-label", tr("Add a row"));
    this.#orphans();
    this.#body.replaceChildren(this.#list.el, this.#cited);
    this.#list.begin();
    if (this.open) this.#list.field.focus({ preventScroll: true });
  }

  /** The citations of analyses the tables lack, which adding their decoder resolves. */
  #orphans(): void {
    const { analyses, aliases } = this.#host.decoding();
    const ids = new Set(analyses?.analyses.map((a) => a.id));
    const lines = (aliases?.lines ?? []).filter(([c]) => !ids.has(c.split("/")[0]));
    this.#cited.hidden = lines.length === 0;
    this.#cited.replaceChildren(...(lines.length === 0 ? [] : [citedLines(lines)]));
  }

  #entitle({ id, title }: DecoderForm): void {
    const said = id === null ? tr("Add {name}", { name: title }) : title;
    if (this.#title.textContent !== said) this.#title.textContent = said;
    this.el.setAttribute("aria-label", id === null ? said : tr("{name}: its wires and settings", { name: title }));
  }

  #put(form: DecoderForm): void {
    this.#form = form;
    this.#back.hidden = form.id !== null;
    this.#entitle(form);
    this.#body.replaceChildren(form.el);
    this.el.scrollTop = 0;
    // Its small traces need their places.
    requestAnimationFrame(() => form.follow());
    if (this.open) form.first?.focus({ preventScroll: true });
  }
}
