// Which notes are agents', and a sidecar's without some of them.

import { test } from "node:test";
import assert from "node:assert/strict";
import { agentsIn, indexAnnotations, isAgents, without, type Annotation } from "../src/annotations.ts";

const note = (id: string, source: string | null, ref: string | null = null): Annotation => ({
  id, source, ref, start: 5, end: null, channels: null, label: id, kind: null, text: null, measure: null, paint: null, values: null,
});

test("an agent's notes are in `agent` or in `agent-` and a name, and no other generator's are", () => {
  for (const source of ["agent", "agent-uart"]) assert.ok(isAgents(source), source);
  for (const source of [null, "swd", "agents", "agent_uart", "my-agent"]) assert.ok(!isAgents(source), `${source}`);
});

test("a sidecar without some of its notes keeps the rest in order, by id and by time, and counts the agents' left", () => {
  const all = indexAnnotations([note("mine", null, "swd/a"), note("agent/a", "agent"), note("agent-uart/b", "agent-uart"), note("swd/a", "swd")]);
  assert.deepEqual(agentsIn(all), { count: 2, more: false });
  assert.equal(without(all, new Set()), all);
  const left = without(all, new Set(["agent/a"]));
  assert.deepEqual(left.list.map((a) => a.id), ["mine", "agent-uart/b", "swd/a"]);
  assert.deepEqual([left.byTime.length, left.byId.has("agent/a"), left.named.has("swd/a")], [3, false, true]);
  assert.deepEqual(agentsIn(left), { count: 1, more: false });
});
