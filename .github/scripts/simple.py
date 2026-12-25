#!/usr/bin/env python3
"""Holds the core, crates/format, view and decode, to AGENTS.md's "Code a person can follow", and
says where the other crates break it.

It keeps two lists of what breaks the rules, in .github/simple.json:

- loops: each dependency between two modules of one crate that is part of a loop. Modules are a
  crate's top-level ones; a file in a module's folder counts as that module.
- long: each function over LONG lines of code, with its length. Comments and blank lines don't
  count.

The core's part of a list only shrinks: a dependency or a function that isn't on it fails, and so
does a listed function that has grown. In another crate, that is said and passes. Tests are left out,
and so are the fuzz targets and the web.

usage: simple.py check            fails on anything new or grown in the core
       simple.py update           takes what was fixed off the lists; adds nothing of the core's
       simple.py update --accept  writes the lists as the code is now, for a change the user agreed to
       simple.py core <base>      fails where a branch adds over CORE_ADDED lines of code to the core; a line it
                                 only moved there from elsewhere in the core doesn't count
"""
import collections
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
KNOWN = ROOT / ".github/simple.json"

LONG = 80
CORE_ADDED = 400
CORE = ["crates/format/src", "crates/view/src", "crates/decode/src"]

TOKEN = re.compile(
    r"""//[^\n]*|(?P<block>/\*)|b?r(?P<h>\#*)".*?"(?P=h)|b?"(?:\\.|[^"\\])*"|b?'(?:\\[^\n]+?|[^'\\\n])'""",
    re.S,
)
TEST_PATH = re.compile(r"(^|/)(tests?|benches)(/|\.rs$)|_tests?\.rs$|/testing\.rs$")


def blank(text):
    """`text` with its comments, strings and characters as spaces: every line keeps its place."""
    out, at = [], 0
    while m := TOKEN.search(text, at):
        end = m.end()
        if m["block"]:
            depth, end = 1, m.end()
            while depth and (n := re.compile(r"/\*|\*/").search(text, end)):
                depth, end = depth + (1 if n[0] == "/*" else -1), n.end()
            if depth:
                end = len(text)
        out.append(text[at : m.start()])
        # A string is a word, so a line that holds only one still counts as code.
        fill = " " if text.startswith(("//", "/*"), m.start()) else "_"
        out.append(re.sub(r"[^\n]", fill, text[m.start() : end]))
        at = end
    return "".join(out) + text[at:]


def close(code, at):
    """Where the bracket at `at` closes."""
    depth = 0
    for m in re.compile(r"[{}()\[\]]").finditer(code, at):
        depth += 1 if m[0] in "{([" else -1
        if not depth:
            return m.end()
    return len(code)


def item_end(code, at):
    """Where the item that starts at `at` ends: past its body, or its semicolon."""
    while m := re.compile(r"[;{(\[]").search(code, at):
        if m[0] == ";":
            return m.end()
        at = close(code, m.start())
        if m[0] == "{":
            return at
    return len(code)


def field_end(code, at):
    """Where the field that starts at `at` ends, in a struct, a literal or a pattern: at its comma."""
    while m := re.compile(r"[,{(\[})\]]").search(code, at):
        if m[0] == ",":
            return m.end()
        if m[0] in "})]":
            return m.start()
        at = close(code, m.start())
    return len(code)


def without_tests(code):
    """`code` with each item under a `cfg` that needs `test` blanked, and the modules so left out."""
    gone, past = set(), 0
    for m in re.finditer(r"#\[cfg\(([^\]]*)\)\]|#\[test\]", code):
        need = re.sub(r"\bnot\([^()]*\)|\bany\([^()]*\)", "", m[1] or "test")
        if m.start() < past or not re.search(r"\btest\b", need):
            continue
        field = re.compile(r"\s*(?:pub(?:\([^)]*\))?\s+)?(?:\w+\s*(?::(?!:)|,|\})|\.\.)").match(code, m.end())
        end = (field_end if field else item_end)(code, m.end())
        past, item = end, code[m.end() : end]
        if n := re.search(r"\bmod\s+(\w+)\s*;", item):
            gone.add(n[1])
        code = code[: m.start()] + re.sub(r"[^\n]", " ", code[m.start() : end]) + code[end:]
    return code, gone


