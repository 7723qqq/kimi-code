fn main() {
    bundled_fonts();
    println!("cargo:rerun-if-env-changed=KIMI_DESKTOP_BUILD_VERSION");
    let version = std::env::var("KIMI_DESKTOP_BUILD_VERSION").unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").expect("Cargo package version is missing"));
    assert!(!version.is_empty() && version.len() <= 128 && version.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+')), "Invalid native desktop build version");
    println!("cargo:rustc-env=KIMI_DESKTOP_BUILD_VERSION={version}");
    #[cfg(windows)]
    windows_resources(&version);
}

fn bundled_fonts() {
    use std::{env, fs, path::PathBuf};
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory is missing"));
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory is missing"));
    let mut fonts = String::from("&[\n");
    let mut licenses = String::from("&[\n");
    for (package, family) in [("schibsted-grotesk", "Schibsted Grotesk Variable"), ("noto-sans-sc", "Noto Sans SC Variable"), ("jetbrains-mono", "JetBrains Mono Variable")] {
        let directory = root.join("../../node_modules/@fontsource-variable").join(package);
        let license = directory.join("LICENSE");
        println!("cargo:rerun-if-changed={}", license.display());
        let notice = fs::read_to_string(&license).unwrap_or_else(|error| panic!("Fontsource {package} license is missing; run bun install: {error}"));
        licenses.push_str(&format!("({family:?}, {notice:?}),\n"));
        let files = directory.join("files");
        println!("cargo:rerun-if-changed={}", files.display());
        let mut paths = fs::read_dir(&files).unwrap_or_else(|error| panic!("Fontsource {package} is missing; run bun install: {error}"))
            .map(|entry| entry.expect("Cannot read Fontsource file").path()).filter(|path| path.extension().is_some_and(|extension| extension == "woff2")).collect::<Vec<_>>();
        paths.sort();
        assert!(!paths.is_empty(), "Fontsource {package} has no WOFF2 assets");
        for (index, path) in paths.iter().enumerate() {
            println!("cargo:rerun-if-changed={}", path.display());
            let destination = output.join(format!("{package}-{index}.ttf"));
            let input = fs::read(path).expect("Cannot read bundled WOFF2 font");
            let decoded = wuff::decompress_woff2(&input).unwrap_or_else(|error| panic!("Decode {}: {error:?}", path.display()));
            if fs::read(&destination).ok().as_deref() != Some(decoded.as_slice()) { fs::write(&destination, decoded).expect("Cannot write decoded bundled font"); }
            fonts.push_str(&format!("({family:?}, include_bytes!({:?}).as_slice()),\n", destination.to_string_lossy()));
        }
    }
    fonts.push_str("]\n"); licenses.push_str("]\n");
    fs::write(output.join("native-fonts.rs"), fonts).expect("Cannot write native font resource table");
    fs::write(output.join("native-font-licenses.rs"), licenses).expect("Cannot write native font license table");
}

#[cfg(windows)]
fn windows_resources(version: &str) {
    use std::{env, fs, path::PathBuf, process::Command};
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory is missing"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory is missing"));
    let channel = if version.contains("-canary.") { "-canary" } else if version.contains("-preview.") { "-preview" } else { "" };
    let name = if channel == "-canary" { "Kimi Code Canary" } else if channel == "-preview" { "Kimi Code Preview" } else { "Kimi Code" };
    let icon = root.join(format!("../../apps/desktop/build/icon{channel}.ico")).canonicalize().expect("Native application icon is missing");
    println!("cargo:rerun-if-changed={}", icon.display());
    let mut numbers = version.split(['-', '+']).next().unwrap_or(version).split('.').map(|part| part.parse::<u16>().expect("Native Windows version exceeds VERSIONINFO bounds")).collect::<Vec<_>>();
    assert_eq!(numbers.len(), 3, "Native Windows version must contain major.minor.patch");
    numbers.push(0);
    let numeric = numbers.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    let manifest = out.join("kimi-desktop.manifest");
    fs::write(&manifest, r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency><trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo></assembly>"#).expect("Cannot write native Windows manifest");
    let quote = |path: &std::path::Path| path.to_string_lossy().trim_start_matches("\\\\?\\").replace('\\', "\\\\").replace('"', "\\\"");
    let source = out.join("kimi-desktop.rc");
    fs::write(&source, format!(r#"#pragma code_page(65001)
1 ICON "{}"
1 24 "{}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Moonshot AI\0"
      VALUE "FileDescription", "{name}\0"
      VALUE "FileVersion", "{version}\0"
      VALUE "InternalName", "kimi-code{channel}\0"
      VALUE "OriginalFilename", "kimi-code{channel}.exe\0"
      VALUE "ProductName", "{name}\0"
      VALUE "ProductVersion", "{version}\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#, quote(&icon), quote(&manifest))).expect("Cannot write native Windows resources");
    println!("cargo:rerun-if-env-changed=RC");
    let compiler = windows_resource_compiler();
    let resource = out.join("kimi-desktop.res");
    let status = Command::new(compiler).arg("/nologo").arg("/fo").arg(&resource).arg(&source).status().expect("Windows SDK resource compiler is required; run from a Visual Studio developer environment or set RC");
    assert!(status.success(), "Windows SDK resource compilation failed");
    println!("cargo:rustc-link-arg-bin=kimi-desktop={}", resource.display());
}


#[cfg(windows)]
fn windows_resource_compiler() -> std::ffi::OsString {
    use std::{env, path::PathBuf};
    for key in ["RC", "WindowsSdkVerBinPath", "WindowsSdkDir", "ProgramFiles(x86)"] { println!("cargo:rerun-if-env-changed={key}"); }
    if let Some(compiler) = env::var_os("RC").filter(|value| !value.is_empty()) { return compiler; }
    if let Some(path) = env::var_os("PATH").and_then(|path| env::split_paths(&path).map(|directory| directory.join("rc.exe")).find(|path| path.is_file())) { return path.into_os_string(); }
    let arch = if env::consts::ARCH == "aarch64" { "arm64" } else { "x64" };
    if let Some(path) = env::var_os("WindowsSdkVerBinPath").map(PathBuf::from).map(|path| path.join(arch).join("rc.exe")).filter(|path| path.is_file()) { return path.into_os_string(); }
    let roots = env::var_os("WindowsSdkDir").map(|path| PathBuf::from(path).join("bin")).into_iter()
        .chain(env::var_os("ProgramFiles(x86)").map(|path| PathBuf::from(path).join("Windows Kits/10/bin")));
    for root in roots {
        let mut versions = std::fs::read_dir(root).into_iter().flatten().filter_map(Result::ok).map(|entry| entry.path()).collect::<Vec<_>>();
        versions.sort_by_key(|path| std::cmp::Reverse(path.file_name().and_then(|name| name.to_str()).unwrap_or("").split('.').filter_map(|part| part.parse::<u32>().ok()).collect::<Vec<_>>()));
        if let Some(path) = versions.into_iter().map(|path| path.join(arch).join("rc.exe")).find(|path| path.is_file()) { return path.into_os_string(); }
    }
    "rc.exe".into()
}
