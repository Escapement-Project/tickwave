// A file's name into an address beside another, and back: each address written out by hand, and
// what a server makes of it, the name again.

import { test } from "node:test";
import assert from "node:assert/strict";
import { beside, fileNameOf, isFileName } from "../src/names.ts";

const HAND = "https://example.org/captures/run%231.annotations.toml?v=2#top";

test("a name keeps every character of its own in the address beside another file", () => {
  for (const [name, part] of [
    ["rec.swd.jsonl", "rec.swd.jsonl"],
    ["run#2.swd.jsonl", "run%232.swd.jsonl"],
    ["why?.jsonl", "why%3F.jsonl"],
    ["50%.jsonl", "50%25.jsonl"],
    ["a%20b.jsonl", "a%2520b.jsonl"],
    ["%2e%2e", "%252e%252e"],
    ["c:d.jsonl", "c%3Ad.jsonl"],
    ["a b & c+d.jsonl", "a%20b%20%26%20c%2Bd.jsonl"],
    ["5 µs.jsonl", "5%20%C2%B5s.jsonl"],
  ]) {
    const url = beside(name, HAND);
    assert.equal(url.href, `https://example.org/captures/${part}`);
    assert.equal(fileNameOf(url), name);
  }
});

test("a name with a folder in it, or that is one, names no file beside another", () => {
  for (const name of ["", ".", "..", "../rec.jsonl", "sub/rec.jsonl", "sub\\rec.jsonl", "/rec.jsonl", "https://example.org/rec.jsonl"]) assert.equal(isFileName(name), false, name);
  for (const name of ["...", ".rec.jsonl", "run#2?.jsonl", "c:d.jsonl", "a..b"]) assert.equal(isFileName(name), true, name);
});

test("an address whose escapes don't decode names its file as it stands", () => {
  const of = (url: string) => fileNameOf(new URL(url));
  assert.equal(of("https://example.org/50%.tickwave"), "50%.tickwave");
  assert.equal(of("https://example.org/a/%E0%A4%A.tickwave"), "%E0%A4%A.tickwave");
  assert.equal(of("https://example.org/a/"), "");
});