def crates():
    """Each crate's name, and its files as (path under src, code)."""
    for src in sorted(ROOT.glob("crates/*/src")):
        if src.parent.name == "bench":
            continue
        files, gone = {}, set()
        for path in sorted(src.rglob("*.rs")):
            name = path.relative_to(src).as_posix()
            if TEST_PATH.search("/" + name):
                continue
            files[name], left = without_tests(blank(path.read_text(encoding="utf-8")))
            gone |= {(Path(name).parent / m).as_posix() for m in left if name in ("lib.rs", "main.rs")}
        yield src.parent.name, {f: c for f, c in files.items() if f.removesuffix(".rs") not in gone}


def paths(tree):
    """The paths a `use` tree or a path names, as lists of names: `a::{b, c::d}` is a::b, a::c::d."""
    tree = tree.strip()
    if m := re.match(r"((?:\w+\s*::\s*)*)\{", tree):
        head, inner = re.findall(r"\w+", m[1]), tree[m.end() : close(tree, m.end() - 1) - 1]
        depth, start = 0, 0
        for i, c in enumerate(inner + ","):
            depth += (c == "{") - (c == "}")
            if c == "," and not depth:
                for rest in paths(inner[start:i]) if inner[start:i].strip() else []:
                    yield head + rest
                start = i + 1
    else:
        yield re.findall(r"\w+", re.sub(r"\sas\s+\w+", "", tree))


def dependencies(files):
    """What each top-level module of a crate depends on: `use`s, and paths written out."""
    top = {f.split("/")[0].removesuffix(".rs") for f in files} - {"lib", "main"}
    # A name the crate's root takes from a module, which others reach as `crate::Name`.
    through = {}
    for root in ("lib.rs", "main.rs"):
        for m in re.finditer(r"\buse\s+([^;]+);", files.get(root, "")):
            for p in paths(m[1]):
                p = p[1:] if p[:1] in (["crate"], ["self"]) else p
                if len(p) > 1 and p[0] in top:
                    through[p[-1]] = p[0]
    needs = {m: set() for m in top}
    for name, code in files.items():
        here = name.removesuffix(".rs").removesuffix("/mod").split("/")
        if here[0] not in top:
            continue
        for m in re.finditer(r"(?<![\w:])(crate|super(?:\s*::\s*super)*)\s*::\s*", code):
            if m[1] != "crate" and m[1].count("super") != len(here):
                continue
            rest = code[m.end() :]
            if rest.startswith("{"):
                tree = rest[: close(rest, 0)]
            else:
                tree = re.match(r"(?:\w+\s*::\s*)*(?:\w+|\{)?", rest)[0]
                if tree.endswith("{"):
                    tree = rest[: close(rest, len(tree) - 1)]
            for p in paths(tree):
                to = p and (p[0] if p[0] in top else through.get(p[0]))
                if to and to != here[0]:
                    needs[here[0]].add(to)
    return needs


def loops(needs):
    """The sets of modules that all reach each other."""
    reach = {}
    for start in needs:
        seen, todo = set(), [start]
        while todo:
            for n in needs[todo.pop()] - seen:
                seen.add(n)
                todo.append(n)
        reach[start] = seen
    found = {frozenset(b for b in reach[a] if a in reach[b]) for a in needs if a in reach[a]}
    return sorted((sorted(f) for f in found), key=lambda f: (-len(f), f))


def functions(code):
    """Each function with a body, by name, with its lines of code."""
    impls = []
    for m in re.finditer(r"^[ \t]*(?:unsafe\s+)?(?:impl|(?:pub(?:\([^)]*\))?\s+)?trait)\b([^{;]*)\{", code, re.M):
        head = re.sub(r"\s+", " ", m[1].split(" where")[0]).strip()
        # Without its own parameters: `<'a> Widget for Graph<'a>` is `Widget for Graph`.
        while (less := re.sub(r"<[^<>]*>", "", head)) != head:
            head = less
        impls.append((m.start(), close(code, m.end() - 1), head.strip()))
    for m in re.finditer(r"\bfn\s+(\w+)", code):
        end = item_end(code, m.end())
        if code[end - 1] != "}":
            continue
        inside = [head for a, b, head in impls if a < m.start() < b]
        lines = sum(1 for line in code[m.start() : end].split("\n") if line.strip())
        yield "::".join(inside[-1:] + [m[1]]), lines


def measure():
    in_loops, long = {}, {}
    sets = {}
    for crate, files in crates():
        needs = dependencies(files)
        sets[crate] = loops(needs)
        edges = [f"{a} -> {b}" for s in sets[crate] for a in s for b in sorted(needs[a] & set(s))]
        if edges:
            in_loops[crate] = sorted(edges)
        for file, code in files.items():
            seen = collections.Counter()
            for name, lines in functions(code):
                seen[name] += 1
                if lines > LONG:
                    n = f" ({seen[name]})" if seen[name] > 1 else ""
                    long[f"crates/{crate}/src/{file} {name}{n}"] = lines
    return {"loops": in_loops, "long": dict(sorted(long.items()))}, sets


