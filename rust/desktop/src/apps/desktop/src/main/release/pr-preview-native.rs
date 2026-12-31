use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

pub const NATIVE_PREVIEW_PROTOCOL: u64 = 1;
pub const NATIVE_MANIFEST: &str = "gpui-manifest.json";
pub const NATIVE_MAX_FILES: usize = 20_000;
pub const NATIVE_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const NATIVE_TARGETS: &[&str] = &["win32-x64", "darwin-arm64", "darwin-x64", "linux-x64"];
pub const NATIVE_REPOSITORY: &str = "MoonshotAI/kimi-code";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePreviewFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub executable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePreviewManifest {
    pub pr: u64,
    pub commit_sha: String,
    pub branch: String,
    pub title: Option<String>,
    pub built_at: String,
    pub desktop_version: String,
    pub target: String,
    pub frontend: String,
    pub backend: String,
    pub resources: String,
    pub web_assets: String,
    pub files: Vec<NativePreviewFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedNativePreview {
    pub root: PathBuf,
    pub manifest: NativePreviewManifest,
    pub manifest_sha256: String,
    pub frontend: PathBuf,
    pub backend: PathBuf,
    pub resources: PathBuf,
    pub web_assets: PathBuf,
}

pub fn native_target() -> String {
    format!("{}-{}", super::pr_preview_runtime::native_preview_platform(), super::pr_preview_runtime::native_preview_arch())
}

pub fn native_package_name(target: &str) -> Result<String, String> {
    if !NATIVE_TARGETS.contains(&target) { return Err(format!("Unsupported GPUI preview target: {target}")); }
    Ok(format!("@moonshot-ai/kimi-code-desktop-gpui-{target}-preview"))
}

pub fn native_package_url(target: &str, sha: &str) -> Result<String, String> {
    if !valid_hex(sha, 40) { return Err("Invalid native preview commit SHA".into()); }
    Ok(format!("https://pkg.pr.new/{NATIVE_REPOSITORY}/{}@{sha}", native_package_name(target)?))
}

pub fn valid_hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn safe_native_path(value: &str) -> Result<&str, String> {
    if value.is_empty() || value.len() > 2048 || value.chars().any(|ch| ch.is_control() || "\\:*?\"<>|".contains(ch))
        || value.split('/').any(|part| {
            let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
            part.is_empty() || part == "." || part == ".." || part.ends_with(['.', ' '])
                || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && matches!(stem.as_bytes()[3], b'1'..=b'9'))
        })
        || !Path::new(value).components().all(|component| matches!(component, Component::Normal(_))) {
        return Err(format!("Unsafe native preview path: {value}"));
    }
    Ok(value)
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value.get(key).and_then(Value::as_str).filter(|value| !value.is_empty())
        .ok_or_else(|| format!("Missing native preview field: {key}"))
}

