// A sidecar that goes into files of its own from the recording that has it inside (site/alone.ts).

import { test } from "node:test";
import assert from "node:assert/strict";
import { leaving, naming } from "../../site/alone.ts";

const FIRST = '{"format": "tickwave-annotations/1", "source": "agent"}\n';

test("a generator's file goes without the notes left out, and otherwise as it was", () => {
  const text = `${FIRST}{"id": "a", "start": 1}\n\n{"id": "b", "start": 2}\nnot a note\n{"id": "c", "start": 3}`;
  assert.equal(leaving(text, new Set()), text);
  assert.equal(leaving(text, new Set(["swd/a", "agent/b", "c"])), text.replace('{"id": "b", "start": 2}\n', ""));
});

test("it names the recording as that is called now", () => {
  const rest = 'include = ["x.jsonl"]\n\n[[annotation]]\nid = "a"\nrecording = "not this"\n';
  const file = (line: string) => `# recording = "nor this"\nformat = "tickwave-annotations/1"\n${line}\n${rest}`;
  for (const was of ['recording = "old.tickwave"', "recording='old.tickwave' # as it came", String.raw`recording = "a \"b\".tickwave"`]) {
    const now = was.replace(/=\s*(?:'.*'|".*")/, (m) => `${/^=\s*/.exec(m)![0]}"new \\"1\\".tickwave"`);
    assert.equal(naming(file(was), 'new "1".tickwave'), file(now));
  }
  for (const odd of ['recording = """old.tickwave"""', ""]) assert.equal(naming(file(odd), "new.tickwave"), file(odd));
});
