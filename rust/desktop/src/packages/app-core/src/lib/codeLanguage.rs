//! Port of packages/app-core/src/lib/codeLanguage.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

const EXTENSION_LANGUAGES: &[(&str, &str)] = &[
    ("ts", "ts"), ("tsx", "tsx"), ("js", "js"), ("jsx", "jsx"), ("mjs", "js"), ("cjs", "js"),
    ("vue", "vue"), ("svelte", "svelte"), ("py", "py"), ("rb", "rb"), ("go", "go"), ("rs", "rs"),
    ("java", "java"), ("kt", "kt"), ("kts", "kts"), ("scala", "scala"), ("swift", "swift"),
    ("c", "c"), ("h", "c"), ("cpp", "cpp"), ("cc", "cpp"), ("cxx", "cpp"), ("hpp", "cpp"),
    ("cs", "cs"), ("php", "php"), ("sh", "sh"), ("bash", "bash"), ("zsh", "zsh"),
    ("fish", "fish"), ("ps1", "ps1"), ("bat", "bat"), ("cmd", "bat"), ("sql", "sql"),
    ("graphql", "graphql"), ("prisma", "prisma"), ("html", "html"), ("htm", "html"),
    ("xml", "xml"), ("svg", "xml"), ("css", "css"), ("scss", "scss"), ("sass", "sass"),
    ("less", "less"), ("json", "json"), ("jsonc", "jsonc"), ("json5", "json5"), ("yaml", "yaml"),
    ("yml", "yml"), ("toml", "toml"), ("ini", "ini"), ("md", "md"), ("markdown", "markdown"),
    ("mdx", "mdx"), ("lua", "lua"), ("r", "r"), ("dart", "dart"), ("zig", "zig"),
    ("mk", "makefile"), ("cmake", "cmake"), ("diff", "diff"), ("proto", "proto"),
];

const SPECIAL_FILENAMES: &[(&str, &str)] = &[
    ("dockerfile", "dockerfile"),
    ("makefile", "makefile"),
    ("cmakelists.txt", "cmake"),
];

pub fn codeLanguageFromPath(path: Option<&str>) -> Option<String> {
    let path = path?;
    let base = path
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if base.is_empty() {
        return None;
    }
    if let Some((_, lang)) = SPECIAL_FILENAMES.iter().find(|(n, _)| *n == base) {
        return Some((*lang).to_string());
    }
    let dot = base.rfind('.')?;
    if dot == 0 {
        return None;
    }
    let ext = &base[dot + 1..];
    EXTENSION_LANGUAGES
        .iter()
        .find(|(e, _)| *e == ext)
        .map(|(_, lang)| (*lang).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_language_from_path() {
        assert_eq!(codeLanguageFromPath(Some("a/b/App.vue")).as_deref(), Some("vue"));
        assert_eq!(codeLanguageFromPath(Some("Dockerfile")).as_deref(), Some("dockerfile"));
        assert_eq!(codeLanguageFromPath(Some("x.h")).as_deref(), Some("c"));
        assert_eq!(codeLanguageFromPath(Some("x.unknown")), None);
        assert_eq!(codeLanguageFromPath(None), None);
    }
}