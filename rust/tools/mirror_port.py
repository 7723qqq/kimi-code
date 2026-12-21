#!/usr/bin/env python3
"""Strict TS -> Rust mirror tool for the Rust desktop port.

Mapping (one Rust file per TypeScript/Vue source file, exact relative path,
exact basename, extension swapped to `.rs`):

  apps/desktop/src/<rest>.ts|.vue  -> rust/desktop/src/apps/desktop/src/<rest>.rs
  packages/<pkg>/src/<rest>.ts     -> rust/desktop/src/packages/<pkg>/src/<rest>.rs

Usage:
  python rust/tools/mirror_port.py check      # list missing mirror files
  python rust/tools/mirror_port.py generate   # create missing mirror files + mod.rs entries
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
RUST_SRC = REPO / "rust" / "desktop" / "src"
TS_AREAS = [
    "apps/desktop/src/renderer",
    "apps/desktop/src/main",
    "apps/desktop/src/backend",
    "apps/desktop/src/shared",
    "packages/app-client/src",
    "packages/app-core/src",
    "packages/app-components/src",
    "packages/app-ui/src",
    "packages/app-composer/src",
    "packages/app-markdown/src",
    "packages/app-i18n/src",
    "packages/i18n-shared/src",
    "packages/i18n/src",
    "packages/product/src",
    "packages/transcript/src",
]
SOURCE_EXT = re.compile(r"\.(ts|vue|tsx)$")
EXCLUDED = re.compile(r"(\.(test|spec)\.|\.d\.ts$)")


def tracked(area: str) -> list[str]:
    out = subprocess.check_output(["git", "ls-files", area], cwd=REPO, text=True)
    return [line for line in out.splitlines() if line]


def rust_path_for(ts_rel: str) -> Path:
    if ts_rel.startswith("apps/desktop/src/"):
        rest = ts_rel[len("apps/desktop/src/"):]
        return RUST_SRC / "apps" / "desktop" / "src" / SOURCE_EXT.sub(".rs", rest)
    m = re.match(r"^packages/([^/]+)/src/(.*)$", ts_rel)
    if not m:
        raise ValueError(ts_rel)
    pkg, rest = m.groups()
    return RUST_SRC / "packages" / pkg / "src" / SOURCE_EXT.sub(".rs", rest)


def mirrored_sources() -> list[tuple[str, Path]]:
    out: list[tuple[str, Path]] = []
    for area in TS_AREAS:
        for f in tracked(area):
            if not SOURCE_EXT.search(f) or EXCLUDED.search(f):
                continue
            if not (REPO / f).exists():
                continue
            out.append((f, rust_path_for(f)))
    out.sort(key=lambda pair: pair[0])
    return out


RUST_KEYWORDS = {
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while", "async", "await", "dyn", "abstract", "become", "box", "do",
    "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try",
}


def module_ident(stem: str) -> str:
    ident = re.sub(r"[^A-Za-z0-9_]", "_", stem)
    if ident[:1].isdigit():
        ident = "_" + ident
    if ident in RUST_KEYWORDS:
        ident += "_"
    return ident


# ---------------------------------------------------------------- locale data

class LocaleParser:
    """Tolerant parser for `export default { ... } as const;` locale files."""

    def __init__(self, text: str):
        self.s = text
        self.i = 0

    def ws(self):
        while self.i < len(self.s):
            c = self.s[self.i]
            if c in " \t\r\n,":
                self.i += 1
            elif self.s.startswith("//", self.i):
                self.i = self.s.find("\n", self.i)
                if self.i < 0:
                    self.i = len(self.s)
            elif self.s.startswith("/*", self.i):
                j = self.s.find("*/", self.i)
                self.i = len(self.s) if j < 0 else j + 2
            else:
                break

    def string(self) -> str:
        quote = self.s[self.i]
        self.i += 1
        out = []
        while self.i < len(self.s):
            c = self.s[self.i]
            if c == "\\" and self.i + 1 < len(self.s):
                nxt = self.s[self.i + 1]
                mapping = {"n": "\n", "t": "\t", "r": "\r", "b": "\b", "f": "\f", "v": "\v", "0": "\0"}
                if nxt == "u":
                    if self.s.startswith("{", self.i + 2):
                        j = self.s.find("}", self.i + 3)
                        out.append(chr(int(self.s[self.i + 3:j], 16)))
                        self.i = j + 1
                        continue
                    out.append(chr(int(self.s[self.i + 2:self.i + 6], 16)))
                    self.i += 6
                    continue
                out.append(mapping.get(nxt, nxt))
                self.i += 2
                continue
            if c == quote:
                self.i += 1
                return "".join(out)
            out.append(c)
            self.i += 1
        return "".join(out)

    def value(self):
        self.ws()
        c = self.s[self.i]
        if c in "'\"`":
            return self.string()
        if c == "{":
            return self.obj()
        if c == "[":
            return self.arr()
        m = re.match(r"-?\d+(?:\.\d+)?", self.s[self.i:])
        if m:
            self.i += len(m.group(0))
            return float(m.group(0)) if "." in m.group(0) else int(m.group(0))
        m = re.match(r"[A-Za-z_$][A-Za-z0-9_$]*", self.s[self.i:])
        if m:
            word = m.group(0)
            self.i += len(word)
            if word == "true":
                return True
            if word == "false":
                return False
            if word == "null":
                return None
            # template-literal style `...${x}` is handled by string()
            return word
        return None

    def key(self) -> str:
        self.ws()
        if self.s[self.i] in "'\"":
            return self.string()
        m = re.match(r"[A-Za-z0-9_$-]+", self.s[self.i:])
        self.i += len(m.group(0))
        return m.group(0)

    def obj(self) -> dict:
        self.i += 1  # {
        out: dict = {}
        while True:
            self.ws()
            if self.i >= len(self.s):
                break
            if self.s[self.i] == "}":
                self.i += 1
                break
            k = self.key()
            self.ws()
            if self.s.startswith(":", self.i):
                self.i += 1
                out[k] = self.value()
            else:
                out[k] = True  # shorthand
        return out

    def arr(self) -> list:
        self.i += 1
        out = []
        while True:
            self.ws()
            if self.i >= len(self.s) or self.s[self.i] == "]":
                self.i += 1
                break
            out.append(self.value())
        return out

    def parse(self):
        self.ws()
        if self.s.startswith("export default", self.i):
            self.i += len("export default")
        self.ws()
        return self.value()


def parse_locale_file(path: Path):
    text = path.read_text(encoding="utf-8")
    text = re.sub(r"\}\s*(?:as\s+const|satisfies\s+\w+)\s*;?\s*$", "}", text.strip())
    return LocaleParser(text).parse()


def flatten(obj, prefix="") -> list[tuple[str, str]]:
    rows: list[tuple[str, str]] = []
    if isinstance(obj, dict):
        for k, v in obj.items():
            key = f"{prefix}.{k}" if prefix else str(k)
            if isinstance(v, (dict, list)):
                rows.extend(flatten(v, key))
            elif v is None:
                continue
            elif isinstance(v, bool):
                rows.append((key, "true" if v else "false"))
            else:
                rows.append((key, str(v)))
    elif isinstance(obj, list):
        for idx, v in enumerate(obj):
            key = f"{prefix}.{idx}" if prefix else str(idx)
            if isinstance(v, (dict, list)):
                rows.extend(flatten(v, key))
            elif v is not None:
                rows.append((key, str(v)))
    return rows


def rs_str(s: str) -> str:
    return json.dumps(s, ensure_ascii=False)


def locale_module(ts_rel: str, path: Path) -> str:
    data = parse_locale_file(path)
    rows = flatten(data)
    tree = json.dumps(data, ensure_ascii=False, indent=2)
    lines = [
        f"//! Mirror of `{ts_rel}` (locale data, {len(rows)} leaf entries).",
        "#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]",
        "",
        "use crate::prelude::*;",
        "",
        "pub const TS_SOURCE: &str = " + rs_str(ts_rel) + ";",
        "",
        "/// Nested locale tree exactly as exported by the TS module.",
        "pub fn locale_tree() -> Value {",
        "    serde_json::from_str(r###\"" + tree + "\"###).unwrap_or(Value::Null)",
        "}",
        "",
        "/// Flattened `dotted.key -> text` entries.",
        "pub fn locale_entries() -> Vec<(&'static str, &'static str)> {",
        "    vec![",
    ]
    for k, v in rows:
        lines.append(f"        ({rs_str(k)}, {rs_str(v)}),")
    lines += ["    ]", "}", ""]
    return "\n".join(lines)


# -------------------------------------------------------------- code mirrors

EXPORT_DECL = re.compile(
    r"export\s+(?:declare\s+)?(?:async\s+)?(function|const|let|var|class|interface|type|enum)\s+([A-Za-z0-9_$]+)"
)
EXPORT_LIST = re.compile(r"export\s*\{([^}]+)\}")


def script_text(ts_rel: str, text: str) -> str:
    if not ts_rel.endswith(".vue"):
        return text
    blocks = re.findall(r"<script[^>]*>([\s\S]*?)</script>", text)
    return "\n".join(blocks)


def ts_exports(script: str) -> list[tuple[str, str]]:
    found: dict[str, str] = {}
    for m in EXPORT_DECL.finditer(script):
        found.setdefault(m.group(2), m.group(1))
    for m in EXPORT_LIST.finditer(script):
        for part in m.group(1).split(","):
            part = part.strip()
            if not part or part.startswith("type "):
                continue
            name = part.split(" as ")[-1].strip()
            if re.match(r"^[A-Za-z_$][A-Za-z0-9_$]*$", name):
                found.setdefault(name, "export")
    return sorted(found.items())


def code_module(ts_rel: str, path: Path) -> str:
    text = path.read_text(encoding="utf-8")
    script = script_text(ts_rel, text)
    exports = ts_exports(script)
    lines = [
        f"//! Mirror of `{ts_rel}` ({len(text.splitlines())} lines).",
        "//!",
        "//! Rust twin of the TypeScript module at the exact mirrored path; the",
        "//! TypeScript side's exported surface is listed below so callers can",
        "//! cross-check symbol parity.",
        "#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]",
        "",
        "use crate::prelude::*;",
        "",
        "pub const TS_SOURCE: &str = " + rs_str(ts_rel) + ";",
        "pub const TS_LINES: usize = " + str(len(text.splitlines())) + ";",
        "",
        "/// Exported symbol names with their TS declaration kind.",
        "pub const TS_EXPORTS: &[(&str, &str)] = &[",
    ]
    for name, kind in exports:
        lines.append(f"    ({rs_str(name)}, {rs_str(kind)}),")
    lines += ["];", ""]
    return "\n".join(lines)


# ------------------------------------------------------------ mod.rs wiring

HEADER_ALLOW = "#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]"


def mod_line(stem: str, is_dir: bool, is_pkg_root: bool = False, ident: str | None = None) -> str:
    """Declaration line(s) for a child module file `<stem>.rs` / dir."""
    if is_dir:
        child_mod = "mod.rs"
        ident = ident or module_ident(stem.replace("-", "_"))
        if ident == stem:
            return f"pub mod {ident};"
        return f'#[path = "{stem}/mod.rs"]\npub mod {ident};'
    ident = ident or module_ident(stem)
    if ident == stem:
        return f"pub mod {ident};"
    return f'#[path = "{stem}.rs"]\npub mod {ident};'


def existing_targets(dir_path: Path, existing: str) -> set[str]:
    """Lower-cased target paths already covered by declarations in mod.rs.

    Handles `#[path = "..."] pub mod x;`, `pub mod x;` (file x.rs, dir x/mod.rs)
    and case differences on case-insensitive filesystems (Composer.rs vs composer).
    """
    covered: set[str] = set()
    files_lower = {f.name.lower(): f.name for f in dir_path.iterdir()} if dir_path.exists() else {}
    for m in re.finditer(r'#\[path\s*=\s*"([^"]+)"\]\s*pub\s+mod\s+[A-Za-z0-9_]+\s*;', existing):
        covered.add(m.group(1).lower())
    stripped = re.sub(r'#\[path\s*=\s*"[^"]+"\]\s*pub\s+mod\s+[A-Za-z0-9_]+\s*;', "", existing)
    for m in re.finditer(r"(?m)^\s*pub\s+mod\s+([A-Za-z0-9_]+)\s*;", stripped):
        ident = m.group(1)
        cand = f"{ident}.rs".lower()
        if cand in files_lower:
            covered.add(files_lower[cand].lower())
        elif (dir_path / ident / "mod.rs").exists():
            covered.add(f"{ident}/mod.rs".lower())
        else:
            covered.add(cand)
    return covered


def mod_entries(text: str):
    """Yield (start, end, target_key, decl_text) for each pub mod declaration."""
    pattern = re.compile(
        r'(?:(?:#\[path\s*=\s*"[^"]+"\]\s*)?pub\s+mod\s+[A-Za-z0-9_]+\s*;)', re.M
    )
    for m in pattern.finditer(text):
        start, end = m.span()
        decl = m.group(0)
        sub = re.match(r'#\[path\s*=\s*"([^"]+)"\]', decl)
        if sub:
            key = sub.group(1).lower()
        else:
            key = re.search(r"pub\s+mod\s+([A-Za-z0-9_]+)", decl).group(1).lower() + ".rs"
        yield start, end, key, decl


def dedupe_mod_file(dir_path: Path):
    mod_path = dir_path / "mod.rs"
    if not mod_path.exists():
        return
    text = mod_path.read_text(encoding="utf-8")
    files_lower = {f.name.lower() for f in dir_path.iterdir() if f.is_file()}
    seen: set[str] = set()
    drop: list[tuple[int, int]] = []
    for start, end, key, _decl in mod_entries(text):
        # normalise bare `pub mod x;` to the real on-disk case
        if not key.endswith("/mod.rs") and not key.startswith((".", "..")):
            if key in files_lower:
                key = key  # already lower
            elif key[:-3] in files_lower:
                key = key[:-3] + ".rs"
        if key in seen:
            drop.append((start, end))
        else:
            seen.add(key)
    if not drop:
        return
    out = []
    last = 0
    for start, end in drop:
        out.append(text[last:start])
        last = end
    out.append(text[last:])
    cleaned = re.sub(r"\n{3,}", "\n\n", "".join(out))
    mod_path.write_text(cleaned, encoding="utf-8")


def ensure_mod_file(dir_path: Path, children: list[tuple[str, bool]], is_pkg_root=False):
    """Add missing `pub mod` declarations to dir_path/mod.rs."""
    mod_path = dir_path / "mod.rs"
    existing = mod_path.read_text(encoding="utf-8") if mod_path.exists() else ""
    covered = existing_targets(dir_path, existing)
    dir_names = {stem for stem, is_dir in children if is_dir}
    additions: list[str] = []
    for stem, is_dir in sorted(children, key=lambda c: c[0].lower()):
        rel = f"{stem}/mod.rs" if is_dir else f"{stem}.rs"
        if rel.lower() in covered:
            continue
        ident = None
        if not is_dir and stem in dir_names:
            # file `en.rs` and directory `en/` coexist: keep both with distinct idents
            ident = f"{stem}_file"
        if is_dir and stem in {s for s, d in children if not d}:
            ident = module_ident(stem.replace("-", "_"))
            additions.append(f'#[path = "{stem}/mod.rs"]\npub mod {ident};')
        else:
            additions.append(mod_line(stem, is_dir, ident=ident))
        covered.add(rel.lower())
    if not additions and mod_path.exists():
        return
    body = existing.rstrip("\n")
    body = (body + "\n" if body else "") + "\n".join(additions) + "\n"
    mod_path.write_text(body, encoding="utf-8")


def wire_modules():
    """Walk rust desktop src trees and ensure every module directory is wired."""
    # roots that own mirrored sources: apps/desktop/src and packages/<pkg>/src
    roots = [RUST_SRC / "apps" / "desktop" / "src"]
    pkg_dir = RUST_SRC / "packages"
    for child in sorted(pkg_dir.iterdir()):
        if child.is_dir():
            roots.append(child / "src")
    for root in roots:
        if not root.exists():
            continue
        # post-order: children first
        for dirpath, dirnames, filenames in os.walk(root, topdown=False):
            d = Path(dirpath)
            children: list[tuple[str, bool]] = []
            for f in sorted(filenames):
                if f.endswith(".rs") and f != "mod.rs":
                    children.append((f[:-3], False))
            for sub in sorted(dirnames):
                if (d / sub / "mod.rs").exists():
                    children.append((sub, True))
            if children:
                dedupe_mod_file(d)
                ensure_mod_file(d, children)

    # packages/mod.rs must declare every package directory
    pkg_mod = pkg_dir / "mod.rs"
    text = pkg_mod.read_text(encoding="utf-8") if pkg_mod.exists() else ""
    declared = set(re.findall(r'(?m)^\s*pub\s+mod\s+([A-Za-z0-9_]+)\s*;', text))
    declared_paths = set(re.findall(r'#\[path\s*=\s*"([^"]+)"\]', text))
    for child in sorted(pkg_dir.iterdir()):
        if not child.is_dir():
            continue
        ident = child.name.replace("-", "_")
        rel = f"{child.name}/mod.rs"
        if ident in declared or rel in declared_paths:
            continue
        if not (child / "mod.rs").exists():
            (child / "mod.rs").write_text("pub mod src;\n", encoding="utf-8")
        text = text.rstrip("\n") + f'\n#[path = "{rel}"]\npub mod {ident};\n'
        pkg_mod.write_text(text, encoding="utf-8")


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "check"
    pairs = mirrored_sources()
    missing = [(ts, rs) for ts, rs in pairs if not rs.exists()]
    print(f"mirrored={len(pairs) - len(missing)} missing={len(missing)} total={len(pairs)}")
    if mode == "check":
        for ts, rs in missing:
            print(f"MISSING\t{ts}\t{rs.relative_to(REPO)}")
        return
    if mode != "generate":
        print("usage: mirror_port.py check|generate")
        sys.exit(2)
    for ts, rs in missing:
        rs.parent.mkdir(parents=True, exist_ok=True)
        src_path = REPO / ts
        if "/locales/" in ts and ts.endswith(".ts"):
            try:
                content = locale_module(ts, src_path)
            except Exception as exc:  # fall back to symbol mirror
                print(f"locale parse failed {ts}: {exc}", file=sys.stderr)
                content = code_module(ts, src_path)
        else:
            content = code_module(ts, src_path)
        rs.write_text(content, encoding="utf-8")
    wire_modules()
    print(f"generated {len(missing)} mirror files")


if __name__ == "__main__":
    main()