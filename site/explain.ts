// Why a recording didn't open, in plain words, by case. The native viewer says the cases it meets
// in the same words, both held to testdata/view/explain.json.

import { tr } from "../web/src/tr.ts";

/** A failed open, as far as its words need it. */
export type Failure =
  | { readonly case: "not-recording" | "unfinished" | "no-loader"; readonly name: string }
  | { readonly case: "unrepairable"; readonly name: string; readonly message: string }
  | { readonly case: "network"; readonly name: string; readonly host: string; readonly crossOrigin: boolean }
  | { readonly case: "http"; readonly url: string; readonly status: string | null }
  | { readonly case: "other"; readonly message: string };

/** What `e`, met in reading the recording at `src`, says of it. */
export function failureOf(e: unknown, src: string, name: string): Failure {
  const error = e instanceof Error ? e : new Error(String(e));
  const url = new URL(src, location.href);
  switch (error.name) {
    case "TickwaveNotRecording":
      return { case: "not-recording", name };
    case "TickwaveUnfinished":
      return { case: "unfinished", name };
    case "TickwaveNoLoader":
      return { case: "no-loader", name };
    case "TickwaveNetworkError":
      return { case: "network", name, host: url.host, crossOrigin: url.origin !== location.origin };
    case "TickwaveHttpError":
      return { case: "http", url: url.href, status: /HTTP (\d+)/.exec(error.message)?.[1] ?? null };
    default:
      return { case: "other", message: error.message };
  }
}

/** `f` in plain words. */
export function explanation(f: Failure): string {
  switch (f.case) {
    case "not-recording":
      return tr("{name} isn't a tickwave recording. The viewer reads .tickwave files, and converts a capture into one first.", { name: f.name });
    case "unfinished":
      return tr("{name} is a tickwave recording cut off before its end, or still being written.", { name: f.name });
    case "unrepairable":
      return tr("{name} is a tickwave recording cut off before its end, or still being written. It can't be repaired: {why}.", { name: f.name, why: f.message });
    case "no-loader":
      return tr("{name} doesn't end in .tickwave. The viewer reads .tickwave files: give the file's own address, or download it and open it from here.", { name: f.name });
    case "network":
      return f.crossOrigin
        ? tr("{host} didn't send the recording. Its server may not let other sites read its files: it has to answer with an Access-Control-Allow-Origin header (CORS). Or it may be out of reach.", { host: f.host })
        : tr("{name} didn't arrive: the server gave no answer.", { name: f.name });
    case "http":
      if (f.status === "404") return tr("There's no file at {url}: the server answered 404.", { url: f.url });
      return f.status === null ? tr("The server answered with an error for {url}.", { url: f.url }) : tr("The server answered {status} for {url}.", { status: f.status, url: f.url });
    case "other":
      return f.message;
  }
}
