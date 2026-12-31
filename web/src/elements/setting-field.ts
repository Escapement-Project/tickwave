// One control for a decoder's setting, by its type: a tick, a dropdown, a field, or a field a row.

import type { SettingInfo } from "../decode/protocol.ts";
import { el } from "./dom.ts";
import { tr, trIn } from "../tr.ts";

/** What a setting's control says and does. */
export interface SettingAt {
  /** Its element's id, and the key that finds its first control again. */
  readonly id: string;
  readonly key: string;
  /** What it shows: what the reader gave, else its value. */
  readonly value: unknown;
  readonly invalid: boolean;
  /** Marks a control by its key. */
  keyed<E extends HTMLElement>(e: E, key: string): E;
  /** What it holds now, not yet to be taken: text as it is typed. */
  hold(value: unknown): void;
  /** What it holds is to be taken. */
  take(): void;
  /** Held, with a row less: drawn again, the focus on control `key`. */
  less(value: readonly string[], key: string): void;
}

/** What setting `s` is at, as its control takes it: a flag, or the text of the rest. */
export const settingText = (s: SettingInfo): unknown => (s.type === "flag" ? Boolean(s.value) : s.type === "list" ? (Array.isArray(s.text) ? s.text.map(String) : []) : String(s.text ?? s.value ?? ""));

/** A setting's value or default as a form says it: a flag on or off, a list's rows by commas. */
export function settingWords(v: unknown): string {
  if (typeof v === "boolean") return v ? trIn("a setting", "on") : trIn("a setting", "off");
  if (Array.isArray(v)) return v.length === 0 ? tr("none") : v.map(String).join(", ");
  return v === null || v === undefined ? "" : String(v);
}

/** What a control takes for the value `words` says of setting `s`. */
export const settingFrom = (s: SettingInfo, words: string): unknown => (s.type === "flag" ? words === "on" : s.type === "list" ? (words === "none" ? [] : words.split(", ")) : words);

export function settingField(s: SettingInfo, at: SettingAt): HTMLElement {
  const named = s.label ?? s.name;
  const widest = Math.max(4, ...(s.bounds ?? []).map((b) => b.length)) + 1;
  const typed = (value: string, size: number, label: string, hold: (v: string) => void, key = at.key) => {
    const input = at.keyed(el("input", null), key);
    Object.assign(input, { type: "text", id: at.id, size, spellcheck: false, autocomplete: "off", value });
    input.setAttribute("aria-label", label);
    input.setAttribute("aria-invalid", String(at.invalid));
    input.addEventListener("input", () => hold(input.value));
    input.addEventListener("blur", () => at.take());
    input.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" || e.isComposing) return;
      e.preventDefault();
      at.take();
    });
    return input;
  };
  switch (s.type) {
    case "flag": {
      const box = at.keyed(el("input", null), at.key);
      Object.assign(box, { type: "checkbox", id: at.id, checked: at.value });
      box.addEventListener("change", () => {
        at.hold(box.checked);
        at.take();
      });
      return box;
    }
    case "choice": {
      const select = at.keyed(el("select", null), at.key);
      select.id = at.id;
      select.append(...(s.names ?? []).map((n) => new Option(n, n)));
      select.value = String(at.value);
      select.addEventListener("change", () => {
        at.hold(select.value);
        at.take();
      });
      return select;
    }
    case "int":
    case "decimal":
    case "time":
      return typed(String(at.value), s.type === "time" ? 12 : widest, named, at.hold);
    case "list": {
      const rows = at.value as readonly string[];
      const entry = s.entries ?? "#";
      const box = el("div", "rows-of");
      // Each row, then one more to type a value into, while there is room.
      const n = rows.length + (rows.length < (s.atMost ?? Infinity) ? 1 : 0);
      for (let r = 0; r < n; r++) {
        const line = el("div", "typed");
        const hold = (v: string) => at.hold(Object.assign([...rows], { [r]: v }).filter((x, i) => i < rows.length || x.trim() !== ""));
        const input = typed(rows[r] ?? "", widest, `${named}: ${entry} ${r}`, hold, `${at.key} ${r}`);
        if (r > 0) input.removeAttribute("id");
        line.append(el("span", "quiet", `${entry} ${r}`), input);
        if (r >= rows.length) input.placeholder = tr("new");
        else {
          const remove = at.keyed(el("button", null, "×"), `${at.key} ${r} remove`);
          Object.assign(remove, { type: "button", title: tr("Remove this row") });
          remove.setAttribute("aria-label", tr("{name}: remove {entry} {number}", { name: named, entry, number: r }));
          remove.addEventListener("click", () => at.less(rows.filter((_, i) => i !== r), `${at.key} ${Math.max(0, r - 1)}`));
          line.append(remove);
        }
        box.append(line);
      }
      return box;
    }
    default:
      return el("span", "quiet", tr("not shown here"));
  }
}
