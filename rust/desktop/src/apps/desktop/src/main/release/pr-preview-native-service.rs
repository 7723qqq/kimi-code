use super::*;
use crate::release::pr_preview_native::*;

fn native_error(code: PrPreviewStartFailureCode, detail: String) -> PrPreviewStartResult {
    start_result_error(code, "Unable to activate the GPUI preview", Some(detail))
}

fn target(host: &ResolvedHostDeps) -> String { format!("{}-{}", host.platform, host.arch) }

fn trusted_digest(host: &ResolvedHostDeps, sha: &str, headers: &[(String, String)], signal: &AtomicBool) -> Result<String, String> {
    if is_aborted(signal) { return Err("Native preview request was cancelled".into()); }
    let response = host.header_fetch.fetch(
        &format!("https://api.github.com/repos/{NATIVE_REPOSITORY}/commits/{sha}/statuses?per_page=100"),
        &FetchInit { method:"GET".into(), headers:headers.to_vec(), body:String::new(), timeout_ms:UPDATE_CHECK_TIMEOUT_MS as f64 },
    )?;
    if !response.ok { return Err(format!("GitHub native preview status returned HTTP {}", response.status)); }
    if response.body.len() > 2 * 1024 * 1024 { return Err("GitHub native preview status response exceeds limit".into()); }
    let statuses: Value = serde_json::from_slice(&response.body).map_err(|error| error.to_string())?;
    trusted_native_status(&statuses, &target(host), sha)
}

fn trust_path(user_data: &str, sha: &str) -> Result<PathBuf, String> {
    if !valid_hex(sha, 40) { return Err("Invalid native cache identity".into()); }
    Ok(crate::release::pr_preview_state::pr_preview_root_dir(user_data).join("gpui-trust").join(format!("{sha}.json")))
}

fn cached(host: &ResolvedHostDeps, pr: u64, sha: &str) -> Option<VerifiedNativePreview> {
    let path = trust_path(&host.user_data_dir, sha).ok()?;
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 8192 { return None; }
    let record: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    if record["pr"].as_u64() != Some(pr) || record["commitSha"].as_str() != Some(sha) || record["target"].as_str() != Some(&target(host)) { return None; }
    verify_native_bundle(&native_bundle_dir(&host.user_data_dir, sha).ok()?, record["manifestSha256"].as_str()?, &target(host), pr, sha).ok()
}

fn latest_cached(host: &ResolvedHostDeps, pr: u64) -> Option<VerifiedNativePreview> {
    let root = crate::release::pr_preview_state::pr_preview_root_dir(&host.user_data_dir).join("gpui-bundles");
    let mut candidates = std::fs::read_dir(root).ok()?.filter_map(Result::ok).filter_map(|entry| {
        let sha = entry.file_name().to_str()?.to_string();
        if !valid_hex(&sha, 40) { return None; }
        Some((entry.metadata().ok()?.modified().ok()?, sha))
    }).collect::<Vec<_>>();
    candidates.sort_by(|left, right| right.0.cmp(&left.0));
    candidates.into_iter().find_map(|(_, sha)| cached(host, pr, &sha))
}

struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            if error.kind() != std::io::ErrorKind::NotFound { log::warn(&format!("[pr-preview] native staging cleanup failed: {error}")); }
        }
    }
}

fn create_stage(user_data: &str) -> Result<Stage, String> {
    let parent = crate::release::pr_preview_state::pr_preview_root_dir(user_data).join("gpui-staging");
    std::fs::create_dir_all(&parent).map_err(|error| error.to_string())?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|error| error.to_string())?;
    let suffix: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = parent.join(suffix);
    std::fs::create_dir(&path).map_err(|error| error.to_string())?;
    Ok(Stage(path))
}

fn publish_cache(stage: &Stage, bundle: &VerifiedNativePreview, host: &ResolvedHostDeps) -> Result<VerifiedNativePreview, String> {
    let destination = native_bundle_dir(&host.user_data_dir, &bundle.manifest.commit_sha)?;
    let parent = destination.parent().ok_or("Invalid native cache directory")?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    if destination.exists() {
        if let Some(existing) = cached(host, bundle.manifest.pr, &bundle.manifest.commit_sha) { return Ok(existing); }
        let quarantine = crate::release::pr_preview_state::pr_preview_root_dir(&host.user_data_dir).join("gpui-quarantine");
        std::fs::create_dir_all(&quarantine).map_err(|error| error.to_string())?;
        let name = stage.0.file_name().ok_or("Invalid native staging identity")?;
        std::fs::rename(&destination, quarantine.join(name)).map_err(|error| error.to_string())?;
    }
    std::fs::rename(&stage.0, &destination).map_err(|error| error.to_string())?;
    let verified = verify_native_bundle(&destination, &bundle.manifest_sha256, &target(host), bundle.manifest.pr, &bundle.manifest.commit_sha)?;
    crate::app::atomic_json::write_atomic_json_sync(&trust_path(&host.user_data_dir, &bundle.manifest.commit_sha)?, &json!({
        "pr":bundle.manifest.pr,"commitSha":bundle.manifest.commit_sha,"target":bundle.manifest.target,"manifestSha256":bundle.manifest_sha256,
    })).map_err(|error| error.to_string())?;
    Ok(verified)
}

