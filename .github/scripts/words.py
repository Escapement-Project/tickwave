#!/usr/bin/env python3
"""The viewers' texts, for a language to have words for: those that `tr!` and its like say in Rust and `tr`
and its like in TypeScript (crates/words, web/src/tr.ts), and the words of the markup that `trMarkup` reads.

usage: words.py list      a language's file with no words in it yet, on standard output
       words.py marked    one that has each text in ⟦brackets⟧: whatever a viewer then shows without them
                          can't be translated
       words.py unsaid [PATH...]  literals that look like a text and aren't said through any of those, to
                          read through: some are names, errors for a program or markup
Fails where one text is given with parts of two names, or one sense has two texts.
"""
import html.parser
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST = ["crates/view/src", "crates/present/src", "crates/egui/src", "crates/desktop/src", "crates/viewer/src", "crates/import/src", "crates/decode-wasm/src"]
TS = ["web/src", "site"]
MARKUP = ["site/pages/open.html"]
SAID = ("title", "aria-label", "aria-roledescription", "placeholder")

TOKEN = re.compile(
    r"""(?P<comment>//[^\n]*|/\*.*?\*/)
      |r(?P<hash>\#*)"(?P<raw>.*?)"(?P=hash)
      |(?P<char>'(?:[^'\\\n]|\\u\{\w+\}|\\x\w\w|\\.)')
      |"(?P<text>(?:[^"\\]|\\.)*)\"""",
    re.S | re.X,
)
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0"}
CALL = re.compile(r"\b(tr|tr_in|tr_n|tr_mark|tr_parts|trIn|trN|trMark|trKey|trParts)(!?)\s*\(\s*$")


def plain(text):
    text = re.sub(r"\\\n\s*", "", text)
    text = re.sub(r"\\u\{?([0-9a-fA-F]+)\}?|\\x([0-9a-fA-F]{2})", lambda m: chr(int(m[1] or m[2], 16)), text)
    return re.sub(r"\\(.)", lambda m: ESCAPES.get(m[1], m[1]), text)


class Markup(html.parser.HTMLParser):
    """The texts of markup as `trMarkup` reads it."""

    def __init__(self):
        super().__init__()
        self.texts, self.whole, self.quiet = [], None, 0

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        self.texts += [attrs[a] for a in SAID if attrs.get(a)]
        if tag in ("style", "script"):
            self.quiet += 1
        if self.whole is not None:
            self.whole[1].append("{" + (attrs.get("data-tr") or "?") + "}")
            self.whole[2] += tag not in ("br", "input", "img")
        elif "data-tr" in attrs and not attrs["data-tr"]:
            self.whole = [tag, [], 0]

    def handle_endtag(self, tag):
        if tag in ("style", "script"):
            self.quiet -= 1
        if self.whole and self.whole[2]:
            self.whole[2] -= 1
        elif self.whole and tag == self.whole[0]:
            self.texts.append("".join(self.whole[1]))
            self.whole = None

    def handle_data(self, data):
        if self.quiet:
            return
        if self.whole is None:
            self.texts.append(data)
        elif not self.whole[2]:
            self.whole[1].append(data)


def words(text):
    """Whether `text` has words of a language in it, and not a name, a path or a figure."""
    return bool(re.search(r"[A-Za-z]{2}", re.sub(r"\$?\{[^}]*\}", "", text)))


def read_markup(text):
    m = Markup()
    m.feed(text)
    m.close()
    return [t for t in (re.sub(r"\s+", " ", t).strip() for t in m.texts) if words(t)]


def rust_tokens(code):
    """([(start, end)…], text) of each literal in Rust, text None for a comment."""
    for m in TOKEN.finditer(code):
        if m["comment"]:
            yield [m.span()], None
        elif m["char"] is None:
            yield [m.span()], m["raw"] if m["raw"] is not None else plain(m["text"])


def ts_tokens(code, at=0, until=None):
    """The same in TypeScript, from `at`, in an expression that a template holds `until` its brace shuts.
    A template's own text has `${}` for each expression, which is in none of its spans."""
    level, before = 0, ""
    while at < len(code):
        c = code[at]
        if until and c == "}" and level == 0:
            break
        level += (c == "{") - (c == "}")
        if code.startswith(("//", "/*"), at):
            end = code.find("\n", at) if code[at + 1] == "/" else code.find("*/", at) + 2
            end = len(code) if end < at else end
            yield [(at, end)], None
            at = end
            continue
        if c == "/" and before in "(,=:[!&|?{};>\n":
            shut = re.compile(r"/(?:[^/\\\[\n]|\\.|\[(?:[^\]\\\n]|\\.)*\])+/\w*").match(code, at)
            if shut:
                at, before = shut.end(), "/"
                continue
        if c in "\"'":
            shut = re.compile(rf"{c}((?:[^{c}\\\n]|\\.)*){c}", re.S).match(code, at)
            if shut:
                yield [(at, shut.end())], plain(shut[1])
                at, before = shut.end(), c
                continue
        if c == "`":
            start, text, spans = at, "", []
            at += 1
            while at < len(code) and code[at] != "`":
                if code.startswith("${", at):
                    spans.append((start, at + 2))
                    inner = list(ts_tokens(code, at + 2, True))
                    start = inner.pop()[0][0][0]
                    yield from inner
                    text, at = text + "${}", start + 1
                    continue
                step = 2 if code[at] == "\\" else 1
                text, at = text + code[at : at + step], at + step
            at += 1
            yield [*spans, (start, at)], plain(text)
            before = c
            continue
        if not c.isspace():
            before = c
        elif c == "\n" and before == "":
            before = "\n"
        at += 1
    if until:
        yield [(at, at)], None


