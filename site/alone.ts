// A sidecar that goes into files of its own from the recording that has it inside.

/** A generator's file `text` without its notes that `gone` has, each by its generator and its id there. */
export function leaving(text: string, gone: ReadonlySet<string>): string {
  if (gone.size === 0) return text;
  const [first, ...lines] = text.split(/(?<=\n)/);
  const { source } = JSON.parse(first) as { source: string };
  const stays = (line: string) => {
    try {
      return !gone.has(`${source}/${(JSON.parse(line) as { id: string }).id}`);
    } catch {
      return true;
    }
  };
  return first + lines.filter(stays).join("");
}

/** `text`, a hand-written file, for the recording named `recording`: one kept in a recording that was
 * renamed since names it as it was. */
export function naming(text: string, recording: string): string {
  const head = text.search(/^\s*\[/m);
  const top = head < 0 ? text : text.slice(0, head);
  const named = top.replace(/^(\s*recording\s*=\s*)(?:"(?:[^"\\\n]|\\.)*"|'[^'\n]*')(?=\s*(?:#|$))/m, (_, key: string) => key + JSON.stringify(recording));
  return named + text.slice(top.length);
}
