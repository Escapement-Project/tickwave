// The browser tests' static server: web/ on three ports, one that honours Range (8124), one that
// ignores it and always sends the whole file (8125), and another site that serves as GitHub Pages
// does (8126): it honours Range, sends Access-Control-Allow-Origin: * and exposes no other header,
// and answers a preflight 405. It logs every request, a worker's included, so a test can see what
// was fetched: GET /__log?tag=X lists the requests whose URL holds X.
// A request URL with `after=N` makes every Range read past the Nth for its tag wait `stall`
// milliseconds, then fail with status `fail` or be answered; with `until=M`, only the reads up to
// the Mth, and none once GET /__up?tag=X has named its tag. With `by=decode`, only the decode
// worker's reads count, and only they wait or fail. With `half`, each of them is sent half its
// bytes at once, and no more; with `half=cut`, its connection then closes. GET
// /__refuse?tag=X&ranges=A-B,C-D has each of the decode worker's reads for the tag that takes a
// byte of a range named, from A to before B, answered 503, in place of those named before. With `then=PATH`, web/PATH takes a recording's place once
// GET /__replace?tag=X has named its tag, and each of the
// two has an ETag and a Last-Modified of its own. With `copies=N`, a tag's
// recordings come from N copies by turns, each with an ETag and a Last-Modified of its own. `fresh`
// lets the browser's cache keep the answers for ten minutes, and `fresh=N` for N seconds, after
// which it asks whether they still hold. With `leads`, a recording's address on 8124 leads to the
// same one on 8126. /named/<path>/<name> serves web/<path> under another name:
// a recording without a title of its own takes its file's name as one.
//
//   node e2e/server.ts

import { createServer } from "node:http";
import { fileURLToPath } from "node:url";
import send from "send";

const root = fileURLToPath(new URL("..", import.meta.url));
interface Entry {
  port: number;
  url: string;
  range: string | null;
  status: number;
  /** Whether the decode worker asked: a worker's requests name its script as their referrer. */
  decodes: boolean;
}
const log: Entry[] = [];
const rangeReads = new Map<string, number>();
const replaced = new Set<string>();
const up = new Set<string>();
const refused = new Map<string, number[][]>();
const turns = new Map<string, number>();

function serve(port: number, acceptRanges: boolean, cors = false): void {
  createServer((req, res) => {
    const url = new URL(req.url ?? "/", `http://127.0.0.1:${port}`);
    if (url.pathname === "/__log") {
      const tag = url.searchParams.get("tag") ?? "";
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify(log.filter((e) => e.url.includes(tag))));
      return;
    }
    if (url.pathname === "/__replace") {
      replaced.add(url.searchParams.get("tag") ?? "");
      res.end();
      return;
    }
    if (url.pathname === "/__up") {
      up.add(url.searchParams.get("tag") ?? "");
      res.end();
      return;
    }
    if (url.pathname === "/__refuse") {
      const ranges = url.searchParams.get("ranges") ?? "";
      refused.set(url.searchParams.get("tag") ?? "", ranges ? ranges.split(",").map((r) => r.split("-").map(Number)) : []);
      res.end();
      return;
    }
    if (!cors && url.searchParams.has("leads") && url.pathname.endsWith(".tickwave")) {
      res.writeHead(302, { location: `http://127.0.0.1:8126${req.url}` });
      res.end();
      return;
    }
    const entry: Entry = { port, url: req.url ?? "/", range: req.headers.range ?? null, status: 0, decodes: (req.headers.referer ?? "").includes("tickwave-decode-worker") };
    log.push(entry);
    res.on("finish", () => (entry.status = res.statusCode));
    const fresh = url.searchParams.get("fresh");
    res.setHeader("cache-control", fresh === null ? "no-store" : `max-age=${fresh || 600}`);
    if (cors) res.setHeader("access-control-allow-origin", "*");
    if (cors && req.method === "OPTIONS") {
      res.statusCode = 405;
      res.end();
      return;
    }
    const named = /^\/named(\/.+)\/[^/]+$/.exec(url.pathname);
    const path = decodeURIComponent(named ? named[1] : url.pathname);
    // The page that shows the recording has the same query.
    const then = path.endsWith(".tickwave") ? url.searchParams.get("then") : null;
    const second = then !== null && replaced.has(url.searchParams.get("tag") ?? "");
    if (then !== null) {
      res.setHeader("etag", second ? '"second"' : '"first"');
      res.setHeader("last-modified", second ? "Thu, 02 Jan 2025 00:00:00 GMT" : "Wed, 01 Jan 2025 00:00:00 GMT");
    }
    const copies = Number(url.searchParams.get("copies"));
    if (copies > 0 && path.endsWith(".tickwave")) {
      const tag = url.searchParams.get("tag") ?? "";
      const turn = turns.get(tag) ?? 0;
      turns.set(tag, turn + 1);
      res.setHeader("etag", `"copy-${turn % copies}"`);
      res.setHeader("last-modified", new Date(Date.UTC(2025, 0, 1, 0, 0, turn % copies)).toUTCString());
    }
    const answer = () =>
      send(req, second ? then : path, { root, acceptRanges, etag: false, lastModified: false, cacheControl: false })
        .on("error", (e: { status?: number }) => {
          res.statusCode = e.status ?? 500;
          res.end();
        })
        .pipe(res);
    const after = url.searchParams.get("after");
    const counted = url.searchParams.get("by") !== "decode" || entry.decodes;
    const asked = /^bytes=(\d+)-(\d+)$/.exec(req.headers.range ?? "");
    if (entry.decodes && asked && refused.get(url.searchParams.get("tag") ?? "")?.some(([from, to]) => Number(asked[1]) < to && Number(asked[2]) >= from)) {
      res.statusCode = 503;
      res.end();
      return;
    }
    if (after !== null && req.headers.range && counted) {
      const tag = url.searchParams.get("tag") ?? "";
      const n = (rangeReads.get(tag) ?? 0) + 1;
      rangeReads.set(tag, n);
      const until = url.searchParams.get("until");
      if (n > Number(after) && (until === null || n <= Number(until)) && !up.has(tag)) {
        const fail = url.searchParams.get("fail");
        if (url.searchParams.has("half")) {
          // `send` writes the head with the first piece of the body.
          const write = res.write.bind(res) as (piece: Buffer) => boolean;
          let sent = 0;
          res.write = ((piece: Buffer) => {
            const left = Math.max(0, Math.floor(Number(res.getHeader("content-length")) / 2) - sent);
            sent += piece.length;
            return left > 0 ? write(piece.subarray(0, left)) : true;
          }) as typeof res.write;
          res.end = (() => {
            if (url.searchParams.get("half") === "cut") res.socket?.end();
            return res;
          }) as typeof res.end;
          answer();
          return;
        }
        const failNow = () => {
          res.statusCode = Number(fail);
          res.end();
        };
        setTimeout(fail === null ? answer : failNow, Number(url.searchParams.get("stall") ?? 0));
        return;
      }
    }
    answer();
  }).listen(port, "127.0.0.1");
}

serve(8124, true);
serve(8125, false);
serve(8126, true, true);
console.log("serving web/ on 127.0.0.1:8124 (ranges), :8125 (no ranges) and :8126 (ranges, CORS)");