pub fn parse_native_manifest(value: &Value) -> Result<NativePreviewManifest, String> {
    if value.get("schemaVersion").and_then(Value::as_u64) != Some(1)
        || string(value, "runtime")? != "gpui"
        || value.get("launcherProtocol").and_then(Value::as_u64) != Some(NATIVE_PREVIEW_PROTOCOL)
        || string(value, "repo")? != NATIVE_REPOSITORY || string(value, "headRepo")? != NATIVE_REPOSITORY {
        return Err("Unsupported native preview manifest, runtime, repository or launcher protocol".into());
    }
    let target = string(value, "target")?;
    native_package_name(target)?;
    let commit_sha = string(value, "commitSha")?;
    if !valid_hex(commit_sha, 40) { return Err("Invalid native preview commit SHA".into()); }
    let pr = value.get("pr").and_then(Value::as_u64).filter(|pr| *pr > 0).ok_or("Invalid native preview PR")?;
    let frontend = safe_native_path(string(value, "frontend")?)?.to_string();
    let backend = safe_native_path(string(value, "backend")?)?.to_string();
    let resources = safe_native_path(string(value, "resources")?)?.to_string();
    let web_assets = safe_native_path(string(value, "webAssets")?)?.to_string();
    let expected_frontend = if target.starts_with("win32-") { "kimi-desktop.exe" } else { "kimi-desktop" };
    let expected_backend = if target.starts_with("win32-") { "backend/kimi-desktop-backend.exe" } else { "backend/kimi-desktop-backend" };
    if frontend != expected_frontend || backend != expected_backend || resources != "assets" || web_assets != "web" {
        return Err("Native preview entry paths do not match the platform layout".into());
    }
    let entries = value.get("files").and_then(Value::as_array).filter(|entries| !entries.is_empty() && entries.len() <= NATIVE_MAX_FILES)
        .ok_or("Invalid native preview file inventory")?;
    let mut files = Vec::new();
    let mut names = BTreeSet::new();
    let mut total = 0_u64;
    for entry in entries {
        let path = safe_native_path(string(entry, "path")?)?.to_string();
        let sha256 = string(entry, "sha256")?.to_string();
        let size = entry.get("size").and_then(Value::as_u64).ok_or("Invalid native file size")?;
        let executable = entry.get("executable").and_then(Value::as_bool).ok_or("Missing native executable flag")?;
        if path == NATIVE_MANIFEST || !names.insert(path.to_lowercase()) || !valid_hex(&sha256, 64) {
            return Err("Duplicate, reserved or unhashed native preview file".into());
        }
        total = total.checked_add(size).filter(|total| *total <= NATIVE_MAX_BYTES).ok_or("Native preview exceeds size limit")?;
        files.push(NativePreviewFile { path, sha256, size, executable });
    }
    if !files.iter().any(|file| file.path == frontend && file.executable)
        || !files.iter().any(|file| file.path == backend && file.executable)
        || !files.iter().any(|file| file.path.starts_with("assets/"))
        || !files.iter().any(|file| file.path == "web/index.html") {
        return Err("Native preview is missing its frontend, backend, GPUI resources or web root".into());
    }
    if target.starts_with("darwin-") && !files.iter().any(|file| file.path == "native/clamshell-tool/clamshell-tool" && file.executable) {
        return Err("Native macOS preview is missing its executable clamshell-tool helper".into());
    }
    Ok(NativePreviewManifest {
        pr, commit_sha: commit_sha.into(), branch: string(value, "branch")?.into(),
        title: value.get("title").and_then(Value::as_str).map(str::to_string),
        built_at: string(value, "builtAt")?.into(), desktop_version: string(value, "desktopVersion")?.into(),
        target: target.into(), frontend, backend, resources, web_assets, files,
    })
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 { break; }
        digest.update(&buffer[..count]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

pub fn verify_native_machine(path: &Path, target: &str) -> Result<(), String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut header = [0_u8; 4096];
    let count = file.read(&mut header).map_err(|error| error.to_string())?;
    let bytes = &header[..count];
    let valid = if target == "win32-x64" && bytes.starts_with(b"MZ") && count >= 64 {
        let offset = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
        bytes.get(offset..offset + 6).is_some_and(|pe| pe[..4] == *b"PE\0\0" && pe[4..6] == [0x64, 0x86])
    } else if target == "linux-x64" && count >= 20 {
        bytes[..6] == [0x7f, b'E', b'L', b'F', 2, 1] && bytes[18..20] == [62, 0]
    } else if target.starts_with("darwin-") && count >= 8 {
        let expected_cpu = if target == "darwin-arm64" { 0x0100000c } else { 0x01000007 };
        let cpu = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if bytes[..4] == [0xcf, 0xfa, 0xed, 0xfe] { cpu == expected_cpu }
        else if bytes[..4] == [0xca, 0xfe, 0xba, 0xbe] || bytes[..4] == [0xca, 0xfe, 0xba, 0xbf] {
            let wide = bytes[3] == 0xbf;
            let stride = if wide { 32 } else { 20 };
            let architectures = u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
            if architectures == 0 || architectures > 64 || 8 + architectures * stride > count { false }
            else {
                let mut matching = None;
                let size = file.metadata().map_err(|error| error.to_string())?.len();
                for index in 0..architectures {
                    let entry = &bytes[8 + index * stride..8 + (index + 1) * stride];
                    if u32::from_be_bytes(entry[..4].try_into().unwrap()) != expected_cpu { continue; }
                    let offset = if wide { u64::from_be_bytes(entry[8..16].try_into().unwrap()) } else { u32::from_be_bytes(entry[8..12].try_into().unwrap()) as u64 };
                    let length = if wide { u64::from_be_bytes(entry[16..24].try_into().unwrap()) } else { u32::from_be_bytes(entry[12..16].try_into().unwrap()) as u64 };
                    if matching.is_some() || length < 8 || offset < (8 + architectures * stride) as u64 || offset.checked_add(length).is_none_or(|end| end > size) { return Err("Invalid or ambiguous universal native executable slice".into()); }
                    matching = Some(offset);
                }
                if let Some(offset) = matching {
                    file.seek(SeekFrom::Start(offset)).map_err(|error| error.to_string())?;
                    let mut slice = [0; 8];
                    file.read_exact(&mut slice).map_err(|error| error.to_string())?;
                    slice[..4] == [0xcf, 0xfa, 0xed, 0xfe] && u32::from_le_bytes(slice[4..8].try_into().unwrap()) == expected_cpu
                } else { false }
            }
        } else { false }
    } else { false };
    if valid { Ok(()) } else { Err(format!("Native executable has the wrong format or machine for {target}: {}", path.display())) }
}

fn inventory(root: &Path, directory: &Path, found: &mut BTreeSet<String>, visited: &mut usize, depth: usize) -> Result<(), String> {
    if depth > 64 { return Err("Native preview directory nesting exceeds limit".into()); }
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        *visited += 1;
        if *visited > NATIVE_MAX_FILES { return Err("Native preview inventory exceeds limit".into()); }
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() { return Err("Native preview contains a symbolic link".into()); }
        if metadata.is_dir() { inventory(root, &path, found, visited, depth + 1)?; }
        else if metadata.is_file() {
            let relative = path.strip_prefix(root).map_err(|error| error.to_string())?.to_str().ok_or("Non-Unicode preview path")?.replace('\\', "/");
            safe_native_path(&relative)?;
            found.insert(relative);
        } else { return Err("Native preview contains a special file".into()); }
    }
    Ok(())
}

