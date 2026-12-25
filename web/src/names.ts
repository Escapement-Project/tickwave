// File names and addresses, one from the other. A sidecar names the files it includes, and `#`, `?`,
// `%` and `:` are characters of a name like any other.

/** Whether `name` is a file's name on its own, as a sidecar includes one: `annotations check`
 * refuses any other, and none is asked for. */
export function isFileName(name: string): boolean {
  return name !== "" && name !== "." && name !== ".." && !/[/\\]/.test(name);
}

/** The address of the file `name` beside the one at `base`. */
export function beside(name: string, base: string | URL): URL {
  return new URL(encodeURIComponent(name), base);
}

/** An address's path, or a part of it, as text: as it stands where its escapes don't decode, as a
 * bare `%` doesn't. */
export function unescaped(path: string): string {
  try {
    return decodeURIComponent(path);
  } catch {
    return path;
  }
}

/** The name of the file at `url`; "" where the address ends in a folder. */
export function fileNameOf(url: URL): string {
  return unescaped(url.pathname.split("/").pop() ?? "");
}
