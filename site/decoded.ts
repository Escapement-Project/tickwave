// What the recording's decoders found, in the file that Save and Send write: a decode record, as
// `tickwave decode --record` writes one, so that the file opens with its decoding done. It is written
// as the reader ticks it, so that what it adds to the file is known before the file is.

import type { FromWorker, ToWorker } from "../web/src/convert/protocol.ts";
import { formatBytes } from "../web/src/readouts.ts";
import { tr } from "../web/src/tr.ts";
import type { StartedWorker } from "../web/src/wasm/start.ts";
import { converter } from "./converter.ts";

export type Bundle = Extract<ToWorker, { op: "bundle" }>;

export interface DecodedHost {
  /** The file as Save or Send would write it now, without the record; null where it can't be. */
  now(): Promise<Bundle | null>;
  /** What there is to say of it has changed. */
  changed(): void;
}

export class DecodedToo {
  readonly #host: DecodedHost;
  /** Whether the file is to hold it. */
  #on = false;
  /** The bytes of the one that the recording on the page holds. */
  #held: number | null = null;
  /** The record written last. The next file takes it again where its decoders are the same. */
  #record: Uint8Array | null = null;
  #worker: StartedWorker | null = null;
  #making: Promise<void> | null = null;
  /** Which tick that is of: one taken back and set again starts anew. */
  #run: object | null = null;
  #total = 0;
  #done = 0;
  #why: string | null = null;

  constructor(host: DecodedHost) {
    this.#host = host;
  }

  /** Another recording is on the page, with one of `held` bytes, or none. */
  enter(held: number | null): void {
    this.#stop();
    [this.#on, this.#held, this.#record, this.#why] = [held !== null, held, null, null];
  }

  get on(): boolean {
    return this.#on;
  }

  /** The recording's own isn't as the reader wants it. */
  get differs(): boolean {
    return this.#on !== (this.#held !== null);
  }

  /** The recording on the page is the file written last. */
  saved(): void {
    this.#held = this.#on ? (this.#record?.length ?? this.#held) : null;
  }

  tick(): void {
    this.#on = !this.#on;
    this.#why = null;
    if (!this.#on) this.#stop();
    else if (!this.#record && this.#held === null) this.#making = this.#make();
    this.#host.changed();
  }

  /** What it adds to the file, how far it is, or why there is none; empty until that is known. */
  get says(): string {
    if (!this.#on) return "";
    if (this.#why !== null) return this.#why;
    if (this.#making) return this.#total > 0 ? tr("Decoding, {percent} %", { percent: Math.min(99, Math.floor((100 * this.#done) / this.#total)) }) : tr("Decoding");
    const bytes = this.#record?.length ?? this.#held;
    return bytes === null ? "" : tr("Adds {size}", { size: formatBytes(bytes) });
  }

  /** Whether `says` is why there is none. */
  get failed(): boolean {
    return this.#on && this.#why !== null;
  }

  /** Settles once what a tick set off is done. */
  async settled(): Promise<void> {
    await this.#making;
  }

  /** `message` with what the file is to hold. */
  asked(message: Bundle): Bundle {
    return this.#on ? { ...message, decoded: true, record: this.#record } : message;
  }

  /** Hears what the worker says of a file asked for so: whether that is of how far it is. */
  hears(m: FromWorker): boolean {
    if (m.op === "start") [this.#total, this.#done] = [m.total, 0];
    else if (m.op === "step") this.#done += m.n;
    else if (m.op === "bundled") this.#record = m.record ?? this.#record;
    return m.op === "start" || m.op === "step";
  }

  async #make(): Promise<void> {
    [this.#total, this.#done] = [0, 0];
    const failed = (why: string) => void (this.#why = tr("It can't be decoded: {why}", { why }));
    const mine = (this.#run = {});
    const message = await this.#host.now();
    if (this.#run !== mine) return;
    if (!message) failed(tr("its notes and decoders can't be read"));
    else
      await new Promise<void>((done) => {
        const hear = (m: FromWorker) => {
          if (this.hears(m)) this.#host.changed();
          else if (m.op === "bundled") done();
          else if (m.op === "failed") stopped(m.message);
        };
        const stopped = (why: string) => {
          failed(why);
          done();
        };
        this.#worker = converter("tickwave decode record", this.asked(message), hear, stopped);
        this.#stopped = done;
      });
    if (this.#run !== mine) return;
    this.#stop();
    this.#host.changed();
  }

  #stopped: () => void = () => {};

  #stop(): void {
    this.#worker?.terminate();
    this.#worker = this.#making = this.#run = null;
    this.#stopped();
  }
}
