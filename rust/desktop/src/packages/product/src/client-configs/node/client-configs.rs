//! Port of `packages/product/src/client-configs/node/client-configs.ts` (176 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const TS_SOURCE: &str = "packages/product/src/client-configs/node/client-configs.ts";
pub const TS_LINES: usize = 176;

pub const TS_FUNCTIONS: &[&str] = &[
    "ClientConfigClient.region",
    "ClientConfigClient.get",
    "ClientConfigClient.peek",
    "ClientConfigClient.fetch",
    "ClientConfigClient.reset",
    "ClientConfigClient.baseUrl",
    "ClientConfigClient.cacheKeyFor",
    "ClientConfigClient.cacheFileFor",
    "readDiskCache",
    "writeDiskCache",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CLIENT_CONFIGS_PATH", "const"),
    ("RESOURCE_CONFIGS_PATH", "const"),
    ("ClientConfigEnvironment", "interface"),
    ("ClientConfigFetchOptions", "interface"),
    ("ClientConfigClient", "class"),
    ("readDiskCache", "function"),
    ("writeDiskCache", "function"),
];

pub const CLIENT_CONFIGS_PATH: &str = "/client_configs";
pub const RESOURCE_CONFIGS_PATH: &str = "/resource_configs";
pub const CONFIG_CACHE_TTL_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
pub const FETCH_TIMEOUT_MS: f64 = 5000.0;

pub type KimiRegion = String;
pub const DEFAULT_KIMI_CODE_BASE_URL: &str = "https://api.kimi.com/coding/v1";
pub const GLOBAL_KIMI_CODE_BASE_URL: &str = "https://api.kimi.ai/coding/v1";

pub fn region_profile_base_url(region: &str) -> &'static str {
    match region {
        "global" => GLOBAL_KIMI_CODE_BASE_URL,
        _ => DEFAULT_KIMI_CODE_BASE_URL,
    }
}

#[derive(Clone)]
pub struct ClientConfigEnvironment {
    pub region: Arc<dyn Fn() -> KimiRegion + Send + Sync>,
    pub base_url_override: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub cache_dir: Arc<dyn Fn() -> Option<String> + Send + Sync>,
}