pub fn verify_native_bundle(root: &Path, expected_hash: &str, target: &str, pr: u64, sha: &str) -> Result<VerifiedNativePreview, String> {
    if !valid_hex(expected_hash, 64) || fs::symlink_metadata(root).map_err(|error| error.to_string())?.file_type().is_symlink() {
        return Err("Invalid native preview root or trusted manifest digest".into());
    }
    for ancestor in root.ancestors() {
        if fs::symlink_metadata(ancestor).map_err(|error| error.to_string())?.file_type().is_symlink() { return Err("Native preview cache has a symbolic link ancestor".into()); }
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let mut actual = BTreeSet::new();
    inventory(&root, &root, &mut actual, &mut 0, 0)?;
    let manifest_path = root.join(NATIVE_MANIFEST);
    let metadata = fs::symlink_metadata(&manifest_path).map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > 8 * 1024 * 1024 { return Err("Native preview manifest is missing or too large".into()); }
    if sha256_file(&manifest_path)? != expected_hash { return Err("Native preview manifest does not match the trusted CI digest".into()); }
    let value: Value = serde_json::from_slice(&fs::read(&manifest_path).map_err(|error| error.to_string())?).map_err(|error| error.to_string())?;
    let manifest = parse_native_manifest(&value)?;
    if manifest.target != target || manifest.pr != pr || manifest.commit_sha != sha { return Err("Native preview target, PR or commit identity mismatch".into()); }
    let mut expected: BTreeSet<String> = manifest.files.iter().map(|file| file.path.clone()).collect();
    expected.insert(NATIVE_MANIFEST.into());
    expected.insert("package.json".into());
    actual.remove("package.json");
    expected.remove("package.json");
    if actual != expected { return Err("Native preview contains missing or unlisted files".into()); }
    for file in &manifest.files {
        let path = root.join(&file.path);
        let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if !metadata.is_file() || metadata.len() != file.size || sha256_file(&path)? != file.sha256 { return Err(format!("Native preview file verification failed: {}", file.path)); }
        #[cfg(unix)]
        if file.executable {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).map_err(|error| error.to_string())?;
        }
    }
    let frontend = root.join(&manifest.frontend);
    let backend = root.join(&manifest.backend);
    verify_native_machine(&frontend, target)?;
    verify_native_machine(&backend, target)?;
    if target.starts_with("darwin-") { verify_native_machine(&root.join("native/clamshell-tool/clamshell-tool"), target)?; }
    Ok(VerifiedNativePreview { resources: root.join(&manifest.resources), web_assets: root.join(&manifest.web_assets), root, manifest, manifest_sha256: expected_hash.into(), frontend, backend })
}

