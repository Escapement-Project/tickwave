// A question the card asks in place of its buttons, before something is lost.

import { el } from "./dom.ts";

/** An answer: its words, and what it does. */
export interface Answer {
  readonly says: string;
  run(): void;
}

export const ASK_CSS = `
.ask { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }
.ask[hidden] { display: none; }
.ask p { flex: 1 0 100%; margin: 0; font-size: 13px; line-height: 18px; }
.ask button { height: 28px; min-height: 0; padding: 0 8px; }
.narrow .ask { margin-bottom: 10px; }
.narrow .ask button { height: 42px; padding: 0 14px; }
`;

export class Ask {
  readonly el = el("div", "ask");
  readonly #instead: HTMLElement;
  #no: Answer | null = null;

  /** Asks in the place of `instead`. */
  constructor(instead: HTMLElement) {
    this.#instead = instead;
    this.el.hidden = true;
    this.el.setAttribute("role", "group");
    this.el.addEventListener("keydown", (e) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      this.#answer(this.#no);
    });
  }

  get open(): boolean {
    return this.#no !== null;
  }

  /** The focus goes to `no`, which Escape is too. */
  ask(question: string, yes: Answer, no: Answer): void {
    this.#no = no;
    this.el.setAttribute("aria-label", question);
    const button = (a: Answer, key: string) => {
      const b = el("button", null, a.says);
      b.type = "button";
      b.dataset.key = key;
      b.addEventListener("click", () => this.#answer(a));
      return b;
    };
    const keep = button(no, "no");
    this.el.replaceChildren(el("p", null, question), button(yes, "yes"), keep);
    this.el.hidden = false;
    this.#instead.hidden = true;
    keep.focus({ preventScroll: true });
  }

  shut(): void {
    this.#no = null;
    this.el.hidden = true;
    this.#instead.hidden = false;
  }

  #answer(a: Answer | null): void {
    this.shut();
    a?.run();
  }
}
