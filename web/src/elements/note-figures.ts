// The figures a note states of its own (ANNOTATIONS.md, "Values"), as its form has them: a line for
// each, its name and what it is, and one more that is empty.

import { el } from "./dom.ts";
import { iconButton } from "./icons.ts";
import { tr } from "../tr.ts";

export const NOTE_FIGURES_CSS = `
.card .of-form .stated { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto; gap: 5px; }
.card .of-form .stated > div { display: contents; }
.card .of-form .stated input { height: 30px; font: 500 12.5px var(--font-figures, monospace); }
.card .of-form .stated .sq:disabled { visibility: hidden; }
.card .of-form .stated .wrong { grid-column: 1 / -1; }
.narrow .card .of-form .stated input { height: 40px; font-size: 16px; }
/* Under its line: the head's own stands after what is beside it. */
.narrow .card .of-form .stated .wrong { order: 0; }
`;

interface Line {
  readonly el: HTMLElement;
  readonly name: HTMLInputElement;
  readonly is: HTMLInputElement;
  readonly out: HTMLButtonElement;
  readonly wrong: HTMLElement;
}

/** How many lines there have been, for an id each. */
let figures = 0;
const empty = (l: Line) => l.name.value.trim() === "" && l.is.value.trim() === "";

export class NoteFigures {
  readonly el = el("div", "stated");
  readonly #changed: () => void;
  #lines: Line[] = [];

  constructor(values: Readonly<Record<string, string>>, changed: () => void) {
    this.#changed = changed;
    this.el.setAttribute("role", "group");
    this.el.setAttribute("aria-label", tr("Figures of its own"));
    for (const [name, is] of Object.entries(values)) this.#add(name, is);
    this.#ends();
  }

  /** What each is, by its name. */
  get values(): Readonly<Record<string, string>> {
    return Object.fromEntries(this.#given().map((l) => [l.name.value.trim(), l.is.value.trim()]));
  }

  /** Says a name that is there twice where it is again, and gives that field: the second would take
   * the first's place. */
  twice(): HTMLInputElement | null {
    const names = new Set<string>();
    for (const l of this.#given()) {
      const name = l.name.value.trim();
      if (names.has(name)) {
        this.#say(l, tr("{name} is there already", { name }), l.name);
        return l.name;
      }
      names.add(name);
    }
    return null;
  }

  /** Says each line of `why` that the sidecar's check has of a figure where that stands: gives the
   * others, and what to put right first. */
  refused(why: readonly string[]): { readonly rest: readonly string[]; readonly first: HTMLInputElement | null } {
    let first: HTMLInputElement | null = null;
    const rest = why.filter((says) => {
      const [, of] = /(?:^|: )values: (.*)$/.exec(says) ?? [];
      if (of === undefined) return true;
      for (const l of this.#given()) {
        const field = this.#about(l, of);
        if (!field) continue;
        this.#say(l, of, field);
        first ??= field;
        return false;
      }
      return true;
    });
    return { rest, first };
  }

  /** The field of `l` that `of` is about, as the check words that; null where it's another's. */
  #about(l: Line, of: string): HTMLInputElement | null {
    const [name, is] = [l.name.value.trim(), l.is.value.trim()];
    if (of.startsWith(`name ${JSON.stringify(name)} is `)) return l.name;
    return of.startsWith(`${name} = ${JSON.stringify(is)} `) ? l.is : null;
  }

  #given(): Line[] {
    return this.#lines.filter((l) => !empty(l));
  }

  #add(name: string, is: string): void {
    const field = (says: string, placeholder: string, value: string) => {
      const f = Object.assign(el("input", null), { value, placeholder, spellcheck: false, autocomplete: "off" });
      f.setAttribute("aria-label", says);
      f.addEventListener("input", () => {
        this.#say(line, "", null);
        this.#ends();
        this.#changed();
      });
      return f;
    };
    const line: Line = {
      el: el("div", null),
      name: field(tr("The figure's name"), tr("name"), name),
      is: field(tr("What it is"), "50 MHz", is),
      out: iconButton("close", tr("Take the figure out"), "unfigure", () => this.#take(line)),
      wrong: el("div", "wrong"),
    };
    line.name.title = tr("Lower-case letters, digits and _, starting with a letter");
    line.is.title = tr("A number, then a space and its unit where it has one");
    line.wrong.id = `note-figure-${++figures}`;
    for (const f of [line.name, line.is]) f.setAttribute("aria-describedby", line.wrong.id);
    line.el.append(line.name, line.is, line.out, line.wrong);
    this.#lines.push(line);
    this.el.append(line.el);
  }

  /** One empty line ends them, and has no figure to take out. */
  #ends(): void {
    if (this.#lines.slice(-2).filter(empty).length === 2) this.#lines.pop()!.el.remove();
    if (this.#lines.length === 0 || !empty(this.#lines.at(-1)!)) this.#add("", "");
    for (const [i, l] of this.#lines.entries()) l.out.disabled = i === this.#lines.length - 1;
  }

  #take(l: Line): void {
    const at = this.#lines.indexOf(l);
    this.#lines.splice(at, 1);
    l.el.remove();
    this.#ends();
    this.#lines[Math.min(at, this.#lines.length - 1)].name.focus();
    this.#changed();
  }

  #say(l: Line, why: string, field: HTMLInputElement | null): void {
    l.wrong.textContent = why;
    for (const f of [l.name, l.is]) f.setAttribute("aria-invalid", String(f === field));
  }
}