impl Default for ClientConfigEnvironment {
    fn default() -> Self {
        Self {
            region: Arc::new(|| "mainland-cn".to_string()),
            base_url_override: Arc::new(|| None),
            cache_dir: Arc::new(|| None),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FetchInit {
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub timeout_ms: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FetchResponse {
    pub ok: bool,
    pub status: u16,
    /// Raw response bytes (the TS reads `arrayBuffer`/`text`).
    pub body: Vec<u8>,
}

pub trait ConfigFetch: Send + Sync {
    fn fetch(&self, url: &str, init: &FetchInit) -> Result<FetchResponse, String>;
}

pub type FetchLike = Arc<dyn ConfigFetch>;

pub struct ReqwestFetch;

impl ConfigFetch for ReqwestFetch {
    fn fetch(&self, url: &str, init: &FetchInit) -> Result<FetchResponse, String> {
        let timeout = if init.timeout_ms.is_finite() && init.timeout_ms > 0.0 {
            Duration::from_millis(init.timeout_ms as u64)
        } else {
            Duration::from_millis(0)
        };
        let client = reqwest::blocking::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|error| error.to_string())?;
        let mut request = client
            .request(reqwest::Method::POST, url)
            .body(init.body.clone());
        for (name, value) in &init.headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let response = request.send().map_err(|error| error.to_string())?;
        let status = response.status();
        let ok = status.is_success();
        let body = response.text().map_err(|error| error.to_string())?;
        Ok(FetchResponse {
            ok,
            status: status.as_u16(),
            body: body.into_bytes(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum CacheFileOption {
    #[default]
    Default,
    Disabled,
    File(String),
}

#[derive(Clone, Default)]
pub struct ClientConfigFetchOptions {
    pub path: Option<String>,
    pub access_token: Option<String>,
    pub fetch_impl: Option<FetchLike>,
    pub now: Option<f64>,
    pub timeout_ms: Option<f64>,
    pub cache_file: CacheFileOption,
}

pub trait ClientConfigSchema {
    fn safe_parse(&self, data: &Value) -> Option<Value>;
}

pub struct PassThroughSchema;
impl ClientConfigSchema for PassThroughSchema {
    fn safe_parse(&self, data: &Value) -> Option<Value> {
        Some(data.clone())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CacheEntry {
    pub fetchedAt: f64,
    pub data: Value,
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || "-_.!~*'()".contains(ch) {
            out.push(ch);
        } else {
            let mut buffer = [0u8; 4];
            for byte in ch.encode_utf8(&mut buffer).as_bytes() {
                out.push('%');
                out.push_str(&format!("{byte:02X}"));
            }
        }
    }
    out
}

fn join_path(dir: &str, file_name: &str) -> String {
    Path::new(dir).join(file_name).to_string_lossy().into_owned()
}

pub struct ClientConfigClient {
    environment: ClientConfigEnvironment,
    cache: Mutex<HashMap<String, CacheEntry>>,
}

impl ClientConfigClient {
    pub fn new(environment: ClientConfigEnvironment) -> Self {
        Self {
            environment,
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn region(&self) -> KimiRegion {
        (self.environment.region)()
    }

    fn base_url(&self) -> String {
        let base = match (self.environment.base_url_override)() {
            Some(override_url) => override_url,
            None => region_profile_base_url(&self.region()).to_string(),
        };
        base.trim_end_matches('/').to_string()
    }

    fn cache_key_for(&self, name: &str, path: Option<&str>) -> String {
        format!(
            "{}:{}:{}",
            self.region(),
            path.unwrap_or(CLIENT_CONFIGS_PATH),
            name
        )
    }

    fn cache_file_for(
        &self,
        name: &str,
        options: &ClientConfigFetchOptions,
    ) -> Option<String> {
        match &options.cache_file {
            CacheFileOption::Disabled => None,
            CacheFileOption::File(file) => Some(file.clone()),
            CacheFileOption::Default => {
                let dir = (self.environment.cache_dir)()?;
                let key = self.cache_key_for(name, options.path.as_deref());
                Some(join_path(
                    &dir,
                    &format!("{}.json", encode_uri_component(&key)),
                ))
            }
        }
    }

    pub fn get(
        &self,
        name: &str,
        schema: &dyn ClientConfigSchema,
        options: &ClientConfigFetchOptions,
    ) -> Option<Value> {
        let now = options.now.unwrap_or_else(now_ms);
        let key = self.cache_key_for(name, options.path.as_deref());
        {
            let cache = self.cache.lock().unwrap();
            if let Some(hit) = cache.get(&key) {
                if now - hit.fetchedAt < CONFIG_CACHE_TTL_MS {
                    return Some(hit.data.clone());
                }
            }
        }
        let file = self.cache_file_for(name, options);
        if let Some(file) = file.as_deref() {
            if let Some(disk_hit) = read_disk_cache(file, schema, now) {
                let data = disk_hit.data.clone();
                self.cache.lock().unwrap().insert(key, disk_hit);
                return Some(data);
            }
        }
        let data = self.fetch(name, schema, options)?;
        self.cache.lock().unwrap().insert(
            key,
            CacheEntry {
                fetchedAt: now,
                data: data.clone(),
            },
        );
        if let Some(file) = file.as_deref() {
            write_disk_cache(file, &data, now);
        }
        Some(data)
    }

    pub fn peek(
        &self,
        name: &str,
        schema: &dyn ClientConfigSchema,
        now: f64,
        path: Option<&str>,
    ) -> Option<Value> {
        let cache = self.cache.lock().unwrap();
        let key = self.cache_key_for(name, path);
        let hit = cache.get(&key)?;
        if now - hit.fetchedAt >= CONFIG_CACHE_TTL_MS {
            return None;
        }
        schema.safe_parse(&hit.data)
    }

    pub fn fetch(
        &self,
        name: &str,
        schema: &dyn ClientConfigSchema,
        options: &ClientConfigFetchOptions,
    ) -> Option<Value> {
        let fetch_fn: FetchLike = options
            .fetch_impl
            .clone()
            .unwrap_or_else(|| Arc::new(ReqwestFetch));
        let mut headers = vec![
            ("accept".to_string(), "application/json".to_string()),
            ("content-type".to_string(), "application/json".to_string()),
        ];
        if let Some(access_token) = options.access_token.as_deref() {
            headers.push((
                "authorization".to_string(),
                format!("Bearer {access_token}"),
            ));
        }
        let path = options
            .path
            .as_deref()
            .unwrap_or(CLIENT_CONFIGS_PATH);
        let url = format!("{}{}", self.base_url(), path);
        let init = FetchInit {
            method: "POST".to_string(),
            headers,
            body: json!({ "name": name }).to_string(),
            timeout_ms: options.timeout_ms.unwrap_or(FETCH_TIMEOUT_MS),
        };
        let response = match fetch_fn.fetch(&url, &init) {
            Ok(response) => response,
            Err(_) => return None,
        };
        if !response.ok {
            return None;
        }
        let body: Value = serde_json::from_slice(&response.body).ok()?;
        let envelope = body.as_object()?;
        if envelope.get("name").and_then(Value::as_str) != Some(name) {
            return None;
        }
        let config = envelope.get("config")?;
        schema.safe_parse(config)
    }

    pub fn reset(&self, name: Option<&str>, path: Option<&str>) {
        let mut cache = self.cache.lock().unwrap();
        match name {
            None => cache.clear(),
            Some(name) => {
                cache.remove(&self.cache_key_for(name, path));
            }
        }
    }
}

fn read_disk_cache(
    file: &str,
    schema: &dyn ClientConfigSchema,
    now: f64,
) -> Option<CacheEntry> {
    let raw = std::fs::read_to_string(file).ok()?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    let envelope = parsed.as_object()?;
    let version = envelope.get("version")?.as_f64()?;
    if version != 1.0 {
        return None;
    }
    let fetched_at = envelope.get("fetchedAt")?.as_f64()?;
    if now - fetched_at >= CONFIG_CACHE_TTL_MS {
        return None;
    }
    let config = envelope.get("config").cloned().unwrap_or(Value::Null);
    let data = schema.safe_parse(&config)?;
    Some(CacheEntry {
        fetchedAt: fetched_at,
        data,
    })
}

fn write_disk_cache(file: &str, data: &Value, now: f64) {
    let _ = (|| -> std::io::Result<()> {
        let path = Path::new(file);
        let parent = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        std::fs::create_dir_all(parent)?;
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("config.json");
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let temp_path = parent.join(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            nonce
        ));
        let text = format!(
            "{}\n",
            serde_json::to_string_pretty(&json!({
                "version": 1,
                "fetchedAt": now,
                "config": data,
            }))
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))?
        );
        let result = (|| -> std::io::Result<()> {
            std::fs::write(&temp_path, text.as_bytes())?;
            std::fs::rename(&temp_path, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temp_path);
        }
        result
    })();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct RequiredFooSchema;
    impl ClientConfigSchema for RequiredFooSchema {
        fn safe_parse(&self, data: &Value) -> Option<Value> {
            let foo = data.get("foo")?.as_str()?;
            if foo.is_empty() {
                None
            } else {
                Some(data.clone())
            }
        }
    }

    struct FakeFetch {
        responses: Mutex<VecDeque<Result<FetchResponse, String>>>,
        calls: Mutex<Vec<(String, FetchInit)>>,
    }

    impl FakeFetch {
        fn new(responses: Vec<Result<FetchResponse, String>>) -> Arc<Self> {
            Arc::new(Self {
                responses: Mutex::new(responses.into_iter().collect()),
                calls: Mutex::new(Vec::new()),
            })
        }
    }

    impl ConfigFetch for FakeFetch {
        fn fetch(&self, url: &str, init: &FetchInit) -> Result<FetchResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_string(), init.clone()));
            self.responses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Ok(FetchResponse {
                    ok: false,
                    status: 500,
                    body: Vec::new(),
                }))
        }
    }

    fn ok_envelope(name: &str, config: Value) -> Result<FetchResponse, String> {
        Ok(FetchResponse {
            ok: true,
            status: 200,
            body: json!({ "name": name, "config": config }).to_string().into_bytes(),
        })
    }

    fn environment(region: &str, override_url: Option<&str>, cache_dir: Option<String>) -> ClientConfigEnvironment {
        let region = region.to_string();
        let override_url = override_url.map(str::to_string);
        ClientConfigEnvironment {
            region: Arc::new(move || region.clone()),
            base_url_override: Arc::new(move || override_url.clone()),
            cache_dir: Arc::new(move || cache_dir.clone()),
        }
    }

    #[core::prelude::v1::test]
    fn fetches_caches_peeks_and_resets_in_memory() {
        let fetch = FakeFetch::new(vec![
            ok_envelope("cfg", json!({"foo": "one"})),
            ok_envelope("cfg", json!({"foo": "two"})),
        ]);
        let client = ClientConfigClient::new(environment("mainland-cn", Some("https://example.test///"), None));
        assert_eq!(client.region(), "mainland-cn");
        let mut options = ClientConfigFetchOptions {
            fetch_impl: Some(fetch.clone()),
            access_token: Some("tok".into()),
            now: Some(1000.0),
            ..Default::default()
        };
        let first = client.get("cfg", &RequiredFooSchema, &options).unwrap();
        assert_eq!(first["foo"], "one");
        let calls = fetch.calls.lock().unwrap();
        assert_eq!(calls[0].0, "https://example.test/client_configs");
        assert_eq!(calls[0].1.method, "POST");
        assert_eq!(calls[0].1.body, "{\"name\":\"cfg\"}");
        assert!(calls[0].1.headers.contains(&("authorization".into(), "Bearer tok".into())));
        assert_eq!(calls[0].1.timeout_ms, 5000.0);
        drop(calls);
        assert_eq!(client.get("cfg", &RequiredFooSchema, &options).unwrap()["foo"], "one");
        assert_eq!(fetch.calls.lock().unwrap().len(), 1);
        assert_eq!(
            client.peek("cfg", &RequiredFooSchema, 1000.0 + CONFIG_CACHE_TTL_MS - 1.0, None).unwrap()["foo"],
            "one"
        );
        assert!(client.peek("cfg", &RequiredFooSchema, 1000.0 + CONFIG_CACHE_TTL_MS, None).is_none());
        options.now = Some(1000.0 + CONFIG_CACHE_TTL_MS);
        assert_eq!(client.get("cfg", &RequiredFooSchema, &options).unwrap()["foo"], "two");
        assert_eq!(fetch.calls.lock().unwrap().len(), 2);
        client.reset(Some("cfg"), None);
        assert!(client.peek("cfg", &RequiredFooSchema, options.now.unwrap(), None).is_none());
    }

    #[core::prelude::v1::test]
    fn fetch_returns_none_for_failures_and_schema_mismatches() {
        let fetch = FakeFetch::new(vec![
            Err("timeout".into()),
            Ok(FetchResponse { ok: false, status: 404, body: "nope".into() }),
            Ok(FetchResponse { ok: true, status: 200, body: "not json".into() }),
            ok_envelope("other", json!({"foo": "x"})),
            ok_envelope("cfg", json!({"foo": ""})),
            ok_envelope("cfg", json!({"foo": "ok"})),
        ]);
        let client = ClientConfigClient::new(environment("global", None, None));
        let options = ClientConfigFetchOptions {
            fetch_impl: Some(fetch.clone()),
            ..Default::default()
        };
        for _ in 0..5 {
            assert!(client.fetch("cfg", &RequiredFooSchema, &options).is_none());
        }
        assert_eq!(client.fetch("cfg", &RequiredFooSchema, &options).unwrap()["foo"], "ok");
        let calls = fetch.calls.lock().unwrap();
        assert_eq!(calls.len(), 6);
        assert_eq!(calls[0].0, "https://api.kimi.ai/coding/v1/client_configs");
        assert!(!calls[0].1.headers.iter().any(|(k, _)| k == "authorization"));
        drop(calls);
        let custom = ClientConfigFetchOptions {
            path: Some("/resource_configs".into()),
            timeout_ms: Some(1234.0),
            ..options
        };
        let _ = client.fetch("cfg", &RequiredFooSchema, &custom);
        let calls = fetch.calls.lock().unwrap();
        assert_eq!(calls[6].0, "https://api.kimi.ai/coding/v1/resource_configs");
        assert_eq!(calls[6].1.timeout_ms, 1234.0);
    }

    #[core::prelude::v1::test]
    fn persists_disk_cache_and_reads_it_after_memory_reset() {
        let dir = std::env::temp_dir().join(format!(
            "kimi-client-configs-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir_string = dir.to_string_lossy().into_owned();
        let fetch = FakeFetch::new(vec![
            ok_envelope("cfg", json!({"foo": "disk"})),
            ok_envelope("cfg", json!({"foo": "fetch2"})),
        ]);
        let client = ClientConfigClient::new(environment("mainland-cn", Some("https://x.test"), Some(dir_string.clone())));
        let mut options = ClientConfigFetchOptions {
            fetch_impl: Some(fetch.clone()),
            now: Some(5000.0),
            ..Default::default()
        };
        assert_eq!(client.get("cfg", &RequiredFooSchema, &options).unwrap()["foo"], "disk");
        let expected_file = join_path(
            &dir_string,
            &format!(
                "{}.json",
                encode_uri_component("mainland-cn:/client_configs:cfg")
            ),
        );
        assert!(Path::new(&expected_file).exists());
        assert_eq!(
            encode_uri_component("a b:/é"),
            "a%20b%3A%2F%C3%A9"
        );
        client.reset(None, None);
        options.now = Some(6000.0);
        assert_eq!(client.get("cfg", &RequiredFooSchema, &options).unwrap()["foo"], "disk");
        assert_eq!(fetch.calls.lock().unwrap().len(), 1);
        options.now = Some(5000.0 + CONFIG_CACHE_TTL_MS + 1.0);
        assert_eq!(client.get("cfg", &RequiredFooSchema, &options).unwrap()["foo"], "fetch2");
        assert_eq!(fetch.calls.lock().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);

        let fetch2 = FakeFetch::new(vec![
            ok_envelope("cfg", json!({"foo": "a"})),
            ok_envelope("cfg", json!({"foo": "b"})),
        ]);
        let no_disk = ClientConfigClient::new(environment("mainland-cn", None, None));
        let options = ClientConfigFetchOptions {
            fetch_impl: Some(fetch2.clone()),
            cache_file: CacheFileOption::Disabled,
            now: Some(1.0),
            ..Default::default()
        };
        assert_eq!(no_disk.get("cfg", &RequiredFooSchema, &options).unwrap()["foo"], "a");
        assert_eq!(no_disk.get("cfg", &RequiredFooSchema, &options).unwrap()["foo"], "a");
        assert_eq!(fetch2.calls.lock().unwrap().len(), 1);
    }

    #[core::prelude::v1::test]
    fn writes_and_rejects_stale_or_invalid_disk_envelopes() {
        let dir = std::env::temp_dir().join(format!(
            "kimi-client-configs-envelope-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("entry.json");
        let file_string = file.to_string_lossy().into_owned();
        write_disk_cache(&file_string, &json!({"foo": "v"}), 100.0);
        let hit = read_disk_cache(&file_string, &RequiredFooSchema, 200.0).unwrap();
        assert_eq!(hit.fetchedAt, 100.0);
        assert_eq!(hit.data["foo"], "v");
        assert!(read_disk_cache(&file_string, &RequiredFooSchema, 100.0 + CONFIG_CACHE_TTL_MS).is_none());
        std::fs::write(&file, "{\"version\":2,\"fetchedAt\":100,\"config\":{\"foo\":\"v\"}}").unwrap();
        assert!(read_disk_cache(&file_string, &RequiredFooSchema, 200.0).is_none());
        std::fs::write(&file, "{\"version\":1,\"fetchedAt\":100,\"config\":{\"foo\":\"\"}}").unwrap();
        assert!(read_disk_cache(&file_string, &RequiredFooSchema, 200.0).is_none());
        assert!(read_disk_cache(&dir.join("missing.json").to_string_lossy(), &RequiredFooSchema, 200.0).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn cache_key_includes_region_path_and_name() {
        let dir = std::env::temp_dir().join("kimi-client-configs-key");
        let client = ClientConfigClient::new(environment(
            "global",
            Some("https://override.test///"),
            Some(dir.to_string_lossy().into_owned()),
        ));
        assert_eq!(client.base_url(), "https://override.test");
        assert_eq!(client.cache_key_for("cfg", None), "global:/client_configs:cfg");
        assert_eq!(
            client.cache_key_for("cfg", Some("/resource_configs")),
            "global:/resource_configs:cfg"
        );
        let options = ClientConfigFetchOptions {
            path: Some("/resource_configs".into()),
            ..Default::default()
        };
        let file = client.cache_file_for("cfg", &options).unwrap();
        assert!(file.contains("global%3A%2Fresource_configs%3Acfg.json"));
        let disabled = ClientConfigFetchOptions {
            cache_file: CacheFileOption::Disabled,
            ..Default::default()
        };
        assert!(client.cache_file_for("cfg", &disabled).is_none());
        let explicit = ClientConfigFetchOptions {
            cache_file: CacheFileOption::File("/tmp/explicit.json".into()),
            ..Default::default()
        };
        assert_eq!(
            client.cache_file_for("cfg", &explicit).as_deref(),
            Some("/tmp/explicit.json")
        );
    }
}