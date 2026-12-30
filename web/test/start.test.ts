// A worker whose script doesn't load, against stand-ins for the browser's.

import { test, mock } from "node:test";
import assert from "node:assert/strict";
import { StartedWorker } from "../src/wasm/start.ts";

class StandIn {
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onerror: ((e: unknown) => void) | null = null;
  readonly posted: unknown[] = [];
  ended = false;
  postMessage(m: unknown): void {
    this.posted.push(m);
  }
  terminate(): void {
    this.ended = true;
  }
  fails(message: string): void {
    this.onerror!({ message, preventDefault() {} });
  }
}

function started() {
  const made: StandIn[] = [];
  const heard: unknown[] = [];
  const w = new StartedWorker(() => (made.push(new StandIn()), made.at(-1) as unknown as Worker));
  w.onmessage = (e) => heard.push(e.data);
  w.onerror = (e) => heard.push(`error ${e.message}`);
  return { w, made, heard };
}

test("a worker whose script doesn't load is started again a second later, and hears all that was posted meanwhile", (t) => {
  mock.timers.enable({ apis: ["setTimeout"] });
  t.after(() => mock.timers.reset());
  const { w, made, heard } = started();
  w.postMessage("one");
  made[0].fails("");
  w.postMessage("two");
  mock.timers.tick(999);
  assert.equal(made.length, 1);
  mock.timers.tick(1);
  w.postMessage("three");
  assert.deepEqual(made.map((m) => [m.ended, m.posted]), [[true, ["one"]], [false, ["one", "two", "three"]]]);
  made[1].onmessage!({ data: "answer" });
  assert.deepEqual(heard, ["answer"]);
});

test("the third that doesn't load says so", (t) => {
  mock.timers.enable({ apis: ["setTimeout"] });
  t.after(() => mock.timers.reset());
  const { made, heard } = started();
  for (const why of ["a", "b", "c"]) {
    assert.deepEqual(heard, []);
    made.at(-1)!.fails(why);
    mock.timers.tick(5000);
  }
  assert.equal(made.length, 3);
  assert.deepEqual(heard, ["error c"]);
});

test("one that has answered isn't started again as it stops", (t) => {
  mock.timers.enable({ apis: ["setTimeout"] });
  t.after(() => mock.timers.reset());
  const { made, heard } = started();
  made[0].onmessage!({ data: "answer" });
  made[0].fails("out of memory");
  mock.timers.tick(5000);
  assert.equal(made.length, 1);
  assert.deepEqual(heard, ["answer", "error out of memory"]);
});

test("one ended between two tries stays ended", (t) => {
  mock.timers.enable({ apis: ["setTimeout"] });
  t.after(() => mock.timers.reset());
  const { w, made } = started();
  made[0].fails("");
  w.terminate();
  mock.timers.tick(5000);
  assert.equal(made.length, 1);
});
