use super::*;
use std::collections::HashMap;

struct Spec {
    suffixes: &'static [&'static str],
    app_path: Option<&'static str>,
    install_keys: &'static [(&'static str, &'static str)],
    executable: &'static str,
    path_probes: &'static [(&'static str, &'static str)],
    direct_local: bool,
}

fn spec(id: OpenInAppId) -> Option<Spec> {
    let (suffixes, app_path, install_keys, executable, path_probes, direct_local): (&'static [&'static str], Option<&'static str>, &'static [(&'static str, &'static str)], &'static str, &'static [(&'static str, &'static str)], bool) = match id {
        OpenInAppId::Typora => (&[r"Typora\Typora.exe"], Some("Typora.exe"), &[], "Typora.exe", &[("Typora.exe", "Typora.exe")], false),
        OpenInAppId::Vscode => (&[r"Microsoft VS Code\Code.exe"], Some("Code.exe"), &[(r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{F8A2A208-72B3-4D61-95FC-8A65D340689B}_is1", "InstallLocation"), (r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{EA457B21-F73E-494C-ACAB-524FDE069978}_is1", "InstallLocation")], "Code.exe", &[("code.cmd", r"..\Code.exe")], false),
        OpenInAppId::VscodeInsiders => (&[r"Microsoft VS Code Insiders\Code - Insiders.exe"], Some("Code - Insiders.exe"), &[(r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{C26E74D1-022E-4238-8B9D-5E6714DE1650}_is1", "InstallLocation"), (r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{1287CAD5-7C8D-410D-88B9-0D1EE4A83FF2}_is1", "InstallLocation")], "Code - Insiders.exe", &[("code-insiders.cmd", r"..\Code - Insiders.exe")], false),
        OpenInAppId::Cursor => (&[r"cursor\Cursor.exe", r"Cursor\Cursor.exe"], Some("Cursor.exe"), &[], "Cursor.exe", &[("cursor.cmd", r"..\Cursor.exe")], false),
        OpenInAppId::Zed => (&[r"Zed\Zed.exe"], None, &[], "Zed.exe", &[("zed.exe", "zed.exe")], false),
        OpenInAppId::GitBash => (&[r"Git\git-bash.exe"], None, &[(r"HKCU\SOFTWARE\GitForWindows", "InstallPath"), (r"HKLM\SOFTWARE\GitForWindows", "InstallPath")], "git-bash.exe", &[("git-bash.exe", "git-bash.exe"), ("git.exe", r"..\git-bash.exe")], false),
        OpenInAppId::Chrome => (&[r"Google\Chrome\Application\chrome.exe"], None, &[], "chrome.exe", &[], true),
        OpenInAppId::Edge => (&[r"Microsoft\Edge\Application\msedge.exe"], None, &[], "msedge.exe", &[], true),
        OpenInAppId::Firefox => (&[r"Mozilla Firefox\firefox.exe"], None, &[], "firefox.exe", &[], true),
        OpenInAppId::Brave => (&[r"BraveSoftware\Brave-Browser\Application\brave.exe"], None, &[], "brave.exe", &[], true),
        _ => return None,
    };
    Some(Spec { suffixes, app_path, install_keys, executable, path_probes, direct_local })
}

pub(super) fn label(id: OpenInAppId) -> &'static str {
    match id {
        OpenInAppId::Typora => "Typora", OpenInAppId::Vscode => "VS Code", OpenInAppId::VscodeInsiders => "VS Code Insiders",
        OpenInAppId::Cursor => "Cursor", OpenInAppId::Zed => "Zed", OpenInAppId::Explorer => "File Explorer",
        OpenInAppId::WindowsTerminal => "Terminal", OpenInAppId::GitBash => "Git Bash", OpenInAppId::Chrome => "Chrome",
        OpenInAppId::Edge => "Edge", OpenInAppId::Firefox => "Firefox", OpenInAppId::Brave => "Brave", _ => "Application",
    }
}

