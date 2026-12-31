// The Open page's Undo. One step is what one press of the reader's changed, of the sidecar's file and of
// the page's other parts: the persistence views, the rows, and a capture's setup. A part tells that it
// changes, and once the press is over it's held against how it was. steps.ts keeps the steps.

import type { RowsStand, Sight } from "../web/src/elements/corner.ts";
import type { Kept } from "../web/src/elements/laying.ts";
import { fileSaid, laidSaid, rowsSaid, setupSaid, type Filed, type SetupStand } from "./changes.ts";
import type { Editor, Made } from "./editor.ts";
import { Presses } from "./presses.ts";
import { Steps, without, withIt, type Changed, type Said, type Step } from "./steps.ts";

/** What each part besides the file is, for a step. */
interface Parts {
  readonly laid: readonly Kept[];
  readonly setup: SetupStand;
  readonly rows: RowsStand;
}
export type PartName = keyof Parts;
const PARTS = ["laid", "setup", "rows"] as const satisfies readonly PartName[];

export interface UndoHost {
  /** The editor of the recording shown; null where it takes no notes. */
  editor(): Editor | null;
  /** How the rows and the setup are, null for what isn't there, and as they were. */
  rows(): RowsStand | null;
  setup(): SetupStand | null;
  arrange(to: RowsStand): void;
  setUp(to: SetupStand): void;
  /** Resolves once the view shows the file's notes as they are. */
  landed(): Promise<void>;
  /** How far a capture's channel lies from its own ticks. */
  movedBy(channel: string): number;
  /** What a channel and a decoder are called. */
  channel(name: string): string;
  decoder(table: Filed["tables"][number]): string;
  see(what: Sight): void;
  /** Says what was taken away, with an Undo beside it; with null, no more. */
  took(said: { readonly text: string; undo(): void } | null): void;
  refused(why: string): void;
  /** What can be undone, or made again, is another. */
  changed(): void;
}

export class Undo {
  readonly #host: UndoHost;
  readonly #steps = new Steps();
  readonly #presses = new Presses(() => this.#soon());
  /** Each part as it was last, as JSON; and by the press of the change it's in, those that change. */
  readonly #last = new Map<PartName, string>();
  readonly #due = new Map<PartName, number>();
  /** The one change that all of it is now, and what that is. */
  #whole: { readonly press: number; readonly said: Said } | null = null;
  #timer = 0;
  /** How often the reader changed the rows. */
  #arranged = 0;
  #goesOn = false;

  constructor(host: UndoHost) {
    this.#host = host;
  }

  /** What undo takes back, and redo makes again, in words; null for nothing. */
  get back(): string | null {
    return this.#steps.back?.said.says ?? null;
  }

  get forth(): string | null {
    return this.#steps.forth?.said.says ?? null;
  }

  /** What opens next is what is open, made again: its steps stay. */
  goesOn(): void {
    this.#goesOn = true;
  }

