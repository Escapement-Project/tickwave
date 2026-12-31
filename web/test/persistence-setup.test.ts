// The rules by which a reader sets up a persistence view, from testdata/view/persistence-setup.json,
// which present's tests read too, as the Open page asks for them of the module.

import { readFileSync } from "node:fs";
import { initSync } from "../../crates/convert-wasm/pkg/escapement_tickwave_convert_wasm.js";
import type { DeclaredPersistence, PersistenceAnchor } from "../src/annotations.ts";
import { Laid, renamed } from "../src/convert/persistences.ts";
import type { Usual } from "../src/decode/protocol.ts";
import { HOLDS_NOTHING, type Holds, type Stand } from "../src/elements/laying.ts";
import { runTable, type Row } from "./tables.ts";

const REPO = new URL("../..", import.meta.url).pathname;
initSync({ module: readFileSync(`${REPO}crates/convert-wasm/pkg/escapement_tickwave_convert_wasm_bg.wasm`) });
const HOLDS: Record<string, Partial<Holds>> = JSON.parse(readFileSync(`${REPO}testdata/view/persistence-setup.json`, "utf8")).holds;

/** An anchor as a sidecar's text gives it, and back. */
function anchor(text: string): PersistenceAnchor {
  if (text.startsWith("#")) return { by: "kind", kind: text.slice(1) };
  const edge = /^(.+):(rise|fall|edge)$/.exec(text);
  if (edge) return { by: "edge", channel: edge[1], edge: edge[2] === "edge" ? "either" : (edge[2] as "rise" | "fall") };
  const [analysis, kind] = text.split("/");
  return { by: "decoded", analysis, kind };
}
const text = (at: PersistenceAnchor) =>
  at.by === "kind" ? `#${at.kind}` : at.by === "edge" ? `${at.channel}:${at.edge === "either" ? "edge" : at.edge}` : `${at.analysis}/${at.kind}`;

const table = (t: object) => t as DeclaredPersistence;

/** The views of one of the table's recordings, those `filed` in its file. */
function views({ holds = "wires" }: { holds?: string }, filed: readonly object[] = []): Laid {
  const laid = new Laid();
  laid.ask({ holds: { ...HOLDS_NOTHING, ...HOLDS[holds] } });
  laid.ask({ read: filed.map(table) });
  return laid;
}

/** `t` as it is once `change` is made to it where it shows; null where that leaves it. */
function changed(a: Row["args"], change: (laid: Laid) => Stand): DeclaredPersistence | null {
  const laid = views(a, [a.table]);
  const was = laid.ask({ show: a.table.id }).views[0].table;
  const now = change(laid).views[0].table;
  return JSON.stringify(now) === JSON.stringify(was) ? null : now;
}

runTable("persistence-setup", {
  usual(a) {
    const laid = views({});
    const usual = laid.usual(a.spans, a.length);
    laid.ask({ lay: [{ by: "edge", channel: "A", edge: "rise" }, null] });
    const { home, reach } = laid.ask({ measured: usual }).views[0];
    return { ...usual, around: home, reach };
  },
  first: (a) => {
    const { first } = views(a).ask({ show: null });
    return first && text(first);
  },
  wires: (a) => views(a).ask({ show: null }).wires,
  kinds: (a) => views(a).ask({ show: null }).kinds.map(text),
  rows: (a) => views(a).rows(anchor(a.at)),
  every: (a) => views(a).every(anchor(a.at), a.whole),
  many: (a) => views(a).many(anchor(a.at), a.n),
  named: (a) => views(a, [a.table]).ask({ show: null }).views[0].name,
  besides: (a) => views(a, [a.table]).ask({ show: a.table.id }).besides,
  made(a) {
    // Each of the ids it may not have is another view's.
    const others = a.views.map((id: string) => ({ id, anchor: { by: "kind", kind: "other" }, around: [0, 1], traces: [{ channel: "TX" }] }));
    const laid = views(a, others);
    if (!laid.ask({ lay: [anchor(a.at), null] }).did) return null;
    return laid.ask({ measured: a.usual as Usual }).views.at(-1)!.table;
  },
  taken_at: (a) =>
    changed(a, (laid) => {
      laid.ask({ takeAt: anchor(a.at) });
      return laid.ask({ measured: a.usual as Usual });
    }),
  with_row: (a) => changed(a, (laid) => laid.ask({ withRow: a.channel })),
  without_row: (a) => changed(a, (laid) => laid.ask({ withoutRow: a.gone })),
  written(a) {
    const laid = views({}, a.kept);
    laid.ask({ resume: [a.kept, a.views].map((all) => all.map(table)) as [DeclaredPersistence[], DeclaredPersistence[]] });
    const hand = a.ids.map((id: string | null) => `[[persistence]]\n${id === null ? "" : `id = ${JSON.stringify(id)}\n`}`).join("");
    try {
      return laid.written(hand, { num: 1_000_000_000, den: 1 });
    } catch (e) {
      return { refused: (e as Error).message };
    }
  },
  renamed: (a) => renamed([a.table], new Map(Object.entries(a.channels as Record<string, string>)), a.decoders).tables[0] ?? null,
});