pub fn trusted_native_status(statuses: &Value, target: &str, sha: &str) -> Result<String, String> {
    let url = native_package_url(target, sha)?;
    let context = format!("gpui-preview/{target}");
    let status = statuses.as_array().ok_or("Invalid native preview CI status response")?.iter()
        .find(|status| status.get("context").and_then(Value::as_str) == Some(&context))
        .ok_or("The GPUI preview has no published CI integrity status")?;
    let description = status.get("description").and_then(Value::as_str).unwrap_or("");
    let digest = description.strip_prefix("sha256:").filter(|digest| valid_hex(digest, 64)).ok_or("Native preview CI status is missing its integrity digest")?;
    if status.get("state").and_then(Value::as_str) != Some("success")
        || status.pointer("/creator/login").and_then(Value::as_str) != Some("github-actions[bot]")
        || status.get("target_url").and_then(Value::as_str) != Some(&url) {
        return Err("Native preview CI status is unsuccessful or has an untrusted publisher or URL".into());
    }
    Ok(digest.into())
}

pub fn native_bundle_dir(user_data: &str, sha: &str) -> Result<PathBuf, String> {
    if !valid_hex(sha, 40) { return Err("Invalid native preview cache SHA".into()); }
    Ok(super::pr_preview_state::pr_preview_root_dir(user_data).join("gpui-bundles").join(sha))
}

pub fn selected_native_bundle(user_data: &str) -> Result<Option<VerifiedNativePreview>, String> {
    let state = super::pr_preview_state::read_persisted_pr_preview_state(user_data);
    let Some(active) = crate::apps::desktop::src::shared::pr_preview::as_pr_preview_active_info(&state["active"]) else { return Ok(None); };
    let native = state.get("native").ok_or("The selected preview has no native integrity record")?;
    let hash = string(native, "manifestSha256")?;
    let target = string(native, "target")?;
    if target != native_target() { return Err("Selected native preview targets another platform".into()); }
    verify_native_bundle(&native_bundle_dir(user_data, &active.commit_sha)?, hash, target, active.pr, &active.commit_sha).map(Some)
}

pub fn native_selection_record(bundle: &VerifiedNativePreview) -> Value {
    json!({ "target": bundle.manifest.target, "manifestSha256": bundle.manifest_sha256 })
}

#[cfg(test)]
#[path = "pr-preview-native-fixtures.rs"]
pub(crate) mod fixtures;

#[cfg(test)]
mod tests {
    use super::*;
    use fixtures::{Fixture, SHA, write_bundle};

