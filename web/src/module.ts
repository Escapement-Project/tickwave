// tickwave's own WASM modules, each fetched and compiled once.

/** How often a module is asked for before it is said not to load, and how long after one try the next
 * is, ms: it is the longest of the files a page takes, and the one most likely to be cut short. */
const TRIES = 3;
const AFTER_MS = 1000;

/** Of an answer that another try won't change. */
class Refused extends Error {}

async function compiled(url: URL, cache?: RequestCache): Promise<WebAssembly.Module> {
  const res = await fetch(url, { cache });
  const why = `a part of tickwave didn't load: ${url.href}: HTTP ${res.status}`;
  if (!res.ok) throw res.status < 500 ? new Refused(why) : new Error(why);
  const typed = res.headers.get("content-type")?.split(";")[0].trim() === "application/wasm";
  return typed ? WebAssembly.compileStreaming(res) : WebAssembly.compile(await res.arrayBuffer());
}

async function tried(url: URL): Promise<WebAssembly.Module> {
  for (let left = TRIES - 1; ; left--) {
    try {
      return await compiled(url, left < TRIES - 1 ? "reload" : undefined);
    } catch (e) {
      if (left === 0 || e instanceof Refused) throw e;
    }
    await new Promise((resolve) => setTimeout(resolve, AFTER_MS));
  }
}

/** What gives the module at `url`, which it compiles as it comes where the server gives it its type.
 * One that didn't load is asked for afresh the next time. */
export function moduleAt(url: URL): () => Promise<WebAssembly.Module> {
  let got: Promise<WebAssembly.Module> | null = null;
  return () =>
    (got ??= tried(url).catch((e: unknown) => {
      got = null;
      throw e;
    }));
}
