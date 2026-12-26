// Decoders from WASM modules that a page gives, run by the browser in the decode worker beside
// tickwave-decode.wasm, which calls them through the globals set here and holds them to their
// contract. A module comes here checked and metered (`crates/external`): it imports nothing, so
// its code reaches only its own memory, and traps once a call has spent what one may.

interface Exports {
  readonly memory: WebAssembly.Memory;
  tickwave_room(length: number): number;
  tickwave_call(op: number, length: number): bigint;
}

interface Compiled {
  readonly module: WebAssembly.Module;
  /** The global that counts down what a call has left, and what each starts with. */
  readonly global: string;
  readonly fuel: bigint;
}

interface Instance {
  readonly exports: Exports;
  readonly left: WebAssembly.Global<"i64">;
  readonly fuel: bigint;
  /** The room it has given for what goes in, and how large that is. */
  room: number;
  size: number;
}

const modules = new Map<number, Compiled>();
const instances = new Map<number, Instance>();
let next = 1;

const globals = globalThis as Record<string, unknown>;

globals.tickwaveExternalCompile = (metered: Uint8Array<ArrayBuffer>, global: string, fuel: bigint): number => {
  modules.set(next, { module: new WebAssembly.Module(metered), global, fuel });
  return next++;
};

globals.tickwaveExternalStart = (module: number): number => {
  const { module: of, global, fuel } = modules.get(module)!;
  const exports = new WebAssembly.Instance(of).exports;
  const left = exports[global] as WebAssembly.Global<"i64">;
  instances.set(next, { exports: exports as unknown as Exports, left, fuel, room: 0, size: 0 });
  return next++;
};

globals.tickwaveExternalCall = (number: number, op: number, input: Uint8Array): Uint8Array | undefined => {
  const i = instances.get(number)!;
  i.left.value = i.fuel;
  try {
    if (i.size < input.length) {
      i.room = i.exports.tickwave_room(input.length) >>> 0;
      i.size = input.length;
    }
    new Uint8Array(i.exports.memory.buffer).set(input, i.room);
    const gave = i.exports.tickwave_call(op, input.length);
    return new Uint8Array(i.exports.memory.buffer, Number(gave & 0xffffffffn), Number(BigInt.asUintN(32, gave >> 32n)));
  } catch (e) {
    if (i.left.value < 0n) return undefined;
    throw e;
  }
};

globals.tickwaveExternalEnd = (number: number): void => void instances.delete(number);

globals.tickwaveExternalForget = (module: number): void => void modules.delete(module);
