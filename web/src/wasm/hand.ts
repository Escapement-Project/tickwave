// A sidecar's hand-written file. Its TOML is parsed here: the WASM resolver carries no TOML
// parser and takes the file as JSON.

import { parse } from "smol-toml";

/** The file's TOML as JSON, and the names it includes. `where` names the file in a syntax error. */
export function handJson(text: string, where: string): { json: string; include: string[] } {
  let parsed: { include?: unknown };
  let json: string;
  // A float's place in the JSON: a string no file holds, swapped for the float's text after.
  const tag = `float${Math.random().toString(36).slice(2)}:`;
  try {
    // A text over several lines reads the same whichever way its file ends a line, as the CLI's.
    parsed = parse(text.replaceAll("\r\n", "\n"), { integersAsBigInt: true });
    json = JSON.stringify(parsed, (key, value) => tomlNumber(key, value, tag)).replace(new RegExp(`"${tag}([^"]*)"`, "g"), "$1");
  } catch (e) {
    throw new Error(`${where}: ${e instanceof Error ? e.message : e}`);
  }
  const include = Array.isArray(parsed.include) ? parsed.include.filter((n): n is string => typeof n === "string") : [];
  return { json, include };
}

/**
 * Integers arrive as BigInt, so a TOML float stays apart from a whole number once in JSON. An
 * integer goes on as a number, refused where a double cannot hold it exactly. A float goes on as a
 * number with a decimal point or an exponent, which the resolver reads as a float, as the CLI's
 * does: a field that takes a number takes it, and one that takes a whole number refuses it. It
 * stands in the JSON as `tag` and its text, a string the caller swaps for the text. A non-finite
 * float goes on as null, as the CLI's.
 */
function tomlNumber(key: string, value: unknown, tag: string): unknown {
  if (typeof value === "bigint") {
    if (value > BigInt(Number.MAX_SAFE_INTEGER) || value < BigInt(Number.MIN_SAFE_INTEGER)) {
      throw new Error(`${key} = ${value}: a JavaScript number cannot hold it exactly`);
    }
    return Number(value);
  }
  if (typeof value === "number") {
    if (!Number.isFinite(value)) return null;
    const text = Object.is(value, -0) ? "-0.0" : String(value);
    return `${tag}${/[.e]/.test(text) ? text : `${text}.0`}`;
  }
  return value;
}
