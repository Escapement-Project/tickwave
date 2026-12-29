// A failed open in plain words, from testdata/view/explain.json, which the native viewer's tests
// read too. Every row is the Open page's, those marked "only": "native" aside.

import { explanation, type Failure } from "../../site/explain.ts";
import { runTable } from "./tables.ts";

/** A row's case, as the page's `explain` makes it of an error. */
function failure(a: Record<string, unknown>): Failure {
  switch (a.case) {
    case "not-recording":
    case "unfinished":
    case "no-loader":
      return { case: a.case, name: a.name as string };
    case "unrepairable":
      return { case: "unrepairable", name: a.name as string, message: a.message as string };
    case "network":
      return { case: "network", name: a.name as string, host: a.host as string, crossOrigin: a.cross_origin as boolean };
    case "http":
      return { case: "http", url: a.url as string, status: a.status as string | null };
    case "other":
      return { case: "other", message: a.message as string };
    default:
      throw new Error(`no case ${String(a.case)}`);
  }
}

runTable("explain", {
  explain: (a) => explanation(failure(a)),
});