pub(super) fn resolve(id: OpenInAppId, env: &HashMap<String, String>, exists: &impl Fn(&Path) -> bool, query: &impl Fn(&str, Option<&str>) -> Option<String>) -> Option<PathBuf> {
    if id == OpenInAppId::Explorer { return Some("explorer.exe".into()); }
    if id == OpenInAppId::WindowsTerminal {
        let mut candidates = env.get("LOCALAPPDATA").map(|base| vec![Path::new(base).join("Microsoft/WindowsApps/wt.exe")]).unwrap_or_default();
        candidates.extend(path_exe_candidates(env, "wt.exe"));
        return Some(candidates.into_iter().find(|path| exists(path)).unwrap_or_else(|| Path::new(env.get("SystemRoot").map(String::as_str).unwrap_or(r"C:\Windows")).join("System32/WindowsPowerShell/v1.0/powershell.exe")));
    }
    let spec = spec(id)?;
    let mut fixed = Vec::new();
    if spec.direct_local {
        if let Some(local) = env.get("LOCALAPPDATA") { fixed.extend(spec.suffixes.iter().map(|suffix| Path::new(local).join(suffix))); }
    }
    fixed.extend(editor_exe_candidates(env, spec.suffixes));
    if let Some(path) = fixed.into_iter().find(|path| exists(path)) { return Some(path); }
    if let Some(exe) = spec.app_path {
        for hive in ["HKCU", "HKLM"] {
            let key = format!(r"{hive}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
            if let Some(path) = query(&key, None).map(|value| PathBuf::from(expand_windows_env_vars(&value, env))).filter(|path| exists(path)) { return Some(path); }
        }
    }
    for (key, value) in spec.install_keys {
        if let Some(path) = query(key, Some(value)).map(|value| PathBuf::from(expand_windows_env_vars(&value, env)).join(spec.executable)).filter(|path| exists(path)) { return Some(path); }
    }
    for (probe, executable) in spec.path_probes {
        for probe_path in path_exe_candidates(env, probe) {
            if !exists(&probe_path) { continue; }
            if let Some(path) = probe_path.parent().map(|parent| parent.join(executable)).filter(|path| exists(path)) { return Some(path); }
        }
    }
    None
}

pub(super) const BASE: &[OpenInAppId] = &[OpenInAppId::Vscode, OpenInAppId::VscodeInsiders, OpenInAppId::Cursor, OpenInAppId::Zed, OpenInAppId::Explorer, OpenInAppId::WindowsTerminal, OpenInAppId::GitBash];
pub(super) const BROWSERS: &[OpenInAppId] = &[OpenInAppId::Chrome, OpenInAppId::Edge, OpenInAppId::Firefox, OpenInAppId::Brave];

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn native_windows_open_in_prefers_fixed_installations_to_registry() {
        let env = HashMap::from([("LOCALAPPDATA".into(), "local".into()), ("ProgramFiles".into(), "programs".into())]);
        let fixed = Path::new("local").join("Programs").join(r"Microsoft VS Code\Code.exe");
        let resolved = resolve(OpenInAppId::Vscode, &env, &|candidate| candidate == fixed, &|_, _| panic!("A fixed installation must avoid registry queries"));
        assert_eq!(resolved, Some(fixed));
    }

    #[core::prelude::v1::test]
    fn native_windows_open_in_resolves_machine_app_paths_and_uninstall_location() {
        let env = HashMap::from([("LOCALAPPDATA".into(), "local".into())]);
        let app_path = PathBuf::from("local/custom/Code.exe");
        assert_eq!(resolve(OpenInAppId::Vscode, &env, &|candidate| candidate == app_path, &|key, value| {
            (key == r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\Code.exe" && value.is_none()).then(|| "%localappdata%/custom/Code.exe".into())
        }), Some(app_path));
        let installation = Path::new("machine-install").join("Code.exe");
        assert_eq!(resolve(OpenInAppId::Vscode, &env, &|candidate| candidate == installation, &|key, value| {
            (key == r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{EA457B21-F73E-494C-ACAB-524FDE069978}_is1" && value == Some("InstallLocation")).then(|| "machine-install".into())
        }), Some(installation));
    }

    #[core::prelude::v1::test]
    fn native_windows_open_in_resolves_path_commands_and_git_install_keys() {
        let env = HashMap::from([("Path".into(), "first;second".into())]);
        let probe = Path::new("second").join("code.cmd");
        let executable = Path::new("second").join(r"..\Code.exe");
        assert_eq!(resolve(OpenInAppId::Vscode, &env, &|candidate| candidate == probe || candidate == executable, &|_, _| None), Some(executable));
        let git = Path::new("git-install").join("git-bash.exe");
        assert_eq!(resolve(OpenInAppId::GitBash, &env, &|candidate| candidate == git, &|key, value| {
            (key == r"HKCU\SOFTWARE\GitForWindows" && value == Some("InstallPath")).then(|| "git-install".into())
        }), Some(git));
    }

    #[core::prelude::v1::test]
    fn native_windows_terminal_uses_alias_then_powershell_with_system_root() {
        let env = HashMap::from([("LOCALAPPDATA".into(), "local".into()), ("SystemRoot".into(), "windows".into())]);
        let alias = Path::new("local").join("Microsoft/WindowsApps/wt.exe");
        assert_eq!(resolve(OpenInAppId::WindowsTerminal, &env, &|candidate| candidate == alias, &|_, _| None), Some(alias));
        assert_eq!(resolve(OpenInAppId::WindowsTerminal, &env, &|_| false, &|_, _| None), Some(Path::new("windows").join("System32/WindowsPowerShell/v1.0/powershell.exe")));
    }
}