def in_core(name):
    """Whether a crate, or a function by its file, is the core's."""
    return any(name == c or name.startswith(c + "/") for c in CORE)


def check(now, known):
    """What is new or has grown: in the core, and elsewhere."""
    wrong, elsewhere = [], []
    for crate, edges in now["loops"].items():
        for e in sorted(set(edges) - set(known["loops"].get(crate, []))):
            to = wrong if in_core(f"crates/{crate}/src") else elsewhere
            to.append(f"crates/{crate}: {e} is part of a new loop between modules")
    for name, lines in now["long"].items():
        was = known["long"].get(name)
        to = wrong if in_core(name) else elsewhere
        if was is None:
            to.append(f"{name}: {lines} lines of code, over {LONG}")
        elif lines > was:
            to.append(f"{name}: {lines} lines of code, up from {was}")
    return wrong, elsewhere


def shrink(now, known):
    """`known` with the core's part without what is fixed, each function's length where it is less,
    and the other crates' as they are now."""
    loops_left = {
        c: [e for e in es if e in known["loops"].get(c, []) or not in_core(f"crates/{c}/src")]
        for c, es in now["loops"].items()
    }
    long = {n: min(l, known["long"].get(n, 0)) if in_core(n) else l for n, l in now["long"].items()}
    return {
        "loops": {c: es for c, es in loops_left.items() if es},
        "long": {n: l for n, l in long.items() if l},
    }


def core_added(base, head="HEAD"):
    """The lines of code a branch adds to the core, by file: tests left out, and lines it moved."""

    def git(*args):
        return subprocess.run(["git", *args], cwd=ROOT, check=True, capture_output=True, text=True).stdout

    start = git("merge-base", base, head).strip()
    changed = git("diff", "-U0", "--no-renames", start, head, "--", *CORE)
    moved = collections.Counter(re.sub(r"\s", "", line[1:]) for line in re.findall(r"^-(?!--).*", changed, re.M))
    added = {}
    for file in git("diff", "--name-only", "--no-renames", "--diff-filter=d", start, head, "--", *CORE).split("\n"):
        if not file.endswith(".rs") or TEST_PATH.search(file):
            continue
        text = git("show", f"{head}:{file}")
        code = without_tests(blank(text))[0].split("\n")
        text, count = text.split("\n"), 0
        hunks = git("diff", "-U0", "--no-renames", start, head, "--", file)
        for m in re.finditer(r"^@@ -\S+ \+(\d+)(?:,(\d+))? @@", hunks, re.M):
            for i in range(int(m[1]) - 1, int(m[1]) - 1 + int(m[2] or 1)):
                line = re.sub(r"\s", "", text[i])
                if not code[i].strip():
                    continue
                if moved[line]:
                    moved[line] -= 1
                else:
                    count += 1
        if count:
            added[file] = count
    return added


def main(args):
    if args[:1] == ["core"] and len(args) == 2:
        added = core_added(args[1])
        total = sum(added.values())
        print(f"{total} lines of code added to the core, of {CORE_ADDED} at most")
        if total > CORE_ADDED:
            for file, n in sorted(added.items(), key=lambda x: -x[1]):
                print(f"  {n:5} {file}")
            sys.exit("Split it into changes the user can read one at a time (AGENTS.md).")
        return
    if args not in (["check"], ["update"], ["update", "--accept"]):
        sys.exit(__doc__)
    now, sets = measure()
    known = json.loads(KNOWN.read_text()) if KNOWN.exists() else {"loops": {}, "long": {}}
    if args[0] == "update":
        kept = now if args[1:] else shrink(now, known)
        KNOWN.write_text(json.dumps(kept, indent=1) + "\n")
        known = kept
    for crate, found in sets.items():
        for s in found:
            print(f"crates/{crate}: a loop of {len(s)} modules: {', '.join(s)}")
    print(f"{len(now['long'])} functions over {LONG} lines of code")
    wrong, elsewhere = check(now, known)
    if elsewhere:
        print("\n".join(["", "Outside the core, new or grown:", *elsewhere]))
    if wrong:
        print("\n".join(["", *wrong]))
        sys.exit("\nSee AGENTS.md, \"Code a person can follow\".")
    if shrink(now, known) != known:
        print("\nThe lists have changed: run `.github/scripts/simple.py update`.")


if __name__ == "__main__":
    main(sys.argv[1:])