fn prune_native_cache(host: &ResolvedHostDeps, keep: &str) {
    let root = crate::release::pr_preview_state::pr_preview_root_dir(&host.user_data_dir).join("gpui-bundles");
    let runtime_sha = host.runtime_context.as_ref().map(|context| context.active.commit_sha.as_str());
    let Ok(entries) = std::fs::read_dir(&root) else { return; };
    let mut entries = entries.filter_map(Result::ok).filter_map(|entry| {
        let sha = entry.file_name().to_str()?.to_string();
        let metadata = std::fs::symlink_metadata(entry.path()).ok()?;
        if !valid_hex(&sha, 40) || !metadata.is_dir() || metadata.file_type().is_symlink() { return None; }
        Some((sha, metadata.modified().ok()?, entry.path()))
    }).collect::<Vec<_>>();
    entries.sort_by(|left, right| right.1.cmp(&left.1));
    let protected = entries.iter().filter(|(sha, _, _)| sha == keep || runtime_sha == Some(sha.as_str())).count();
    let mut retained = protected;
    for (sha, _, path) in entries {
        if sha == keep || runtime_sha == Some(sha.as_str()) { continue; }
        if retained < MAX_CACHED_PREVIEW_BUNDLES { retained += 1; continue; }
        if let Err(error) = std::fs::remove_dir_all(path) { log::warn(&format!("[pr-preview] native cache cleanup failed: {error}")); }
        if let Ok(path) = trust_path(&host.user_data_dir, &sha) { let _ = std::fs::remove_file(path); }
    }
}

pub(super) fn restart(deps: &PrPreviewServiceDeps) -> Result<(), String> {
    if let Some(relaunch) = &deps.triggerRelaunch { relaunch(); return Ok(()); }
    if let Some(exit) = deps.runtime().and_then(|runtime| runtime.request_exit) { return exit().map(|_| ()); }
    crate::release::pr_preview_launcher::request_restart()
}

