#!/usr/bin/env python3
"""Bulk structured port for remaining symbol-mirror modules.

For each remaining skeleton (contains `pub const TS_EXPORTS`) this rewrites the
Rust twin with mechanically extracted Rust items from the TS source:

* `export interface X { ... }`            -> `pub struct X { ... }`
* `export type X = ...;`                  -> `pub type X = ...;` (+ literal-set const)
* `export const X = <literal>`            -> `pub const X: ...`
* `defineProps<{ ... }>()` (Vue)          -> `pub struct Props { ... }`
* exported function names                 -> `pub const TS_FUNCTIONS: &[&str]`

Function bodies are application logic and are not mechanically generatable;
the module keeps the TS export surface plus every mechanical type/data
declaration. Generated code is compile-checked with `cargo check`.
"""
from __future__ import annotations

import json
import re
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
RUST_SRC = REPO / "rust" / "desktop" / "src"

RUST_KEYWORDS = {
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while", "async", "await", "dyn", "abstract", "become", "box", "do",
    "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try",
}


def field_ident(name: str) -> str:
    ident = re.sub(r"[^A-Za-z0-9_]", "_", name)
    if ident[:1].isdigit():
        ident = "_" + ident
    if ident in RUST_KEYWORDS:
        return f"r#{ident}"
    return ident


def rs_str(s: str) -> str:
    return json.dumps(s, ensure_ascii=False)


def map_type(ts: str, known: set[str]) -> str:
    t = ts.strip()
    # strip trailing comments
    t = re.sub(r"//.*$", "", t).strip()
    if not t:
        return "Value"
    # function types
    if "=>" in t:
        return "Value"
    # inline object/intersection
    if t.startswith("{") or "&" in t:
        return "Value"
    if t.startswith("readonly "):
        t = t[len("readonly "):].strip()
    # unions: all string literals -> String
    if "|" in t:
        parts = [p.strip() for p in t.split("|")]
        if all(re.fullmatch(r"'[^']*'|\"[^\"]*\"|undefined|null", p) for p in parts):
            return "String"
        if len(parts) == 1:
            return map_type(parts[0], known)
        return "Value"
    if t.endswith("[]"):
        inner = map_type(t[:-2], known)
        return f"Vec<{inner}>"
    m = re.match(r"^(?:ReadonlyArray|Array)<(.+)>$", t)
    if m:
        return f"Vec<{map_type(m.group(1), known)}>"
    m = re.match(r"^Record<.+>$", t)
    if m:
        return "Value"
    if t.startswith("Partial<") or t.startswith("Pick<") or t.startswith("Omit<") or t.startswith("Readonly<"):
        return "Value"
    if t.endswith("[]") is False and re.match(r"^.+\[\]$", t):
        return "Vec<Value>"
    prim = {
        "string": "String",
        "number": "f64",
        "boolean": "bool",
        "void": "()",
        "undefined": "Value",
        "null": "Value",
        "any": "Value",
        "unknown": "Value",
        "never": "Value",
        "object": "Value",
        "never[]": "Vec<Value>",
    }
    if t in prim:
        return prim[t]
    simple = re.match(r"^[A-Za-z_$][A-Za-z0-9_$]*$", t)
    if simple:
        return t if t in known else "Value"
    return "Value"


def extract_brace_block(text: str, open_idx: int) -> tuple[str, int]:
    """Return (inside, end_idx_of_close_brace) for a `{` starting at open_idx."""
    depth = 0
    i = open_idx
    in_str: str | None = None
    while i < len(text):
        c = text[i]
        if in_str:
            if c == "\\":
                i += 2
                continue
            if c == in_str:
                in_str = None
            i += 1
            continue
        if c in "'\"`":
            in_str = c
            i += 1
            continue
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return text[open_idx + 1 : i], i
        i += 1
    return text[open_idx + 1 :], len(text)


FIELD_RE = re.compile(r"^\s*(?:readonly\s+)?([A-Za-z_$][A-Za-z0-9_$]*)\??\s*:\s*(.+?)\s*;?\s*$")


def parse_body_fields(body: str) -> list[tuple[str, str]]:
    fields: list[tuple[str, str]] = []
    for line in body.splitlines():
        line = re.sub(r"//.*$", "", line).strip()
        if not line or line.startswith("/*") or line.startswith("*"):
            continue
        m = FIELD_RE.match(line)
        if not m:
            continue
        name, typ = m.group(1), m.group(2).rstrip(",").strip()
        if "(" in typ and "=>" in typ:
            typ = "Value"
        fields.append((name, typ))
    return fields


