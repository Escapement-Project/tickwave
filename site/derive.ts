// The Open page's form for a channel worked out from the capture's: a sensor's reading, power, or a
// difference (escapement-tickwave-import's `derive`, which says whether the figures make one).

import type { Derive } from "../web/src/convert/protocol.ts";

/** `d` with each channel it's worked out from by the name `of` gives it, and its own from `name`. */
export function renamed(d: Derive, name: string, of: (channel: string) => string): Derive {
  return d.rule === "sensor" ? { ...d, name, from: of(d.from) } : { ...d, name, from: [of(d.from[0]), of(d.from[1])] };
}

/** The channels `d` is worked out from. */
export const operands = (d: Derive): readonly string[] => (d.rule === "sensor" ? [d.from] : d.from);

/** `100mV` as `100 mV`. */
const spaced = (figure: string) => figure.trim().replace(/^([-+−]?[\d.]+)\s*/, "$1 ");

/** What `d` is worked out from, as its row says after its name. */
export function derivedAbout(d: Derive): string {
  switch (d.rule) {
    case "sensor":
      return `from ${d.from}: ${spaced(d.output)} is ${spaced(d.reading)}${d.zero ? `, 0 at ${spaced(d.zero)}` : ""}`;
    case "power":
      return `from ${d.from[0]} × ${d.from[1]}`;
    case "difference":
      return `from ${d.from[0]} − ${d.from[1]}`;
  }
}

/** An analog channel to work from: its row's key, the name typed for it, and whether it is a
 * sensor's reading added here, which only power takes. */
export interface Choice {
  readonly key: string;
  readonly name: string;
  readonly added: boolean;
}

/** The form in `box`, which `button` opens and shuts. `choices` are asked for as it opens. `add` is
 * handed what the form says and answers why it can't be added, or null once it is. */
export function deriveForm(box: HTMLElement, button: HTMLButtonElement, choices: () => readonly Choice[], add: (d: Derive) => Promise<string | null>): { shut(): void } {
  const get = <T extends HTMLElement>(name: string) => box.querySelector<T>(`[data-field="${name}"]`)!;
  const [what, a, b] = ["what", "a", "b"].map((n) => get<HTMLSelectElement>(n));
  const [output, reading, zero, name] = ["output", "reading", "zero", "name"].map((n) => get<HTMLInputElement>(n));
  const go = get<HTMLButtonElement>("add");
  const problem = get("problem");

  /** The fields the kind chosen takes, and their words. */
  function kind(): void {
    const rule = what.value as Derive["rule"];
    for (const el of box.querySelectorAll<HTMLElement>("[data-for]")) el.hidden = !el.dataset.for!.split(" ").includes(rule);
    get("a-label").textContent = { sensor: "From", power: "Voltage", difference: "From" }[rule];
    get("b-label").textContent = rule === "power" ? "Current" : "less";
    const had = [a.value, b.value];
    for (const s of [a, b]) s.replaceChildren(...choices().filter((c) => rule === "power" || !c.added).map((c) => new Option(c.name, c.key)));
    for (const [i, s] of [a, b].entries()) if ([...s.options].some((o) => o.value === had[i])) s.value = had[i];
    // Two channels to choose are two, where there are.
    if (rule !== "sensor" && a.value === b.value && b.options.length > 1) b.selectedIndex = b.options.length - 1 === a.selectedIndex ? 0 : b.options.length - 1;
    say(null);
  }

  function say(why: string | null): void {
    problem.textContent = why ?? "";
    problem.hidden = why === null;
  }

  function shut(): void {
    box.hidden = true;
    button.setAttribute("aria-expanded", "false");
  }

  async function submit(): Promise<void> {
    const its = { name: name.value.trim() };
    if (its.name === "") {
      say("Give it a name.");
      name.focus();
      return;
    }
    const rule = what.value as Derive["rule"];
    const d: Derive = rule === "sensor" ? { ...its, rule, from: a.value, output: output.value, reading: reading.value, zero: zero.value.trim() || null } : { ...its, rule, from: [a.value, b.value] };
    go.disabled = true;
    const why = await add(d);
    go.disabled = false;
    say(why);
    if (why !== null) return;
    for (const f of [output, reading, zero, name]) f.value = "";
    shut();
  }

  button.addEventListener("click", () => {
    if (!box.hidden) {
      shut();
      return;
    }
    kind();
    box.hidden = false;
    button.setAttribute("aria-expanded", "true");
    what.focus();
  });
  what.addEventListener("change", kind);
  go.addEventListener("click", () => void submit());
  // It sits in the capture's form, whose Enter saves.
  box.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && e.target instanceof HTMLInputElement) {
      e.preventDefault();
      void submit();
    } else if (e.key === "Escape") {
      shut();
      button.focus();
    }
  });
  return { shut };
}
