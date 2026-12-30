// Reads of a recording made again until they land: what a list, a figure or a persistence view asks
// for is asked for once, so one failed answer would leave it as it was for good.

import { aborted, RETRY_MS } from "./source.ts";

/** Who wants the reads. */
export interface Insisting {
  /** A read failed, and is made again. */
  failed(e: Error): void;
  /** One that had failed so, saying `message`, landed or is wanted no more. */
  over(message: string): void;
  /** Whether they are still wanted, where no signal says so. */
  wanted(): boolean;
}

/** Whether `e` is a read that another try may answer: no answer, or one without the bytes. Not a
 * file changed on the server, nor one that can't be read as a recording. */
export function readFailed(e: unknown): e is Error {
  return e instanceof Error && (e.name === "TickwaveNetworkError" || e.name === "TickwaveHttpError");
}

/** What `read` gives, made again `RETRY_MS` after the server fails it, until it lands, `signal`
 * aborts or it isn't wanted. */
export async function insist<T>(read: () => Promise<T>, by: Insisting, signal?: AbortSignal): Promise<T> {
  const said = new Set<string>();
  try {
    for (;;) {
      try {
        return await read();
      } catch (e) {
        if (!readFailed(e)) throw e;
        if (!by.wanted()) throw aborted();
        if (!said.has(e.message)) by.failed(e);
        said.add(e.message);
      }
      await wait(signal);
      if (!by.wanted()) throw aborted();
    }
  } finally {
    for (const m of said) by.over(m);
  }
}

/** Resolves in `RETRY_MS`, and rejects once `signal` aborts. */
function wait(signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    const stop = () => {
      clearTimeout(timer);
      reject(aborted());
    };
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", stop);
      resolve();
    }, RETRY_MS);
    if (signal?.aborted) stop();
    else signal?.addEventListener("abort", stop, { once: true });
  });
}