pub(super) fn start(pr: u64, deps: &PrPreviewServiceDeps, signal: &AtomicBool) -> PrPreviewStartResult {
    let host = deps.resolve();
    if deps.triggerRelaunch.is_none() && host.runtime_context.as_ref().and_then(|runtime| runtime.request_exit.as_ref()).is_none()
        && crate::release::pr_preview_launcher::child_session().is_none() {
        return native_error(PrPreviewStartFailureCode::Unavailable, "Restart the desktop application to establish its native launcher".into());
    }
    let headers = github_headers(deps.githubToken.as_deref().or(env_token("GITHUB_TOKEN").as_deref()), deps.ghToken.as_deref().or(env_token("GH_TOKEN").as_deref()));
    let emit = host.on_progress.as_ref();
    progress(emit, pr, PrPreviewProgressPhase::Resolving, None, None);
    let pull = match resolve_pull_request_metadata_with_etag(pr, host.header_fetch.as_ref(), signal, &headers, None, REQUEST_TIMEOUT_MS) {
        Ok(pull) => pull,
        Err(PrPreviewStartResult::Error {code:PrPreviewStartFailureCode::ForkNotAllowed,..}) => return native_error(PrPreviewStartFailureCode::ForkNotAllowed, "Only first-party native previews are supported".into()),
        Err(error) => return error,
    };
    if is_aborted(signal) { return PrPreviewStartResult::Cancelled; }
    let mut bundle = pull.headSha.as_deref().and_then(|sha| cached(&host, pr, sha));
    if bundle.is_none() {
        if let Some(sha) = pull.headSha.as_deref() {
            let digest = match trusted_digest(&host, sha, &headers, signal) {
                Ok(digest) => digest,
                Err(error) => {
                    if let Some(existing) = latest_cached(&host, pr) { bundle = Some(existing); }
                    else { return native_error(PrPreviewStartFailureCode::ArtifactNotReady, error); }
                    String::new()
                }
            };
            if bundle.is_none() {
                let url = match native_package_url(&target(&host), sha) { Ok(url) => url, Err(error) => return native_error(PrPreviewStartFailureCode::IncompatibleAbi, error) };
                let download = match &host.fetch_impl {
                    Some(fetch) => download_tarball_buffer(&url, pr, fetch.as_ref(), emit, host.now.as_ref()),
                    None => download_tarball_stream(&url, pr, signal, emit, host.now.as_ref()),
                };
                if is_aborted(signal) { return PrPreviewStartResult::Cancelled; }
                let bytes = match download {
                    TarballDownload::Ok {buffer} => buffer,
                    TarballDownload::Failed {status:Some(404),..} => return native_error(PrPreviewStartFailureCode::ArtifactNotReady, format!("GPUI preview for PR #{pr} ({}) is still building", short_sha(sha))),
                    TarballDownload::Failed {error,..} => return native_error(PrPreviewStartFailureCode::NetworkError, error.unwrap_or_else(|| "Native preview download failed".into())),
                };
                let downloaded = (|| -> Result<VerifiedNativePreview,String> {
                    let stage = create_stage(&host.user_data_dir)?;
                    progress(emit, pr, PrPreviewProgressPhase::Extracting, None, None);
                    if is_aborted(signal) { return Err("Native preview request was cancelled".into()); }
                    extractNpmTarballToDirectory(&bytes, &stage.0.to_string_lossy(), &ExtractTgzOptions {
                        maxExtractedBytes:Some(NATIVE_MAX_BYTES), maxEntries:Some(NATIVE_MAX_FILES as u64), stripTopLevelPackageDir:Some(true),
                    })?;
                    if is_aborted(signal) { return Err("Native preview request was cancelled".into()); }
                    progress(emit, pr, PrPreviewProgressPhase::Verifying, None, None);
                    if is_aborted(signal) { return Err("Native preview request was cancelled".into()); }
                    let verified = verify_native_bundle(&stage.0, &digest, &target(&host), pr, sha)?;
                    if is_aborted(signal) { return Err("Native preview request was cancelled".into()); }
                    publish_cache(&stage, &verified, &host)
                })();
                bundle = match downloaded { Ok(bundle) => Some(bundle), Err(_) if is_aborted(signal) => return PrPreviewStartResult::Cancelled,
                    Err(error) => return native_error(PrPreviewStartFailureCode::CorruptBundle,error) };
            }
        } else { bundle = latest_cached(&host, pr); }
    }
    let Some(bundle) = bundle else { return native_error(PrPreviewStartFailureCode::ArtifactNotReady,"GitHub did not provide a first-party commit with a verified native artifact".into()); };
    if is_aborted(signal) || host.should_block_relaunch.as_ref().is_some_and(|blocked| blocked()) { return PrPreviewStartResult::Cancelled; }
    let manifest = &bundle.manifest;
    let active = PrPreviewActiveInfo {
        pr, commit_sha:manifest.commit_sha.clone(), short_sha:short_sha(&manifest.commit_sha), branch:manifest.branch.clone(),
        title:pull.title.clone().or_else(|| manifest.title.clone()), author:pull.author.clone(), built_at:manifest.built_at.clone(),
        activated_at:iso_of_ms((host.now)() as i64), native_included:true, native_fallback:false,
    };
    let previous = read_persisted_pr_preview_state(&host.user_data_dir);
    let mut next = json!({"schemaVersion":1, "active":{
        "pr":active.pr,"commitSha":active.commit_sha,"shortSha":active.short_sha,"branch":active.branch,"title":active.title,
        "author":active.author,"builtAt":active.built_at,"activatedAt":active.activated_at,"nativeIncluded":true,"nativeFallback":false,
    },"native":native_selection_record(&bundle),"bootFailures":0,"lastRollback":null});
    if let Some(latest) = pull.headSha.as_deref().filter(|sha| *sha != manifest.commit_sha) {
        next["update"] = pr_preview_update_info_to_value(&PrPreviewUpdateInfo {latest_commit_sha:latest.into(),latest_short_sha:short_sha(latest),phase:PrPreviewUpdatePhase::Pending});
        if host.runtime_context.as_ref().is_some_and(|context| context.active.commit_sha == manifest.commit_sha) {
            let mut previous = previous;
            previous["update"] = next["update"].clone();
            if let Err(error) = write_persisted_pr_preview_state(&host.user_data_dir,&previous) { return native_error(PrPreviewStartFailureCode::NetworkError,error); }
            return native_error(PrPreviewStartFailureCode::ArtifactNotReady,format!("GPUI preview update {} is still building",short_sha(latest)));
        }
    }
    if let Err(error) = write_persisted_pr_preview_state(&host.user_data_dir,&next) { return native_error(PrPreviewStartFailureCode::NetworkError,error); }
    if let Err(error) = restart(deps) {
        let restored = write_persisted_pr_preview_state(&host.user_data_dir,&previous);
        return native_error(PrPreviewStartFailureCode::NetworkError,format!("{error}{}",restored.err().map(|error| format!("; restore failed: {error}")).unwrap_or_default()));
    }
    prune_native_cache(&host,&manifest.commit_sha);
    if let Some(changed) = &host.on_state_changed { changed(&getPrPreviewState(deps)); }
    progress(emit,pr,PrPreviewProgressPhase::Ready,None,None);
    PrPreviewStartResult::Relaunching(active)
}