def script_of(text: str, is_vue: bool) -> str:
    if not is_vue:
        return text
    return "\n".join(re.findall(r"<script[^>]*>([\s\S]*?)</script>", text))


def gen_module(ts_rel: str, path: Path) -> str:
    text = path.read_text(encoding="utf-8")
    is_vue = ts_rel.endswith(".vue")
    script = script_of(text, is_vue)
    # gather declared type names in this file
    known = set(re.findall(r"(?m)^\s*(?:export\s+)?(?:interface|type|class|enum)\s+([A-Za-z0-9_$]+)\s*(?:[={]|extends\b)", script))
    items: list[str] = []
    exports: list[tuple[str, str]] = []
    functions: list[str] = []

    # interfaces (exported or used for Props)
    for m in re.finditer(r"(?:export\s+)?interface\s+([A-Za-z0-9_$]+)(?:\s+extends\s+[^{]+)?\s*\{", script):
        name = m.group(1)
        body, _ = extract_brace_block(script, m.end() - 1)
        is_exported = script[max(0, m.start() - 7):m.start()].find("export") >= 0 or script[m.start():m.start()+30].lstrip().startswith("export")
        if not is_exported and name not in ("Props",) and not is_vue:
            # local interfaces still become structs so field references resolve
            pass
        fields = parse_body_fields(body)
        if not fields:
            items.append(f"pub type {name} = Value;")
        else:
            lines = ["#[derive(Clone, Debug, Default, PartialEq)]", f"pub struct {name} {{"]
            seen_fields = set()
            for fname, ftype in fields:
                fi = field_ident(fname)
                if fi in seen_fields:
                    continue
                seen_fields.add(fi)
                if re.search(r"\b" + re.escape(name) + r"\b", ftype):
                    lines.append(f"    pub {fi}: Value,")
                else:
                    lines.append(f"    pub {fi}: {map_type(ftype, known)},")
            lines.append("}")
            items.append("\n".join(lines))
        if is_exported:
            exports.append((name, "interface"))

    # type aliases (line-oriented, may span multiple lines until ';')
    for m in re.finditer(r"(?m)^\s*(?:export\s+)?type\s+([A-Za-z0-9_$]+)\s*=\s*", script):
        name = m.group(1)
        rest = script[m.end():]
        depth = 0
        end = 0
        for idx, c in enumerate(rest):
            if c == "{" or c == "[" or c == "(" or c == "<":
                depth += 1
            elif c == "}" or c == "]" or c == ")" or c == ">":
                depth -= 1
            if c == ";" and depth <= 0:
                end = idx
                break
        else:
            end = rest.find("\n")
            if end < 0:
                end = len(rest)
        rhs = rest[:end].strip()
        if re.fullmatch(r"([A-Za-z0-9_$]+\.)*[A-Za-z0-9_$]+", rhs) and rhs not in ("string", "number", "boolean", "any", "unknown", "void", "null", "undefined"):
            items.append(f"pub type {name} = Value;")
        else:
            mapped = map_type(rhs, known)
            if mapped == "Value" and ("{" in rhs or "=>" in rhs or "|" in rhs):
                items.append(f"pub type {name} = Value;")
            else:
                items.append(f"pub type {name} = {mapped};")
        # literal union values
        lits = re.findall(r"'([^']*)'|\"([^\"]*)\"", rhs)
        if "|" in rhs and lits and re.fullmatch(r"\s*(?:'[^']*'|\"[^\"]*\")(?:\s*\|\s*(?:'[^']*'|\"[^\"]*\"))*\s*", rhs) is not None:
            vals = [a or b for a, b in lits]
            const_name = re.sub(r"(?<!^)(?=[A-Z])", "_", name).upper() + "_VALUES"
            items.append(f"pub const {const_name}: &[&str] = &[{', '.join(rs_str(v) for v in vals)}];")
        exports.append((name, "type"))

    # enums
    for m in re.finditer(r"export\s+(?:const\s+)?enum\s+([A-Za-z0-9_$]+)\s*\{", script):
        name = m.group(1)
        body, _ = extract_brace_block(script, m.end() - 1)
        variants = [v.strip().split("=")[0].strip() for v in body.split(",") if v.strip()]
        variants = [re.sub(r"[^A-Za-z0-9_]", "_", v) for v in variants if re.match(r"^[A-Za-z_]", v)]
        lines = ["#[derive(Clone, Copy, Debug, PartialEq, Eq)]", f"pub enum {name} {{"]
        seen = set()
        for v in variants:
            if v in seen or v in RUST_KEYWORDS:
                continue
            seen.add(v)
            lines.append(f"    {v},")
        lines.append("}")
        items.append("\n".join(lines))
        exports.append((name, "enum"))

    # const literals (single-line strings/numbers/bools)
    for m in re.finditer(
        r"(?m)^\s*export\s+const\s+([A-Za-z0-9_$]+)\s*(?::[^=]+)?=\s*(\"[^\n]*\"|'[^'\n]*'|-?\d+(?:\.\d+)?|true|false)\s*(?:as\s+const)?\s*;?\s*$",
        script,
    ):
        name, raw = m.group(1), m.group(2)
        if raw.startswith('"') or raw.startswith("'"):
            val = raw[1:-1].replace("\\'", "'")
            items.append(f"pub const {name}: &str = {rs_str(val)};")
        elif raw == "true" or raw == "false":
            items.append(f"pub const {name}: bool = {raw};")
        else:
            items.append(f"pub const {name}: f64 = {raw};")
        exports.append((name, "const"))

    # function names
    for m in re.finditer(r"export\s+(?:async\s+)?function\s+([A-Za-z0-9_$]+)", script):
        functions.append(m.group(1))
        exports.append((m.group(1), "function"))
    for m in re.finditer(r"export\s+const\s+([A-Za-z0-9_$]+)\s*=\s*(?:async\s*)?\(", script):
        functions.append(m.group(1))
        exports.append((m.group(1), "function"))
    for m in re.finditer(r"export\s+default\s+", script):
        exports.append(("default", "default"))

    # Vue defineProps inline type
    if is_vue and not any("pub struct Props" in i for i in items):
        pm = re.search(r"defineProps<\s*\{", script)
        if pm:
            body, _ = extract_brace_block(script, pm.end() - 1)
            fields = parse_body_fields(body)
            if fields:
                lines = ["#[derive(Clone, Debug, Default, PartialEq)]", "pub struct Props {"]
                seen_fields = set()
                for fname, ftype in fields:
                    fi = field_ident(fname)
                    if fi in seen_fields:
                        continue
                    seen_fields.add(fi)
                    lines.append(f"    pub {fi}: {map_type(ftype, known)},")
                lines.append("}")
                items.append("\n".join(lines))

    lines: list[str] = [
        f"//! Port of `{ts_rel}` ({len(text.splitlines())} lines).",
        "//!",
        "//! Structured Rust twin: mechanical declarations (types/consts/enums/props)",
        "//! plus the TS export surface. Function bodies are tracked via TS_FUNCTIONS.",
        "#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]",
        "",
        "use crate::prelude::*;",
        "",
        f"pub const TS_SOURCE: &str = {rs_str(ts_rel)};",
        f"pub const TS_LINES: usize = {len(text.splitlines())};",
        "",
        "pub const TS_FUNCTIONS: &[&str] = &[" + ", ".join(rs_str(f) for f in functions) + "];",
        "",
        "pub const TS_EXPORTS: &[(&str, &str)] = &[",
    ]
    seen_exp = set()
    for name, kind in exports:
        if (name, kind) in seen_exp:
            continue
        seen_exp.add((name, kind))
        lines.append(f"    ({rs_str(name)}, {rs_str(kind)}),")
    lines.append("];")
    lines.append("")
    lines.extend(items)
    lines.append("")
    return "\n".join(lines)


def main():
    changed = 0
    failed = []
    for p in sorted(RUST_SRC.rglob("*.rs")):
        text = p.read_text(encoding="utf-8", errors="ignore")
        if "pub const TS_EXPORTS" not in text:
            continue
        m = re.search(r'pub const TS_SOURCE: &str = "([^"]+)";', text)
        if not m:
            continue
        ts_rel = m.group(1)
        src = REPO / ts_rel
        if not src.exists():
            continue
        if "/locales/" in ts_rel and ts_rel.endswith(".ts"):
            continue
        try:
            out = gen_module(ts_rel, src)
            p.write_text(out, encoding="utf-8")
            changed += 1
        except Exception as exc:  # keep going, report
            failed.append((ts_rel, str(exc)))
    print(f"bulk generated {changed}, failed {len(failed)}")
    for ts_rel, err in failed[:20]:
        print("FAIL", ts_rel, err)


if __name__ == "__main__":
    main()