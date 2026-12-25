// The browser tests' hold on the decode worker: the page side of its protocol, from beside
// tickwave-decode-worker.js as tickwave.js will load it, with each recording bound by a name and
// every push kept.

import type { Analysis, Waiting } from "../src/annotations.ts";
import { Decoding, type BindOptions } from "../src/decode/client.ts";
import type { DecodePush } from "../src/decode/protocol.ts";

const bound = new Map<string, Decoding>();
const pushes: DecodePush[] = [];

const hold = {
  /** Binds the recording at `src`, relative to the page, by its URL or as a local File, with
   * the decoders of the modules at `modules`. */
  async bind(name: string, src: string, tables: Analysis[], aliases: Waiting[], options: BindOptions = {}, asFile = false, modules: string[] = []) {
    const url = new URL(src, location.href).href;
    const decoders = await Promise.all(modules.map(async (m) => new Uint8Array(await (await fetch(m)).arrayBuffer())));
    const target = asFile ? { file: new File([await (await fetch(url)).arrayBuffer()], "local.tickwave") } : { url };
    const d = await Decoding.bind(target, tables, aliases, (p) => pushes.push(p), { ...options, decoders });
    bound.set(name, d);
    return d.bound;
  },
  get(name: string): Decoding {
    const d = bound.get(name);
    if (!d) throw new Error(`${name} is not bound`);
    return d;
  },
  pushes,
};

export type Hold = typeof hold;
(window as unknown as { tickwaveDecode: Hold }).tickwaveDecode = hold;