pub(super) fn check_update(deps: &PrPreviewServiceDeps) -> PrPreviewState {
    let initial = getPrPreviewState(deps);
    let Some(active) = initial.active.clone() else { return initial; };
    if !initial.available { return initial; }
    let host = deps.resolve();
    let headers = github_headers(deps.githubToken.as_deref().or(env_token("GITHUB_TOKEN").as_deref()),deps.ghToken.as_deref().or(env_token("GH_TOKEN").as_deref()));
    let signal = AtomicBool::new(false);
    let pull = match resolve_pull_request_metadata_with_etag(active.pr,host.header_fetch.as_ref(),&signal,&headers,None,UPDATE_CHECK_TIMEOUT_MS) {
        Ok(pull) => pull,
        Err(_) => return initial,
    };
    let Some(sha) = pull.headSha else { return initial; };
    let next = if sha == active.commit_sha { None } else {
        let ready = cached(&host,active.pr,&sha).is_some() || trusted_digest(&host,&sha,&headers,&signal).is_ok();
        Some(PrPreviewUpdateInfo {latest_short_sha:short_sha(&sha),latest_commit_sha:sha,phase:if ready {PrPreviewUpdatePhase::Ready} else {PrPreviewUpdatePhase::Pending}})
    };
    let mut persisted = read_persisted_pr_preview_state(&host.user_data_dir);
    if as_pr_preview_active_info(&persisted["active"]).is_none_or(|current| current.commit_sha != active.commit_sha || current.pr != active.pr) { return getPrPreviewState(deps); }
    if let Some(update) = next { persisted["update"] = pr_preview_update_info_to_value(&update); }
    else if let Some(object) = persisted.as_object_mut() { object.remove("update"); }
    if let Err(error) = write_persisted_pr_preview_state(&host.user_data_dir,&persisted) { log::warn(&format!("[pr-preview] native update persistence failed: {error}")); return initial; }
    let result = getPrPreviewState(deps);
    if let Some(changed) = &host.on_state_changed { changed(&result); }
    result
}

pub(super) fn exit(deps: &PrPreviewServiceDeps) -> PrPreviewExitResult {
    let host = deps.resolve();
    let previous = read_persisted_pr_preview_state(&host.user_data_dir);
    if host.runtime_context.is_none() && as_pr_preview_active_info(&previous["active"]).is_none() { return PrPreviewExitResult {status:PrPreviewExitStatus::Noop,error:None}; }
    if host.should_block_relaunch.as_ref().is_some_and(|blocked| blocked()) { return PrPreviewExitResult {status:PrPreviewExitStatus::Cancelled,error:None}; }
    stopPrPreviewUpdateMonitor();
    if let Err(error) = write_persisted_pr_preview_state(&host.user_data_dir,&json!({"schemaVersion":1,"active":null,"bootFailures":0,"lastRollback":null})) {
        return PrPreviewExitResult {status:PrPreviewExitStatus::Error,error:Some(error)};
    }
    if host.runtime_context.is_none() {
        if let Some(changed) = &host.on_state_changed { changed(&getPrPreviewState(deps)); }
        return PrPreviewExitResult {status:PrPreviewExitStatus::Noop,error:None};
    }
    if let Err(error) = restart(deps) {
        let restored = write_persisted_pr_preview_state(&host.user_data_dir,&previous);
        return PrPreviewExitResult {status:PrPreviewExitStatus::Error,error:Some(format!("{error}{}",restored.err().map(|error| format!("; restore failed: {error}")).unwrap_or_default()))};
    }
    if let Some(changed) = &host.on_state_changed { changed(&getPrPreviewState(deps)); }
    PrPreviewExitResult {status:PrPreviewExitStatus::Relaunching,error:None}
}
