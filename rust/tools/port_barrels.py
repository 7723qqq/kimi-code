#!/usr/bin/env python3
"""Convert barrel (re-export-only) TS modules into real Rust `pub use` twins.

Only rewrites skeleton files whose TS source consists solely of export
statements (plus comments / blank lines).
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]


KEYWORDS = {
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while", "async", "await", "dyn", "abstract", "become", "box", "do",
    "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try",
}


def ident_for(stem: str) -> str:
    ident = re.sub(r"[^A-Za-z0-9_]", "_", stem)
    if ident[:1].isdigit():
        ident = "_" + ident
    if ident in KEYWORDS:
        ident += "_"
    return ident


def ts_body(ts_rel: str, text: str) -> str:
    if ts_rel.endswith(".vue"):
        blocks = re.findall(r"<script[^>]*>([\s\S]*?)</script>", text)
        return "\n".join(blocks)
    return text


def rust_rel_for(ts_rel: str) -> str:
    if ts_rel.startswith("apps/desktop/src/"):
        return "apps/desktop/src/" + re.sub(r"\.(ts|vue|tsx)$", ".rs", ts_rel[len("apps/desktop/src/"):])
    m = re.match(r"^packages/([^/]+)/src/(.*)$", ts_rel)
    return f"packages/{m.group(1)}/src/" + re.sub(r"\.(ts|vue|tsx)$", ".rs", m.group(2))


def resolve_ts(ts_rel: str, spec: str) -> str | None:
    base_dir = str(Path(ts_rel).parent).replace("\\", "/")
    joined = str(Path(base_dir, spec)).replace("\\", "/")
    # normalise .. and .
    parts: list[str] = []
    for piece in joined.split("/"):
        if piece == "." or piece == "":
            continue
        if piece == "..":
            if parts:
                parts.pop()
            continue
        parts.append(piece)
    candidate = "/".join(parts)
    for suffix in (".ts", ".vue", ".tsx", "/index.ts"):
        if (REPO / (candidate + suffix)).exists():
            return candidate + suffix
        if not candidate.endswith("/index") and (REPO / (candidate + "/index.ts")).exists():
            return candidate + "/index.ts"
    return None


def mod_ident_for(rust_rel: str) -> str:
    """Look up the declared module ident in the parent directory's mod.rs."""
    p = Path(rust_rel)
    parent = REPO / "rust" / "desktop" / "src" / p.parent
    mod_path = parent / "mod.rs"
    rel_in_parent = p.name  # e.g. foo.rs or foo/mod.rs
    if mod_path.exists():
        text = mod_path.read_text(encoding="utf-8", errors="ignore")
        pat = re.compile(
            r'#\[path\s*=\s*"([^"]+)"\]\s*pub\s+mod\s+([A-Za-z0-9_]+)\s*;', re.M
        )
        for m in pat.finditer(text):
            if m.group(1).lower() == rel_in_parent.lower():
                return m.group(2)
        ident = ident_for(p.stem)
        if re.search(rf"(?m)^\s*pub\s+mod\s+{re.escape(ident)}\s*;", text):
            return ident
    return ident_for(p.stem)


def dir_ident_for(dir_rust_rel: str) -> str:
    """Module ident for a directory `<...>/<name>/mod.rs`, declared in its parent's mod.rs."""
    p = Path(dir_rust_rel)  # .../name/mod.rs
    dir_name = p.parent.name
    parent_of_dir = p.parent.parent
    parent_mod = REPO / "rust" / "desktop" / "src" / parent_of_dir / "mod.rs"
    rel_in_parent = f"{dir_name}/mod.rs"
    if parent_mod.exists():
        text = parent_mod.read_text(encoding="utf-8", errors="ignore")
        pat = re.compile(r'#\[path\s*=\s*"([^"]+)"\]\s*pub\s+mod\s+([A-Za-z0-9_]+)\s*;', re.M)
        for m in pat.finditer(text):
            if m.group(1).lower() == rel_in_parent.lower():
                return m.group(2)
        ident = ident_for(dir_name)
        if re.search(rf"(?m)^\s*pub\s+mod\s+{re.escape(ident)}\s*;", text):
            return ident
    return ident_for(dir_name)


def rust_surface(rust_rel: str) -> str:
    p = REPO / "rust" / "desktop" / "src" / rust_rel
    if p.exists():
        return p.read_text(encoding="utf-8", errors="ignore")
    return ""


def rust_has_symbol(rust_rel: str, name: str) -> bool:
    text = rust_surface(rust_rel)
    if re.search(rf"\bpub\s+(?:fn|struct|enum|const|static|type|trait|mod)\s+{re.escape(name)}\b", text):
        return True
    if re.search(rf"\bpub\s+use\b[^;]*\b{re.escape(name)}\b", text):
        return True
    return False


def rust_has_glob_target(rust_rel: str) -> bool:
    return (REPO / "rust" / "desktop" / "src" / rust_rel).exists() or rust_rel.endswith("/mod.rs")


