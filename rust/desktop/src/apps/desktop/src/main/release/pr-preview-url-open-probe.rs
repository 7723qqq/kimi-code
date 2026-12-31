use super::*;
use crate::app::lifecycle::{next_native_launch_effect, LaunchActionRequest, NativeLaunchEffect};

const SWITCH: &str = "--native-url-open-probe";

pub(super) fn entry() -> Option<ExitCode> {
    if std::env::args().nth(1).as_deref() != Some(SWITCH) { return None; }
    let result = (|| {
        let root = PathBuf::from(std::env::args_os().nth(2).ok_or("Native URL probe requires its owned fixture directory")?).canonicalize().map_err(|error| error.to_string())?;
        if !root.join("probe-plan.json").is_file() { return Err("Native URL probe plan is missing".into()); }
        for key in ["KIMI_CODE_HOME","HOME","USERPROFILE","APPDATA","LOCALAPPDATA","XDG_CONFIG_HOME"] { std::env::set_var(key,root.join("home")); }
        let child = initialize_child_session()?;
        run_launcher_event_loop(move || if child { child_probe(&root) } else { host_probe(&root) })
    })();
    Some(match result { Ok(code) => code, Err(error) => { eprintln!("Native URL-open probe failed: {error}"); ExitCode::FAILURE } })
}

fn host_probe(root: &Path) -> Result<ExitCode, String> {
    let home = root.join("home");
    let channel = "canary";
    let scope = InstanceScope::new(&home, channel).map_err(|error| error.to_string())?;
    let startup = InstanceLaunch::new(Vec::new(), root.to_path_buf()).map_err(|error| error.to_string())?;
    let mut instance = match acquire_single_instance_lock(scope, startup, instance_inbox().clone()).map_err(|error| error.to_string())? {
        InstanceStartup::Primary(instance) => instance,
        InstanceStartup::Forwarded => return Err("Native URL probe scope is already owned".into()),
    };
    let executable = std::env::current_exe().and_then(|path| path.canonicalize()).map_err(|error| error.to_string())?;
    let host = LauncherHost { sha256:pr_preview_native::sha256_file(&executable)?, executable, version:"9.0.0-canary.1".into(), packaged:true,
        channel:channel.into(), home:home.clone(), runtime_path:root.join("runtime-environment.json"), user_data:root.join("user-data").to_string_lossy().into_owned(),
        cwd:root.to_path_buf(), args:vec![SWITCH.into(),root.as_os_str().into()], boot_timeout:Duration::from_secs(45), restart_timeout:Duration::from_secs(10) };
    let ui_scope = InstanceScope::new(&home, &format!("{channel}-ui")).map_err(|error| error.to_string())?;
    let result = run_native_frontend(&host, instance_inbox(), &ui_scope);
    instance.shutdown().map_err(|error| error.to_string())?;
    match result? { FrontendOutcome::Exit(code) => Ok(code), FrontendOutcome::RestartEnvironment(_) => Err("URL probe received an unexpected environment restart".into()) }
}

fn child_probe(root: &Path) -> Result<ExitCode, String> {
    let session = child_session().ok_or("URL probe child session is missing")?;
    let scope = InstanceScope::new(Path::new(field(session,"homeDir")?), &format!("{}-ui",field(session,"channel")?)).map_err(|error| error.to_string())?;
    let mut instance = match acquire_single_instance_lock(scope, InstanceLaunch::new(Vec::new(),root.to_path_buf()).map_err(|error| error.to_string())?, instance_inbox().clone()).map_err(|error| error.to_string())? {
        InstanceStartup::Primary(instance) => instance,
        InstanceStartup::Forwarded => return Err("URL probe UI ownership overlapped another frontend".into()),
    };
    let phase = std::fs::read_to_string(root.join("probe-phase")).unwrap_or_else(|_| "host".into());
    let runtime = super::super::pr_preview_runtime::get_pr_preview_runtime_context();
    if (phase == "preview") != runtime.is_some() { return Err("URL probe selected runtime does not match its phase".into()); }
    mark_native_ready()?;
    std::fs::write(root.join(format!("ready-{phase}")), std::process::id().to_string()).map_err(|error| error.to_string())?;
    let expected = match phase.as_str() { "host" => 42, "preview" => 43, "returned" => 44, _ => return Err("Unknown URL probe phase".into()) };
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        match next_native_launch_effect()? {
            Some(NativeLaunchEffect::Action(LaunchActionRequest::PrPreview { pr })) if pr == expected => break,
            Some(_) => return Err("URL probe received an unexpected routed action".into()),
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            None => return Err(format!("URL probe did not receive its LaunchServices event during {phase}")),
        }
    }
    std::fs::write(root.join(format!("received-{phase}.json")), json!({"phase":phase,"pr":expected,"preview":runtime.is_some(),"hostVersion":field(session,"hostVersion")?,"hostPackaged":session["hostPackaged"],"executable":std::env::current_exe().map_err(|error| error.to_string())?}).to_string()).map_err(|error| error.to_string())?;
    match phase.as_str() {
        "host" => {
            let plan: Value = serde_json::from_slice(&std::fs::read(root.join("probe-plan.json")).map_err(|error| error.to_string())?).map_err(|error| error.to_string())?;
            write_persisted_pr_preview_state(field(session,"userDataDir")?, &plan["selection"])?;
            std::fs::write(root.join("probe-phase"),"preview").map_err(|error| error.to_string())?;
            request_restart()?;
        }
        "preview" => {
            std::fs::write(root.join("probe-phase"),"returned").map_err(|error| error.to_string())?;
            let result = super::super::pr_preview::exitPrPreview(&super::super::pr_preview::native_pr_preview_service_deps());
            if result.status != crate::apps::desktop::src::shared::pr_preview::PrPreviewExitStatus::Relaunching { return Err(format!("URL probe could not return to original host: {:?}",result)); }
        }
        _ => {}
    }
    instance.shutdown().map_err(|error| error.to_string())?;
    Ok(ExitCode::SUCCESS)
}
