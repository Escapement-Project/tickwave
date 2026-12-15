// What a set of files opens as, from testdata/view/files.json, which the native viewer's tests read
// too. The rule gives files by their places in the set; the table names them.

import { capture, taken, type Taken } from "../../site/files.ts";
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
});