def rust_module_path(ts_rel: str, target_ts: str) -> str:
    """Rust path prefix (from crate root) for the target module."""
    cur = rust_rel_for(ts_rel)[:-3]  # strip .rs
    cur_dir_parts = cur.split("/")[:-1]
    target = rust_rel_for(target_ts)  # e.g. packages/.../foo.rs or .../dir/index.rs
    is_dir_target = target.endswith("/index.rs") or target.endswith("/mod.rs")
    if is_dir_target:
        if target.endswith("/index.rs"):
            dir_rust_rel = target[: -len("/index.rs")] + "/mod.rs"
        else:
            dir_rust_rel = target
        dir_ident = dir_ident_for(dir_rust_rel)
        parent_parts = dir_rust_rel.split("/")[:-2] + [dir_ident]
    else:
        file_ident = mod_ident_for(target)
        parent_parts = target.split("/")[:-1] + [file_ident]
    common = 0
    while common < len(cur_dir_parts) and common < len(parent_parts) and cur_dir_parts[common] == parent_parts[common]:
        common += 1
    up = len(cur_dir_parts) - common + 1
    prefix = "super::" * up
    rest = "::".join(parent_parts[common:])
    return prefix + rest


def convert(ts_rel: str) -> str | None:
    src_path = REPO / ts_rel
    text = src_path.read_text(encoding="utf-8")
    body = ts_body(ts_rel, text)
    stripped = re.sub(r"//[^\n]*", "", text if not ts_rel.endswith(".vue") else body)
    stripped = re.sub(r"/\*[\s\S]*?\*/", "", stripped)
    lines = [l.strip() for l in stripped.splitlines() if l.strip()]
    if not lines:
        return None
    out: list[str] = []
    for line in lines:
        m = re.match(r"export\s+\*\s+from\s+['\"]([^'\"]+)['\"]\s*;?", line)
        if m:
            target = resolve_ts(ts_rel, m.group(1))
            if target is None:
                return None
            out.append(f"pub use {rust_module_path(ts_rel, target)}::*;")
            continue
        m = re.match(r"export\s*\{([^}]+)\}\s*from\s*['\"]([^'\"]+)['\"]\s*;?", line)
        if m:
            names = []
            for part in m.group(1).split(","):
                part = part.strip()
                if not part:
                    continue
                part = re.sub(r"^type\s+", "", part)
                if " as " in part:
                    orig, alias = [p.strip() for p in part.split(" as ", 1)]
                    if orig == "default":
                        continue
                    names.append(f"{orig} as {alias}")
                else:
                    names.append(part)
            target = resolve_ts(ts_rel, m.group(2))
            if target is None:
                return None
            path = rust_module_path(ts_rel, target)
            target_rust = rust_rel_for(target)
            if names and not target_rust.endswith("/index.rs"):
                names = [
                    n for n in names
                    if rust_has_symbol(target_rust, n.split(" as ")[0]) or rust_has_symbol(target_rust, n.split(" as ")[-1].strip())
                ]
            if names:
                out.append(f"pub use {path}::{{{', '.join(names)}}};")
            continue
        m = re.match(r"export\s+type\s*\{([^}]+)\}\s*from\s*['\"]([^'\"]+)['\"]\s*;?", line)
        if m:
            names = [p.strip().split(" as ")[-1].strip() for p in m.group(1).split(",") if p.strip()]
            target = resolve_ts(ts_rel, m.group(2))
            if target is None:
                return None
            target_rust = rust_rel_for(target)
            names = [n for n in names if rust_has_symbol(target_rust, n)]
            if names:
                out.append(f"pub use {rust_module_path(ts_rel, target)}::{{{', '.join(names)}}};")
            continue
        # export { a as b, c } with no `from` (re-export of local/imported identifiers) — skip
        if re.match(r"export\s*\{[^}]*\}\s*;?$", line):
            return None
        return None
    if not out:
        pass
    header = [
        f"//! Port of {ts_rel} (barrel re-exports).",
        "#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]",
        "",
        f'pub const TS_SOURCE: &str = "{ts_rel}";',
        "",
        *out,
        "",
    ]
    return "\n".join(header)


def main():
    changed = 0
    for p in sorted((REPO / "rust" / "desktop" / "src").rglob("*.rs")):
        text = p.read_text(encoding="utf-8", errors="ignore")
        if "pub const TS_EXPORTS" not in text and "(barrel re-exports)" not in text:
            continue
        m = re.search(r'pub const TS_SOURCE: &str = "([^"]+)";', text)
        if not m:
            continue
        ts_rel = m.group(1)
        if not re.search(r"(/index\.ts|/index\.vue|\.ts)$", ts_rel):
            continue
        converted = convert(ts_rel)
        if converted is not None:
            p.write_text(converted, encoding="utf-8")
            changed += 1
            print("barrel", ts_rel)
    print("converted", changed)


if __name__ == "__main__":
    main()