  /** Something else is open. */
  forget(): void {
    if (!this.#goesOn) this.#steps.forget();
    this.#goesOn = false;
    this.#last.clear();
    this.#due.clear();
    this.#whole = null;
    clearTimeout(this.#timer);
    this.#timer = 0;
  }

  /** Part `name` is as it opened. */
  begins(name: PartName): void {
    this.#due.delete(name);
    this.#remember(name);
  }

  /** The reader changes part `name`: the rows once this returns, any other by now. */
  changes(name: PartName): void {
    const press = this.#press;
    if (this.#due.has(name) && this.#due.get(name) !== press) this.#flush();
    if (name === "rows") this.#arranged++;
    if (name === "rows" && !this.#due.has(name)) this.#remember(name);
    if (!this.#due.has(name)) this.#due.set(name, press);
    this.#soon();
  }

  /** The reader has changed part `name`, and is done with that: a field, which the press that left it
   * goes on from. */
  changed(name: PartName): void {
    this.changes(name);
    this.#flush();
  }

  /** The reader asks for a change of the file. */
  asked(): Made {
    const [press, whole] = [this.#press, this.#whole];
    return (was, is, says) => {
      const out = [was.gone, is.gone].map((gone) => JSON.stringify(gone.map(({ id }) => id)));
      const said = whole?.said ?? says ?? fileSaid(was, is, this.#host.decoder);
      this.#note(press, said, { ...(was.text !== is.text && { file: [was.text, is.text] }), ...(out[0] !== out[1] && { parts: { gone: [out[0], out[1]] } }) });
    };
  }

  rewritten(was: string, is: string): void {
    this.#steps.rewritten(was, is);
  }

  /** All that `what` changes is one step, `said`. */
  async as(said: Said, what: () => Promise<void>): Promise<void> {
    this.#flush();
    const whole = { press: this.#presses.next(), said };
    this.#whole = whole;
    try {
      await what();
      this.#flush();
    } finally {
      if (this.#whole === whole) this.#whole = null;
    }
  }

  /** Takes the last step back, or with `forth` makes the one last taken back again. */
  async turn(forth = false): Promise<void> {
    this.#host.took(null);
    const turn = () => this.#turn(forth);
    await (this.#host.editor()?.inTurn(turn) ?? turn());
  }

  async #turn(forth: boolean): Promise<void> {
    this.#flush();
    const step = forth ? this.#steps.forth : this.#steps.back;
    if (!step) return;
    this.#steps.turn(forth);
    const [to, from] = forth ? ([1, 0] as const) : ([0, 1] as const);
    const [host, arranged, rows] = [this.#host, this.#arranged, step.file && this.#host.rows()];
    this.#put(step, to, from);
    try {
      if (step.file || step.parts.gone) await this.#putFile(step, to);
    } catch (e) {
      this.#put(step, from, to);
      if ((forth ? this.#steps.back : this.#steps.forth) === step) this.#steps.turn(!forth);
      host.refused(`That can't be ${forth ? "made again" : "undone"}: ${e instanceof Error ? e.message : e}`);
      host.changed();
      return;
    }
    if (step.file) await host.landed();
    // The file's stored view may be another than it was, which the rows then follow.
    if (this.#arranged === arranged) this.#putRows(step.parts.rows ? JSON.parse(step.parts.rows[to]) : rows);
    host.changed();
    const at = forth ? step.said.forth : step.said.back;
    if (at) host.see(at);
  }

  async #putFile({ file, parts: { gone } }: Step, to: 0 | 1): Promise<void> {
    const text = file && ((now: string) => (to === 0 ? without : withIt)(file, now));
    await this.#host.editor()!.putBack(text, gone ? JSON.parse(gone[to]) : null);
  }

  /** The parts that the page has at once, but the rows. */
  #put({ parts: { laid, setup } }: Step, to: 0 | 1, from: 0 | 1): void {
    if (laid) this.#host.editor()?.views.putBack(JSON.parse(laid[to]), JSON.parse(laid[from]));
    if (setup) this.#host.setUp(JSON.parse(setup[to]));
    for (const name of ["laid", "setup"] as const) this.begins(name);
  }

  #putRows(to: RowsStand | null): void {
    if (!to || JSON.stringify(to) === JSON.stringify(this.#host.rows())) return;
    this.#host.arrange(to);
    this.begins("rows");
  }

  get #press(): number {
    return this.#whole?.press ?? this.#presses.now;
  }

  #now(name: PartName): Parts[PartName] | null {
    if (name === "laid") return this.#host.editor()?.views.kept() ?? null;
    return name === "rows" ? this.#host.rows() : this.#host.setup();
  }

  #remember(name: PartName): void {
    const now = this.#now(name);
    if (now) this.#last.set(name, JSON.stringify(now));
  }

  #soon(): void {
    if (this.#due.size > 0 && !this.#presses.down) this.#timer ||= window.setTimeout(() => this.#flush(), 0);
  }

  /** Notes what the parts that change went through. One that isn't known yet stays in its press's. */
  #flush(): void {
    clearTimeout(this.#timer);
    this.#timer = 0;
    for (const name of PARTS) {
      const press = this.#due.get(name);
      const now = press === undefined ? null : this.#now(name);
      if (press === undefined || now === null) continue;
      this.#due.delete(name);
      const [was, is] = [this.#last.get(name), JSON.stringify(now)];
      this.#last.set(name, is);
      if (was === undefined || was === is) continue;
      const said = this.#said(name, was, is);
      if (said) this.#note(press, this.#whole?.said ?? said, { parts: { [name]: [was, is] } });
    }
  }

  /** What part `name` went through, from `was` to `is` as JSON. */
  #said(name: PartName, was: string, is: string): Said | null {
    const [a, b] = [JSON.parse(was), JSON.parse(is)];
    if (name === "laid") return laidSaid(a, b);
    if (name === "setup") return setupSaid(a, b, this.#host);
    const of = (this.#host.editor()?.tables() ?? []) as Filed["tables"];
    const decoder = (id: string) => {
      const table = of.find((t) => t.id === id);
      return table ? this.#host.decoder(table) : id;
    };
    return rowsSaid(a, b, { channel: this.#host.channel, decoder });
  }

  #note(press: number, said: Said, changed: Changed): void {
    this.#steps.note(press, said, changed);
    const { back } = this.#steps;
    this.#host.took(back?.press === press && back.said.away !== null ? { text: back.said.away, undo: () => void this.turn() } : null);
    this.#host.changed();
  }
}
