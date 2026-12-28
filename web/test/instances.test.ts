// Each open recording has an instance of the decoder's module of its own, and one budget shares out
// what they keep.

import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";
import { MemoryBytes } from "../src/wasm/bytes.ts";
import { Budget, levelOf, type Module, type Tenant } from "../src/wasm/instances.ts";
import { Opened } from "../src/wasm/opened.ts";
import { wasm } from "../scripts/node-wasm.ts";
import { periodsOf } from "./sorted-periods.ts";

const at = (p: string) => new URL(`../${p}`, import.meta.url);
const ONE = new Uint8Array(readFileSync(at("fixtures/identify-swd.4k.tickwave")));
const BUNDLE = at("fixtures/identify-swd.bundle.tickwave");
const NO_BUNDLE = !existsSync(BUNDLE) && "needs target/release/tickwave: scripts/generate.ts bundles with it";

type Method = "edges" | "readCycles" | "annotations";

/** A file whose reads wait until `go` while `hold` is set. */
class HeldBytes extends MemoryBytes {
  hold = false;
  readonly #held: (() => void)[] = [];
  go(): void {
    for (const on of this.#held.splice(0)) on();
  }
  /** Resolves once a read waits. */
  async waits(): Promise<void> {
    while (this.#held.length === 0) await new Promise((done) => setTimeout(done, 1));
  }
  override async read(from: number, to: number): Promise<Uint8Array> {
    if (this.hold) await new Promise<void>((resolve) => this.#held.push(resolve));
    return super.read(from, to);
  }
}

/** The module, with its instances and their answers counted. The next call of the method `trap` names
 * traps, and the next annotations are refused where `refused` says why. */
function counted() {
  const real = wasm();
  const made = { instances: 0, answers: { edges: 0, readCycles: 0, annotations: 0 }, trap: null as Method | null, refused: null as string | null };
  const module: Module = () => {
    made.instances++;
    const api = real();
    class Recording extends api.Recording {}
    for (const method of ["edges", "readCycles", "annotations"] as const) {
      const was = api.Recording.prototype[method] as (...a: unknown[]) => unknown;
      Object.defineProperty(Recording.prototype, method, {
        value(this: unknown, ...a: unknown[]) {
          if (made.trap !== method) {
            const got = was.apply(this, a);
            // Undefined asks for bytes it lacks.
            if (got !== undefined) made.answers[method]++;
            const why = method === "annotations" && got !== undefined ? made.refused : null;
            if (why !== null) made.refused = null;
            return why === null ? got : JSON.stringify({ refused: why });
          }
          made.trap = null;
          throw new WebAssembly.RuntimeError("unreachable");
        },
      });
    }
    return { ...api, Recording };
  };
  return { module, made };
}

test("a recording closed gives back its instance, and the next read has another with no request for it", async () => {
  const { module, made } = counted();
  const bytes = new MemoryBytes(ONE, "one");
  const r = await Opened.open(module, bytes);
  const before = await r.edges(0, 0, r.info.length);
  assert.ok(r.memory() > 0);
  r.close();
  assert.equal(r.memory(), 0);
  assert.equal(made.instances, 1);
  const reads = bytes.reads.length;
  // The first draw's overview is all in the footer.
  assert.ok(await r.overview(0, 0, r.info.length, Infinity));
  assert.equal(made.instances, 2);
  assert.equal(bytes.reads.length, reads);
  assert.deepEqual(await r.edges(0, 0, r.info.length), before);
});

test("what a closed recording held is let go of", async () => {
  setFlagsFromString("--expose-gc");
  const gc = runInNewContext("gc") as () => void;
  const real = wasm();
  const held: WeakRef<object>[] = [];
  const module: Module = () => {
    const api = real();
    held.push(new WeakRef(api.Recording));
    return api;
  };
  const r = await Opened.open(module, new MemoryBytes(ONE, "one"));
  await r.edges(0, 0, r.info.length);
  await periodsOf(r, 0, 0, r.info.length);
  r.close();
  // Each in a task of its own: a WeakRef made or read holds its object until the task ends.
  for (let i = 0; i < 10; i++) {
    await new Promise((done) => setTimeout(done, 5));
    gc();
  }
  await new Promise((done) => setTimeout(done, 5));
  assert.ok(held[0].deref() === undefined, "its instance is still held");
  assert.ok(r.info.length > 0);
});

test("a recording closed while a read is under way closes once it has its answer", async () => {
  const { module, made } = counted();
  const r = await Opened.open(module, new MemoryBytes(ONE, "one"), 2048);
  const read = r.edges(0, 0, r.info.length);
  r.close();
  assert.ok(r.memory() > 0);
  assert.ok((await read).ticks.length > 0);
  assert.equal(r.memory(), 0);
  assert.equal(made.instances, 1);
});

test("a trap ends the read it happens in, by name, and the next one reads; another recording goes on", async () => {
  const { module, made } = counted();
  const other = await Opened.open(module, new MemoryBytes(ONE, "other"));
  const r = await Opened.open(module, new MemoryBytes(ONE, "one"));
  const whole = await r.edges(0, 0, r.info.length);
  const held = other.memory();
  made.trap = "edges";
  await assert.rejects(r.edges(0, 0, r.info.length), { name: "TickwaveFault", message: "one: the decoder stopped on it (unreachable)" });
  assert.equal(r.memory(), 0);
  assert.equal(other.memory(), held);
  assert.equal(made.instances, 2);
  assert.deepEqual(await r.edges(0, 0, r.info.length), whole);
  assert.equal(made.instances, 3);
  assert.deepEqual(await other.edges(0, 0, other.info.length), whole);
  assert.equal(made.instances, 3);
});

test("what the module refuses is no trap: the recording keeps its instance", async () => {
  const { module, made } = counted();
  const r = await Opened.open(module, new MemoryBytes(ONE, "one"));
  assert.throws(() => r.resolveAnnotations("not JSON", [], [], null), (e: Error) => e.name !== "TickwaveFault");
  assert.ok(r.memory() > 0);
  assert.equal(made.instances, 1);
});

test("a count of periods whose instance a trap ended fails, rather than go on in another", async () => {
  const { module, made } = counted();
  const bytes = new HeldBytes(ONE, "one");
  const r = await Opened.open(module, bytes, 2048);
  bytes.hold = true;
  const counting = periodsOf(r, 0, 0, r.info.length);
  // Past the channel's table, whose read comes before anything is counted, to its blocks.
  await bytes.waits();
  bytes.go();
  await bytes.waits();
  made.trap = "edges";
  await assert.rejects(r.edges(1, 0, r.info.length), { name: "TickwaveFault" });
  bytes.hold = false;
  bytes.go();
  await assert.rejects(counting, { name: "TickwaveFault", message: "one: the decoder stopped on it (while it counted cycles)" });
  const whole = await periodsOf(await Opened.open(module, new MemoryBytes(ONE, "again")), 0, 0, r.info.length);
  assert.deepEqual(await periodsOf(r, 0, 0, r.info.length), whole);
});

test("annotations read before a recording closed are in the answers after it opens again", { skip: NO_BUNDLE }, async () => {
  const file = new Uint8Array(readFileSync(BUNDLE));
  const read = async (close: boolean) => {
    const r = await Opened.open(wasm(), new MemoryBytes(file, "bundle"));
    const first = (await r.annotations([0, 380_000_000]))!;
    assert.equal(first.complete, false);
    if (close) r.close();
    // A span no part meets.
    assert.deepEqual(await r.annotations([0, 0]), first);
    if (close) r.close();
    return (await r.annotations([388_000_000, 389_000_000]))!;
  };
  const kept = await read(false);
  assert.equal(kept.complete, true);
  assert.deepEqual(await read(true), kept);
});

test("an answer of annotations never lacks those a trap in another read lost", { skip: NO_BUNDLE }, async () => {
  const { module, made } = counted();
  const bytes = new HeldBytes(new Uint8Array(readFileSync(BUNDLE)), "bundle");
  const r = await Opened.open(module, bytes, 2048);
  assert.equal((await r.annotations([0, 380_000_000]))!.complete, false);
  bytes.hold = true;
  const second = r.annotations([388_000_000, 389_000_000]);
  await bytes.waits();
  made.trap = "edges";
  await assert.rejects(r.edges(0, 0, r.info.length), { name: "TickwaveFault" });
  bytes.hold = false;
  bytes.go();
  await assert.rejects(second, { name: "TickwaveFault", message: "bundle: the decoder stopped on it (while it read annotations)" });
  assert.equal((await r.annotations([388_000_000, 389_000_000]))!.complete, true);
});

test("a bundled sidecar is resolved once for its first read, and an edit of it only where the bundle's own holds", { skip: NO_BUNDLE }, async () => {
  const { module, made } = counted();
  const r = await Opened.open(module, new MemoryBytes(new Uint8Array(readFileSync(BUNDLE)), "bundle"));
  assert.ok((await r.annotations(null))!.complete);
  assert.equal(made.answers.annotations, 1);
  // An edit asks after the bundle's own first, and that once.
  const { text } = (await r.bundleHand())!;
  await r.textAnnotations(text);
  assert.equal(made.answers.annotations, 3);
  await r.textAnnotations(text);
  assert.equal(made.answers.annotations, 4);
  const other = await Opened.open(module, new MemoryBytes(new Uint8Array(readFileSync(BUNDLE)), "other"));
  made.refused = "the annotation bundle holds two files of one generator";
  await assert.rejects(other.textAnnotations(text), { message: "other: the annotation bundle holds two files of one generator" });
  assert.ok((await other.textAnnotations(text))!.complete);
});

test("the level: the most each may keep where they share a budget", () => {
  // One alone has it all, whatever it takes now.
  assert.equal(levelOf([10], 100), 100);
  assert.equal(levelOf([500], 100), 100);
  // While they fit, the largest may take what is left.
  assert.equal(levelOf([10, 20, 30], 100), 70);
  // Past that, the small one keeps what it has, and the others have even parts of the rest.
  assert.equal(levelOf([10, 200, 300], 100), 45);
  assert.equal(levelOf([50, 50, 50, 50], 100), 25);
  assert.equal(levelOf([], 100), 100);
});

/** Recordings of `sizes` MiB in a budget of `mib`, used in order, and what became of them. */
function tenants(mib: number, sizes: readonly number[], busy: readonly number[] = []) {
  const budget = new Budget(mib << 20);
  const all = sizes.map((size, i) => {
    const t = { size, kept: -1, busy: busy.includes(i), memory: () => t.size * 2 ** 20, keep: (b: number) => void (t.kept = b / 2 ** 20), sleep: () => void (t.size = 0) };
    return t satisfies Tenant;
  });
  for (const t of all) budget.used(t);
  return { budget, all, awake: () => all.flatMap((t, i) => (t.size > 0 ? [i] : [])) };
}

test("the budget puts to sleep the large recordings used longest ago, once they take twice its size", () => {
  assert.deepEqual(tenants(100, [90, 5, 90]).awake(), [0, 1, 2]);
  assert.deepEqual(tenants(100, [90, 5, 90, 90]).awake(), [1, 2, 3]);
  // One that a request is reading stays, and so does the one used last, however large.
  assert.deepEqual(tenants(100, [90, 5, 90, 90], [0]).awake(), [0, 1, 3]);
  assert.deepEqual(tenants(100, [5, 900]).awake(), [0, 1]);
  // A budget of nothing still has room for a page's few.
  assert.deepEqual(tenants(0, [30, 30, 30]).awake(), [0, 1, 2]);
});

test("the budget keeps no more than 64 awake, the last used", () => {
  const { awake } = tenants(192, Array.from({ length: 70 }, () => 1));
  assert.deepEqual(awake(), Array.from({ length: 64 }, (_, i) => i + 6));
});

test("the budget shares out anew as recordings come, go and its size changes", () => {
  const { budget, all } = tenants(100, [60, 80]);
  assert.deepEqual(all.map((t) => t.kept), [50, 50]);
  budget.resize(200 << 20);
  assert.deepEqual(all.map((t) => t.kept), [140, 140]);
  all[1].size = 0;
  budget.left(all[1]);
  assert.equal(all[0].kept, 200);
});
