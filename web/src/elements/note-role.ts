// Who drives a wire, where none of the roles there are does: on a note's form, one more by its name and
// how its stretch is drawn. It goes into the file with the note.

import { newLooks, roleName, type NewLook } from "../new-role.ts";
import type { Look, Role } from "../roles.ts";
import { el } from "./dom.ts";
import { icon } from "./icons.ts";
import { of, tr } from "../tr.ts";

export const NOTE_ROLE_CSS = `
.card .of-form .new-role { display: grid; gap: 8px; margin-top: 2px; }
.card .of-form .new-role[hidden] { display: none; }
.card .of-form .new-role > input { height: 30px; font-size: 13px; }
.card .of-form .chip.look { height: 28px; padding: 0 5px; border-radius: 8px; }
/* The trace keeps the ground it is read on. */
.card .of-form .chip.look:has(input:checked) { background: var(--raised, Canvas); box-shadow: 0 0 0 1px var(--ink, CanvasText); }
.narrow .card .of-form .chip.look { padding: 0 5px; }
.narrow .card .of-form .new-role > input { height: 40px; font-size: 16px; }
.narrow .card .of-form .new-role .wrong { order: 0; }
`;

export interface NoteRoleHost {
  /** The roles there are. */
  roles(): readonly Role[];
  /** How `role` draws on the page as it is. */
  look(role: Role): { readonly look: Look; readonly line: number } | null;
}

const SVG = "http://www.w3.org/2000/svg";

/** A short stretch of a trace in `look`, `line` the trace's weight in CSS pixels. */
function stretch(look: Look, line: number): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  for (const [k, v] of Object.entries({ width: 54, height: 16, "aria-hidden": true })) svg.setAttribute(k, String(v));
  const path = document.createElementNS(SVG, "path");
  const width = line + look.weight;
  const drawn = { d: "M0 12.5H24V3.5H54", fill: "none", stroke: look.colour, "stroke-width": width, ...(look.dash && { "stroke-dasharray": look.dash.map((d) => d * width).join(" ") }) };
  for (const [k, v] of Object.entries(drawn)) path.setAttribute(k, String(v));
  svg.append(path);
  return svg;
}

export class NoteRole {
  /** What adds one, the last of those to choose from. */
  readonly chip = el("button", "chip");
  readonly el = el("div", "new-role");
  readonly #roles: readonly Role[];
  readonly #looks: readonly NewLook[];
  readonly #label = el("input", null);
  readonly #wrong = el("div", "wrong");
  #look = 0;

  constructor(host: NoteRoleHost, pressed: () => void, changed: () => void) {
    this.#roles = host.roles();
    this.#looks = newLooks(this.#roles);
    const { chip } = this;
    Object.assign(chip, { type: "button", title: tr("Add one, by a name and a look") });
    chip.dataset.key = "new-role";
    chip.append(icon("plus"), tr("name one"));
    chip.addEventListener("click", pressed);
    this.el.id = "note-new-role";
    chip.setAttribute("aria-controls", this.el.id);
    // As long as a label can be, however many bytes its letters take.
    Object.assign(this.#label, { autocomplete: "off", placeholder: tr("who, such as bootloader"), maxLength: 60 });
    this.#label.setAttribute("aria-label", tr("Who it is"));
    this.#wrong.id = "note-new-role-wrong";
    this.#label.setAttribute("aria-describedby", this.#wrong.id);
    this.#label.addEventListener("input", () => {
      this.#say("");
      changed();
    });
    const looks = el("div", "chips");
    looks.setAttribute("role", "radiogroup");
    looks.setAttribute("aria-label", tr("How it is drawn"));
    for (const [i, { called, colour, dash }] of this.#looks.entries()) {
      const box = Object.assign(el("input", null), { type: "radio", name: "note-new-role-look", checked: i === 0 });
      box.addEventListener("change", () => {
        this.#look = i;
        changed();
      });
      const says = dash ? tr("{colour}, dashed {pattern}", { colour: of(called), pattern: dash.join(" ") }) : tr("{colour}, solid", { colour: of(called) });
      box.setAttribute("aria-label", says);
      const c = el("label", "chip look");
      c.title = says;
      const drawn = host.look({ name: "", label: "", colour, weight: 0, dash })!;
      c.append(box, stretch(drawn.look, drawn.line));
      looks.append(c);
    }
    this.el.append(this.#label, this.#wrong, looks);
    this.on = false;
  }

  get on(): boolean {
    return !this.el.hidden;
  }

  set on(is: boolean) {
    this.el.hidden = !is;
    for (const state of ["aria-pressed", "aria-expanded"]) this.chip.setAttribute(state, String(is));
  }

  focus(): void {
    this.#label.focus();
  }

  /** It as the reader has it so far; null where they add none. */
  get role(): Role | null {
    if (!this.on) return null;
    const { colour, dash } = this.#looks[this.#look];
    const label = this.#label.value.trim();
    return { name: roleName(label, new Set(this.#roles.map((r) => r.name))), label, colour, weight: 0, dash };
  }

  /** Says why it can't be added as it is, and gives the field that is about; null where it can. */
  unready(): HTMLInputElement | null {
    const label = this.role?.label;
    if (label === undefined) return null;
    const there = this.#roles.find((r) => r.label.toLowerCase() === label.toLowerCase());
    if (label !== "" && !there) return null;
    this.#say(there ? tr("{name} is there already", { name: there.label }) : tr("Say who it is"));
    return this.#label;
  }

  #say(why: string): void {
    this.#wrong.textContent = why;
    this.#label.setAttribute("aria-invalid", String(why !== ""));
  }
}
