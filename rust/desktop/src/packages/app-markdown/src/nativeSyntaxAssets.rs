macro_rules! modules {
    ($base:literal; $($name:literal),* $(,)?) => { &[$((concat!("/", $base, "/", $name, ".mjs"), include_bytes!(concat!("../../../../../../node_modules/", $base, "/", $name, ".mjs")) as &'static [u8])),*] };
}

pub const LANGUAGES: &[(&str, &[u8])] = modules!("@shikijs/langs/dist";
    "1c", "1c-query", "abap", "actionscript-3", "ada", "adoc", "angular-expression", "angular-html", "angular-inline-style", "angular-inline-template", "angular-let-declaration", "angular-template", "angular-template-blocks", "angular-ts", "apache", "apex", "apl", "applescript", "ara", "asciidoc", "asm", "astro", "awk", "ballerina", "bash", "bat", "batch", "be", "beancount", "berry", "bibtex", "bicep", "bird", "bird2", "blade", "bsl", "c", "c3", "cadence", "cairo", "cdc", "cjs", "clarity", "clj", "clojure", "closure-templates", "cmake", "cmd", "cobol", "codeowners", "codeql", "coffee", "coffeescript", "common-lisp", "console", "coq", "cpp", "cpp-macro", "cql", "crystal", "cs", "csharp", "css", "csv", "cts", "cue", "cypher", "d", "dart", "dax", "desktop", "diff", "docker", "dockerfile", "dotenv", "dream-maker", "edge", "elisp", "elixir", "elm", "emacs-lisp", "erb", "erlang", "erl", "es-tag-css", "es-tag-glsl", "es-tag-html", "es-tag-sql", "es-tag-xml", "f", "f03", "f08", "f18", "f77", "f90", "f95", "fennel", "fish", "fluent", "for", "fortran-fixed-form", "fortran-free-form", "fs", "fsharp", "fsl", "ftl", "gd", "gdresource", "gdscript", "gdshader", "genie", "gherkin", "git-commit", "git-rebase", "gjs", "glimmer-js", "glimmer-ts", "gleam", "glsl", "gn", "gnuplot", "go", "gql", "graphql", "groovy", "gts", "hack", "haml", "handlebars", "haskell", "haxe", "hbs", "hcl", "hjson", "hlsl", "hs", "html", "html-derivative", "http", "hurl", "hxml", "hy", "imba", "index", "ini", "jade", "java", "javascript", "jinja", "jinja-html", "jison", "jl", "js", "json", "json5", "jsonc", "jsonl", "jsonnet", "jssm", "jsx", "julia", "just", "kdl", "kotlin", "kql", "kt", "kts", "kusto", "latex", "lean", "lean4", "less", "lisp", "lit", "liquid", "llvm", "log", "logo", "lua", "luau", "make", "makefile", "markdown", "markdown-nix", "markdown-vue", "marko", "matlab", "mbt", "mbti", "md", "mdc", "mdx", "mediawiki", "mermaid", "mips", "mipsasm", "mjs", "mmd", "mojo", "moonbit", "move", "mts", "nar", "narrat", "nextflow", "nextflow-groovy", "nf", "nginx", "nim", "nix", "nu", "nushell", "objc", "objective-c", "objective-cpp", "ocaml", "odin", "openscad", "pascal", "perl", "perl6", "php", "pkl", "plsql", "po", "polar", "postcss", "pot", "potx", "powerquery", "powershell", "prisma", "prolog", "properties", "proto", "protobuf", "ps", "ps1", "pug", "puppet", "purescript", "py", "python", "ql", "qml", "qmldir", "qss", "r", "racket", "raku", "razor", "rb", "reg", "regex", "regexp", "rel", "riscv", "ron", "rosmsg", "rs", "rst", "ruby", "rust", "sas", "sass", "scad", "scala", "scheme", "scss", "sdbl", "sh", "shader", "shaderlab", "shell", "shellscript", "shellsession", "smalltalk", "solidity", "soy", "sparql", "spl", "splunk", "sql", "ssh-config", "stata", "styl", "stylus", "surql", "surrealql", "svelte", "swift", "system-verilog", "systemd", "talon", "talonscript", "tasl", "tcl", "templ", "terraform", "tex", "tf", "tfvars", "toml", "tres", "ts", "ts-tags", "tscn", "tsp", "tsv", "tsx", "turtle", "twig", "typ", "typescript", "typespec", "typst", "v", "vala", "vb", "verilog", "vhdl", "vim", "viml", "vimscript", "vue", "vue-directives", "vue-html", "vue-interpolations", "vue-sfc-style-variable-injection", "vue-vine", "vy", "vyper", "wasm", "wenyan", "wgsl", "wiki", "wikitext", "wit", "wl", "wolfram", "xml", "xsl", "yaml", "yml", "zenscript", "zig", "zsh"
);

const SHIKI: &[(&str, &[u8])] = modules!("shiki/dist"; "langs", "langs-bundle-full-4noeO3oH", "rolldown-runtime-BBjsoOtd");
const PRIMITIVE: &[(&str, &[u8])] = modules!("@shikijs/primitive/dist"; "index");
const ENGINE: &[(&str, &[u8])] = modules!("@shikijs/engine-oniguruma/dist"; "index", "wasm-inlined");
const TYPES: &[(&str, &[u8])] = modules!("@shikijs/types/dist"; "index");
const THEMES: &[(&str, &[u8])] = modules!("@shikijs/themes/dist"; "github-dark", "github-light");
const TEXTMATE: &[(&str, &[u8])] = &[("/@shikijs/vscode-textmate/dist/index.js", include_bytes!("../../../../../../node_modules/@shikijs/vscode-textmate/dist/index.js"))];

pub fn asset(path: &str) -> Option<&'static [u8]> {
    [LANGUAGES, SHIKI, PRIMITIVE, ENGINE, TYPES, THEMES, TEXTMATE].into_iter().flat_map(|entries| entries.iter())
        .find(|(name, _)| *name == path || name.strip_suffix(".mjs") == Some(path)).map(|(_, content)| *content)
}

pub fn ansi_module() -> &'static [u8] {
    static MODULE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    MODULE.get_or_init(|| {
        let source = include_str!("../../../../../../node_modules/@shikijs/core/dist/index.mjs");
        let body = source.split_once("var namedColors =").and_then(|(_, rest)| rest.split_once("//#region src/highlight/code-to-tokens-base.ts")).map(|(body, _)| body);
        match body {
            Some(body) => format!("import {{ splitLines, applyColorReplacements, resolveColorReplacements }} from '@shikijs/primitive';import {{ FontStyle }} from '@shikijs/vscode-textmate';var namedColors ={body}\nexport {{ tokenizeAnsiWithTheme }};").into_bytes(),
            None => b"throw new Error('Embedded Shiki ANSI module markers are missing')".to_vec(),
        }
    })
}

pub fn origin() -> &'static str {
    if cfg!(target_os = "windows") { "http://kimi-syntax.localhost" } else { "kimi-syntax://localhost" }
}

pub fn import_map() -> serde_json::Value {
    let origin = origin();
    serde_json::json!({ "imports": {
        "@shikijs/primitive": format!("{origin}/@shikijs/primitive/dist/index.mjs"),
        "@shikijs/types": format!("{origin}/@shikijs/types/dist/index.mjs"),
        "@shikijs/vscode-textmate": format!("{origin}/@shikijs/vscode-textmate/dist/index.js"),
        "@shikijs/engine-oniguruma": format!("{origin}/@shikijs/engine-oniguruma/dist/index.mjs"),
        "@shikijs/engine-oniguruma/wasm-inlined": format!("{origin}/@shikijs/engine-oniguruma/dist/wasm-inlined.mjs"),
        "@shikijs/langs/": format!("{origin}/@shikijs/langs/dist/"),
        "@shikijs/themes/": format!("{origin}/@shikijs/themes/dist/"),
        "shiki/langs": format!("{origin}/shiki/dist/langs.mjs"),
        "kimi-ansi": format!("{origin}/ansi.mjs")
    } })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn embedded_syntax_modules_cover_their_complete_import_graph() {
        let imports = import_map();
        let modules = [LANGUAGES, SHIKI, PRIMITIVE, ENGINE, TYPES, THEMES, TEXTMATE];
        let extra = [("/runtime.mjs", include_bytes!("nativeRuntime.mjs").as_slice()), ("/ansi.mjs", ansi_module())];
        let sources: Vec<_> = modules.into_iter().flat_map(|modules| modules.iter()).chain(extra.iter())
            .map(|(path, bytes)| (*path, std::str::from_utf8(bytes).expect("embedded JavaScript"))).collect();
        let mut parser = std::process::Command::new("bun").args(["--eval", r#"
const parser = new Bun.Transpiler({ loader: 'js', target: 'browser' });
const modules = await Bun.stdin.json();
process.stdout.write(JSON.stringify(modules.map(([path, source]) => [path, parser.scan(source).imports.map(item => item.path)])));
"#]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
            .spawn().expect("the repository Bun toolchain is required for embedded module parsing");
        let written = serde_json::to_writer(parser.stdin.take().expect("parser stdin"), &sources);
        let output = parser.wait_with_output().expect("wait for JavaScript parser");
        written.expect("send embedded JavaScript to parser");
        assert!(output.status.success(), "parse embedded JavaScript: {}", String::from_utf8_lossy(&output.stderr));
        let modules: Vec<(String, Vec<String>)> = serde_json::from_slice(&output.stdout).expect("parsed module imports");
        for (path, specifiers) in modules {
            for specifier in &specifiers {
                let specifier = specifier.as_str();
                let resolved = if specifier.starts_with('.') {
                    url::Url::parse(&format!("{}{path}", origin())).expect("module origin").join(specifier).expect("relative import").to_string()
                } else if let Some(mapped) = imports["imports"].get(specifier).and_then(serde_json::Value::as_str) { mapped.to_string() }
                else {
                    let prefix = imports["imports"].as_object().expect("import map").iter()
                        .find(|(prefix, _)| prefix.ends_with('/') && specifier.starts_with(prefix.as_str()));
                    let (prefix, mapped) = prefix.unwrap_or_else(|| panic!("unmapped {specifier} in {path}"));
                    format!("{}{}", mapped.as_str().expect("mapped URL"), &specifier[prefix.len()..])
                };
                let resolved = url::Url::parse(&resolved).expect("resolved import");
                assert!(asset(resolved.path()).is_some() || extra.iter().any(|(path, _)| *path == resolved.path()), "missing {} from {path}", resolved.path());
            }
        }
        let ansi = std::str::from_utf8(ansi_module()).expect("ANSI module");
        assert!(ansi.contains("function tokenizeAnsiWithTheme"));
        assert!(ansi.contains("function createAnsiSequenceParser"));
        assert!(!ansi.contains("markers are missing"));
        assert!(LANGUAGES.iter().any(|(path, _)| *path == "/@shikijs/langs/dist/rust.mjs"));
        assert!(asset("/private").is_none());
    }
}
