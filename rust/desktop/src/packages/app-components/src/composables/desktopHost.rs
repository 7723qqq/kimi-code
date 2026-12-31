use crate::prelude::*;
use crate::packages::app_core::src::api::types::*;

pub fn call(method: &str, arguments: Value) -> Result<Value, String> {
    crate::packages::app_client::src::client::deps::get_kimi_web_api()?.call(method, &arguments)
}

pub fn device_call(host: Option<&str>, method: &str, arguments: Value) -> Result<Value, String> {
    crate::packages::app_client::src::client::deps::get_device_api(host)?.call(method, &arguments)
}

pub fn string(value: &Value, key: &str) -> String { value.get(key).and_then(Value::as_str).unwrap_or_default().to_string() }
pub fn strings(value: &Value, key: &str) -> Vec<String> { value.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect() }
pub fn number(value: &Value, key: &str) -> f64 { value.get(key).and_then(Value::as_f64).unwrap_or_default() }
pub fn boolean(value: &Value, key: &str) -> bool { value.get(key).and_then(Value::as_bool).unwrap_or(false) }
pub fn array(value: &Value) -> Result<Vec<Value>, String> { value.as_array().cloned().ok_or_else(|| "daemon response must be an array".into()) }
pub fn api_code(message: &str) -> Option<i64> { message.strip_prefix("api code ").and_then(|message| message.split_once(':')).and_then(|(code, _)| code.parse().ok()) }
pub fn warn(error: &str) { crate::apps::desktop::src::main::diagnostics::log::warn(error); }

pub fn provider(value: &Value) -> Result<AppProvider, String> {
    crate::packages::app_components::src::settings::ProviderForm::provider_form_from_value(value).ok_or_else(|| "provider response requires id".into())
}

pub fn providers(value: &Value) -> Result<Vec<AppProvider>, String> { array(value)?.iter().map(provider).collect() }
pub fn catalog_import(input: &ImportCatalogProviderInput) -> Value { json!({ "catalogId": input.catalogId, "apiKey": input.apiKey, "baseUrl": input.baseUrl, "id": input.id, "displayName": input.displayName }) }

pub fn plugin_capabilities(value: &Value) -> Result<AppPluginCapabilities, String> {
    let skills = value.get("skills").and_then(Value::as_array).ok_or("plugin capabilities require skills")?.iter().map(|skill| AppPluginSkillInfo {
        name: string(skill, "name"), displayName: string(skill, "displayName"), description: string(skill, "description") }).collect();
    let mcp_servers = value.get("mcpServers").and_then(Value::as_array).ok_or("plugin capabilities require mcpServers")?.iter().map(|server| AppPluginMcpServerInfo {
        name: string(server, "name"), displayName: string(server, "displayName"), description: string(server, "description"), iconUrl: string(server, "iconUrl"),
        runtimeName: string(server, "runtimeName"), enabled: boolean(server, "enabled"), transport: string(server, "transport"), command: string(server, "command"),
        args: strings(server, "args"), cwd: string(server, "cwd"), url: string(server, "url"), envKeys: strings(server, "envKeys"), headerKeys: strings(server, "headerKeys") }).collect();
    Ok(AppPluginCapabilities { skills, mcpServers: mcp_servers })
}

pub fn plugin_info(value: &Value) -> Result<AppPluginInfo, String> {
    if !value.get("id").is_some_and(Value::is_string) { return Err("plugin info requires id".into()); }
    let capabilities = plugin_capabilities(value)?;
    let github = &value["github"]; let author = &value["author"];
    Ok(AppPluginInfo {
        id: string(value, "id"), displayName: string(value, "displayName"), description: string(value, "description"), shortDescription: string(value, "shortDescription"),
        longDescription: string(value, "longDescription"), version: string(value, "version"), enabled: boolean(value, "enabled"), state: string(value, "state"),
        skillCount: number(value, "skillCount"), mcpServerCount: number(value, "mcpServerCount"), enabledMcpServerCount: number(value, "enabledMcpServerCount"),
        hookCount: number(value, "hookCount"), commandCount: number(value, "commandCount"), hasErrors: boolean(value, "hasErrors"), managed: boolean(value, "managed"),
        source: string(value, "source"), originalSource: string(value, "originalSource"), origin: string(value, "origin"), installedAt: string(value, "installedAt"), catalogId: string(value, "catalogId"),
        github: AppPluginGithubMetadata { owner: string(github, "owner"), repo: string(github, "repo"), r#ref: github["ref"].clone(), installedSha: string(github, "installedSha") },
        skills: capabilities.skills, mcpServers: capabilities.mcpServers, root: string(value, "root"), updatedAt: string(value, "updatedAt"), manifestKind: string(value, "manifestKind"),
        manifestPath: string(value, "manifestPath"), shadowedManifestPath: string(value, "shadowedManifestPath"),
        diagnostics: value.get("diagnostics").and_then(Value::as_array).into_iter().flatten().map(|diagnostic| AppPluginDiagnostic { severity: string(diagnostic, "severity"), message: string(diagnostic, "message") }).collect(),
        hooks: value.get("hooks").and_then(Value::as_array).into_iter().flatten().map(|hook| AppPluginHookSummary { event: string(hook, "event"), matcher: string(hook, "matcher"), command: string(hook, "command") }).collect(),
        agents: strings(value, "agents"), author: AppPluginAuthor { name: string(author, "name"), email: string(author, "email") }, license: string(value, "license"), homepage: string(value, "homepage"),
    })
}

pub fn operation(value: &Value) -> Result<AppOperationRecord, String> {
    if !value.get("id").is_some_and(Value::is_string) { return Err("operation response requires id".into()); }
    let name = |camel: &str, snake: &str| if value.get(camel).is_some() { string(value, camel) } else { string(value, snake) };
    Ok(AppOperationRecord { version: number(value, "version"), id: string(value, "id"), parents: strings(value, "parents"), beforeViewId: name("beforeViewId", "before_view_id"),
        viewId: name("viewId", "view_id"), kind: string(value, "kind"), targetId: name("targetId", "target_id"), at: string(value, "at"), description: string(value, "description"),
        nonce: string(value, "nonce"), origin: value["origin"].clone(), sessionId: name("sessionId", "session_id"), agentId: name("agentId", "agent_id"),
        turnId: value.get("turnId").or_else(|| value.get("turn_id")).and_then(Value::as_f64).unwrap_or_default(), toolCallId: name("toolCallId", "tool_call_id"), toolName: name("toolName", "tool_name") })
}

pub fn browse(value: &Value) -> Result<FsBrowseResult, String> {
    let path = value.get("path").and_then(Value::as_str).ok_or("filesystem browser response requires path")?.to_string();
    let entries = value.get("entries").and_then(Value::as_array).ok_or("filesystem browser response requires entries")?.iter().map(|entry| FsBrowseEntry {
        name: string(entry, "name"), path: string(entry, "path"), isDir: entry.get("isDir").or_else(|| entry.get("is_dir")).and_then(Value::as_bool).unwrap_or(false) }).collect();
    Ok(FsBrowseResult { path, parent: value["parent"].clone(), entries })
}