def one_argument(code):
    """Whether `code`, all that is after a call's bracket, is its first argument and the comma after it."""
    level = commas = 0
    for c in code:
        level += (c in "([{") - (c in ")]}")
        if level < 0 or c == ";":
            return False
        commas += c == "," and level == 0
    return level == 0 and commas == 1 and code.rstrip().endswith(",")


def texts_of(path):
    """Each text said in the file at `path`, as (key, whether it counts, line), and each other literal, as
    (line, text)."""
    code = path.read_text()
    rust = path.suffix == ".rs"
    # Tests at the end of a file say texts too, as they expect them.
    if rust and (tests := re.search(r"#\[cfg\(test\)\]\s*(pub(\(\w+\))? )?mod \w+ \{", code)):
        code = code[: tests.start()]
    tokens = sorted((rust_tokens if rust else ts_tokens)(code))
    blank = list(code)
    for spans, text in tokens:
        for start, end in spans:
            blank[start:end] = (" " if text is None else "\x01") * (end - start)
    blank = "".join(blank)
    literals = [(spans[0][0], spans[-1][1], text) for spans, text in tokens if text is not None]
    said, others, skip = [], [], 0
    for n, (start, end, text) in enumerate(literals):
        if n < skip:
            continue
        line = code.count("\n", 0, start) + 1
        after = literals[n + 1] if n + 1 < len(literals) else None
        after = after[2] if after and re.fullmatch(r"\s*,\s*", blank[end : after[0]]) else None
        before = blank[max(0, start - 400) : start]
        counts = [c for c in re.finditer(r"\b(?:tr_n!|trN)\s*\(", before) if one_argument(before[c.end() :])]
        if call := CALL.search(before):
            sensed = call[1] in ("tr_in", "trIn")
            said.append((f"{text}|{after or ''}" if sensed else text, False, line))
            skip = n + 1 + sensed
        elif counts:
            said.append((text if after is None else after, True, line))
            skip = n + 1 + (after is not None)
        elif not rust and re.search(r"<[a-z][\w-]*[ >]", text):
            # Words with something put in among them are said by no one.
            said += [(t, False, line) for t in read_markup(text) if "${" not in t]
            others += [(line, t) for t in read_markup(text) if "${" in t]
        else:
            others.append((line, text))
    return said, others


def files(paths, *suffixes):
    for path in paths:
        path = ROOT / path
        for file in [path] if path.is_file() else sorted(path.rglob("*")):
            parts = file.relative_to(ROOT).parts
            if file.suffix in suffixes and file.stem != "tests" and not {"tests", "dist", "how-it-works"} & set(parts):
                yield file


def all_said():
    texts = {}
    for file in [*files(RUST, ".rs"), *files(TS, ".ts")]:
        for text, counts, line in texts_of(file)[0]:
            texts.setdefault(text, []).append((counts, f"{file.relative_to(ROOT)}:{line}"))
    for file in files(MARKUP, ".html"):
        for text in read_markup(file.read_text()):
            texts.setdefault(text, []).append((False, str(file.relative_to(ROOT))))
    return texts


# A wire's rises, "SCL rises", beside how many there are, "3 rises".
TWO = {f"{{}} {edge}" for edge in ("rise", "rises", "fall", "falls")}


def parts_named_alike(texts):
    """Fails where the app and the page name the parts of one text otherwise, which makes it two."""
    by_shape = {}
    for text in texts:
        by_shape.setdefault(re.sub(r"\{\w+\}", "{}", text), []).append(text)
    twice = [t for shape, t in by_shape.items() if len(t) > 1 and shape not in TWO]
    for some in twice:
        for text in some:
            print(f"{texts[text][0][1]}: {text}", file=sys.stderr)
        print("  is one text with parts of different names", file=sys.stderr)
    return not twice


def looks_said(text):
    if re.search(r"[;{]\s*[\w-]+:|^\s*[.#:@&\[]|^[MmLl]?[\d\s.-]+[A-Za-z]\d|^\w+[:/_]\S*$|^--", text):
        return False
    text = re.sub(r"\$?\{[^}]*\}", " ", text)
    return bool(re.search(r"[A-Za-z']{2,}[,.]? +[A-Za-z']{2,}", text) or re.fullmatch(r"\s*[A-Z][a-z]{2,}[.…:]?\s*", text))


def main():
    match sys.argv[1:]:
        case ["list"]:
            texts = all_said()
            forms = {"one": "", "few": "", "many": "", "other": ""}
            blank = {t: forms if any(c for c, _ in at) else "" for t, at in sorted(texts.items())}
            print(json.dumps({"language": "", "texts": blank}, ensure_ascii=False, indent=2))
            return parts_named_alike(texts)
        case ["marked"]:
            texts = all_said()
            shown = {t: f"⟦{t.split('|', 1)[-1]}⟧" for t in sorted(texts)}
            print(json.dumps({"language": "en", "texts": shown}, ensure_ascii=False, indent=1))
            return parts_named_alike(texts)
        case ["unsaid", *paths]:
            for file in files(paths or [*RUST, *TS], ".rs", ".ts"):
                for line, text in texts_of(file)[1]:
                    if looks_said(text):
                        print(f"{file.relative_to(ROOT)}:{line}: {text[:160]!r}")
            return True
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(not main())