    #[core::prelude::v1::test]
    fn native_pr_preview_validates_complete_payload_on_all_platforms() {
        let fixture = Fixture::new();
        for target in NATIVE_TARGETS {
            let root = fixture.0.join(target);
            let (_, hash) = write_bundle(&root,target,SHA,None);
            let bundle = verify_native_bundle(&root,&hash,target,42,SHA).unwrap();
            assert_eq!(bundle.manifest.files.len(), if target.starts_with("darwin-") { 5 } else { 4 });
            assert_eq!(bundle.web_assets,root.join("web"));
            assert_eq!(bundle.resources,root.join("assets"));
            assert_eq!(native_selection_record(&bundle),json!({"target":target,"manifestSha256":hash}));
            assert!(verify_native_bundle(&root,&"0".repeat(64),target,42,SHA).is_err());
            assert!(verify_native_bundle(&root,&hash,target,43,SHA).is_err());
            assert!(verify_native_bundle(&root,&hash,target,42,&"1".repeat(40)).is_err());
            fs::write(root.join("assets/index.html"),b"tampered").unwrap();
            assert!(verify_native_bundle(&root,&hash,target,42,SHA).is_err());
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_rejects_incomplete_or_ambiguous_inventories() {
        let fixture = Fixture::new();
        let (manifest,hash) = write_bundle(&fixture.0,"win32-x64",SHA,None);
        for path in ["../escape","/root","C:/windows","assets//file","assets/./file","assets/../file","assets/NUL.txt","assets/COM1","assets/trailing.","assets/a\\b","assets/a:stream","assets/a\0b"] {
            assert!(safe_native_path(path).is_err(),"{path:?}");
        }
        let mut duplicate = manifest.clone();
        let mut entry = duplicate["files"][2].clone();
        entry["path"] = json!("ASSETS/INDEX.HTML");
        duplicate["files"].as_array_mut().unwrap().push(entry);
        assert!(parse_native_manifest(&duplicate).is_err());
        for (field,value) in [("runtime",json!("electron")),("headRepo",json!("fork/repo")),("launcherProtocol",json!(2)),("commitSha",json!("main")),("resources",json!("../assets")),("webAssets",json!("../web")),("webAssets",json!("assets"))] {
            let mut invalid = manifest.clone();
            invalid[field] = value;
            assert!(parse_native_manifest(&invalid).is_err(),"{field}");
        }
        let mut missing_web = manifest.clone();
        missing_web["files"].as_array_mut().unwrap().retain(|entry| entry["path"] != "web/index.html");
        assert!(parse_native_manifest(&missing_web).is_err());
        fs::write(fixture.0.join("extra.dll"),b"unlisted").unwrap();
        assert!(verify_native_bundle(&fixture.0,&hash,"win32-x64",42,SHA).is_err());
        fs::remove_file(fixture.0.join("extra.dll")).unwrap();
        fs::write(fixture.0.join("kimi-desktop.exe"),fixtures::executable("linux-x64")).unwrap();
        let mut wrong_machine = manifest;
        wrong_machine["files"][0]["sha256"] = json!(sha256_file(&fixture.0.join("kimi-desktop.exe")).unwrap());
        fs::write(fixture.0.join(NATIVE_MANIFEST),serde_json::to_vec(&wrong_machine).unwrap()).unwrap();
        let hash = sha256_file(&fixture.0.join(NATIVE_MANIFEST)).unwrap();
        assert!(verify_native_bundle(&fixture.0,&hash,"win32-x64",42,SHA).unwrap_err().contains("format or machine"));
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_requires_mac_helper_and_verifies_universal_slices() {
        let fixture = Fixture::new();
        let (manifest, _) = write_bundle(&fixture.0, "darwin-arm64", SHA, None);
        let mut missing = manifest.clone();
        missing["files"].as_array_mut().unwrap().retain(|entry| entry["path"] != "native/clamshell-tool/clamshell-tool");
        assert!(parse_native_manifest(&missing).unwrap_err().contains("clamshell-tool"));
        let mut disabled = manifest;
        disabled["files"].as_array_mut().unwrap().iter_mut().find(|entry| entry["path"] == "native/clamshell-tool/clamshell-tool").unwrap()["executable"] = json!(false);
        assert!(parse_native_manifest(&disabled).is_err());
        let mut universal = vec![0_u8; 768];
        universal[..4].copy_from_slice(&0xcafebabe_u32.to_be_bytes());
        universal[4..8].copy_from_slice(&2_u32.to_be_bytes());
        for (index, target) in ["darwin-arm64", "darwin-x64"].iter().enumerate() {
            let base = 8 + index * 20;
            let cpu = if *target == "darwin-arm64" { 0x0100000c_u32 } else { 0x01000007_u32 };
            let offset = 256 + index * 256;
            universal[base..base + 4].copy_from_slice(&cpu.to_be_bytes());
            universal[base + 8..base + 12].copy_from_slice(&(offset as u32).to_be_bytes());
            universal[base + 12..base + 16].copy_from_slice(&256_u32.to_be_bytes());
            universal[offset..offset + 256].copy_from_slice(&fixtures::executable(target));
        }
        let path = fixture.0.join("universal-helper");
        fs::write(&path, &universal).unwrap();
        assert!(verify_native_machine(&path, "darwin-arm64").is_ok());
        assert!(verify_native_machine(&path, "darwin-x64").is_ok());
        universal[256..260].fill(0);
        fs::write(&path, universal).unwrap();
        assert!(verify_native_machine(&path, "darwin-arm64").is_err());
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_accepts_only_exact_trusted_ci_status() {
        let target = "win32-x64";
        let digest = "a".repeat(64);
        let good = json!({"context":"gpui-preview/win32-x64","state":"success","creator":{"login":"github-actions[bot]"},"description":format!("sha256:{digest}"),"target_url":native_package_url(target,SHA).unwrap()});
        assert_eq!(trusted_native_status(&json!([good.clone()]),target,SHA).unwrap(),digest);
        for (field,value) in [("state",json!("pending")),("creator",json!({"login":"someone"})),("target_url",json!("https://untrusted.example/native")),("description",json!("sha256:bad"))] {
            let mut invalid = good.clone();
            invalid[field] = value;
            assert!(trusted_native_status(&json!([invalid,good.clone()]),target,SHA).is_err(),"{field}");
        }
        assert!(trusted_native_status(&json!([good]),"linux-x64",SHA).is_err());
        assert!(native_package_url(target,"main").is_err());
        assert!(native_package_name("linux-arm64").is_err());
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_revalidates_persisted_selection_before_execution() {
        let fixture = Fixture::new();
        let user_data = fixture.0.to_str().unwrap();
        let target = native_target();
        let root = native_bundle_dir(user_data,SHA).unwrap();
        let (_,hash) = write_bundle(&root,&target,SHA,None);
        let selected = fixtures::selected_state(&target,SHA,&hash);
        super::super::pr_preview_state::write_persisted_pr_preview_state(user_data,&selected).unwrap();
        assert_eq!(selected_native_bundle(user_data).unwrap().unwrap().root,root.canonicalize().unwrap());
        fs::write(root.join("assets/index.html"),b"corrupt").unwrap();
        assert!(selected_native_bundle(user_data).is_err());
    }

    #[cfg(unix)]
    #[core::prelude::v1::test]
    fn native_pr_preview_rejects_symbolic_link_payloads_and_roots() {
        let fixture = Fixture::new();
        let root = fixture.0.join("real");
        let (_,hash) = write_bundle(&root,"linux-x64",SHA,None);
        let link = fixture.0.join("linked");
        std::os::unix::fs::symlink(&root,&link).unwrap();
        assert!(verify_native_bundle(&link,&hash,"linux-x64",42,SHA).is_err());
        fs::remove_file(root.join("assets/index.html")).unwrap();
        std::os::unix::fs::symlink(root.join("gpui-manifest.json"),root.join("assets/index.html")).unwrap();
        assert!(verify_native_bundle(&root,&hash,"linux-x64",42,SHA).is_err());
    }
}
