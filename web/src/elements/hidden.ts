// Which channels, or which decoders, a view gives no row: those the recording's stored view leaves out,
// unless the reader brought them back, and those the reader hid. In the view alone, until it is saved.

export interface HiddenHost {
  /** Those that can have a row, by a channel's name or a decoder's id, and those the stored view leaves
   * out, in the recording's order. */
  all(): readonly string[];
  stored(): readonly string[];
  /** Others are about to be hidden. */
  changes(): void;
  /** Others are hidden from now on; `shown` came back last. */
  changed(shown: string | null): void;
}

export class Hidden {
  readonly #host: HiddenHost;
  #back: ReadonlySet<string> = new Set();
  #hid: ReadonlySet<string> = new Set();

  constructor(host: HiddenHost) {
    this.#host = host;
  }

  /** Another recording: as it says itself. */
  forget(): void {
    this.#back = this.#hid = new Set();
  }

  has(name: string): boolean {
    return this.#hid.has(name) || (!this.#back.has(name) && this.#host.stored().includes(name));
  }

  /** In the recording's order. */
  get names(): string[] {
    return this.#host.all().filter((name) => this.has(name));
  }

  /** As the stored view is to list them: those too that can have no row here. */
  get listed(): string[] {
    return [...this.#host.stored().filter((name) => !this.#back.has(name)), ...this.stand.hid];
  }

  /** Those that came back of the ones the stored view leaves out, which go under the others. */
  get back(): string[] {
    return this.#host.stored().filter((name) => !this.has(name));
  }

  get stand(): { readonly shown: readonly string[]; readonly hid: readonly string[] } {
    // The stored view can be another since, which has them so itself.
    const stored = this.#host.stored();
    return { shown: this.back.sort(), hid: [...this.#hid].filter((name) => !stored.includes(name)).sort() };
  }

  /** Taken as it is: the view is laid out by what sets the rest of its stand. */
  set stand({ shown, hid }) {
    [this.#back, this.#hid] = [new Set(shown), new Set(hid)];
  }

  /** These alone are hidden, whatever the stored view leaves out. Taken as `stand` is. */
  only(names: readonly string[]): void {
    const stored = this.#host.stored();
    this.stand = { shown: stored.filter((name) => !names.includes(name)), hid: names.filter((name) => !stored.includes(name)) };
  }

  show(...names: readonly string[]): void {
    this.#host.changes();
    const stored = this.#host.stored();
    this.#hid = new Set([...this.#hid].filter((name) => !names.includes(name)));
    this.#back = new Set([...this.#back, ...names.filter((name) => stored.includes(name))]);
    this.#host.changed(names.at(-1) ?? null);
  }

  hide(...names: readonly string[]): void {
    this.#host.changes();
    const stored = this.#host.stored();
    this.#back = new Set([...this.#back].filter((name) => !names.includes(name)));
    this.#hid = new Set([...this.#hid, ...names.filter((name) => !stored.includes(name))]);
    this.#host.changed(null);
  }
}
