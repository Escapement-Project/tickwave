// What a set of files opens as, from testdata/view/files.json, which the native viewer's tests read
// too. The rule gives files by their places in the set; the table names them.

import { added, besideCapture, capture, taken, type Added, type Taken } from "../../site/files.ts";
import { runTable } from "./tables.ts";

/** `t` with each place given as the name there. */
function named(t: Taken, names: readonly string[]): unknown {
  const n = (i: number | null) => (i === null ? null : names[i]);
  switch (t.take) {
    case "unzip":
      return { take: t.take, zips: t.zips.map(n), rest: t.rest.map(n) };
    case "open":
      return { take: t.take, recording: n(t.recording), sidecar: t.sidecar.map(n) };
    case "pick":
      return { take: t.take, members: t.members.map((m) => ({ recording: n(m.recording), hand: n(m.hand) })), jsonl: t.jsonl.map(n) };
    default:
      return t;
  }
}

/** `a` with each place given as the name there. */
function addedNamed(a: Added, names: readonly string[]): unknown {
  const n = (i: number) => names[i];
  switch (a.add) {
    case "unzip":
      return { add: a.add, zips: a.zips.map(n), rest: a.rest.map(n) };
    case "join": {
      const c = a.capture;
      return {
        add: a.add,
        recordings: a.recordings.map((r) => ({ recording: n(r.recording), sidecar: r.sidecar.map(n) })),
        capture: c === null || "refuse" in c ? c : { ...c, files: c.files.map(n) },
      };
    }
    default:
      return a;
  }
}

runTable("files", {
  taken: (a) => named(taken(a.names), a.names),
  order: (a) => {
    const t = taken(a.names);
    if (t.take !== "pick") throw new Error(`${a.names.join(", ")} make no list`);
    return t.members.map((m) => a.names[m.recording]);
  },
  capture: (a) => {
    const c = capture(a.names, a.folder);
    return "refuse" in c ? c : { ...c, files: c.files.map((i) => a.names[i]) };
  },
  beside: (a) => besideCapture(a.names),
  added: (a) => addedNamed(added(a.names, a.folder), a.names),
});
