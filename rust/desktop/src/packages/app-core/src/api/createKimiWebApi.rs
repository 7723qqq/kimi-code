//! Port of `packages/app-core/src/api/createKimiWebApi.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::pathEncoding::url_escape_segment;
use serde_json::Value;
use std::sync::Arc;

pub const TS_SOURCE: &str = "packages/app-core/src/api/createKimiWebApi.ts";
pub const TS_LINES: usize = 25;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreateKimiWebApiDeps {
    pub origin: String,
    pub identity: Value,
    pub tracer: Value,
    pub credentialStore: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DaemonKimiWebApiConfig {
    pub origin: String,
    pub identity: Value,
    pub tracer: Value,
    pub credential_store: Value,
    pub include_hosts: bool,
}

pub trait KimiWebApiClient: Send + Sync {
    fn config(&self) -> DaemonKimiWebApiConfig;
}

#[derive(Clone)]
pub struct DesktopKimiWebApiClient {
    pub config: DaemonKimiWebApiConfig,
    client: Arc<crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi>,
}

impl KimiWebApiClient for DesktopKimiWebApiClient {
    fn config(&self) -> DaemonKimiWebApiConfig { self.config.clone() }
}

impl crate::packages::app_client::src::client::deps::KimiWebApi for DesktopKimiWebApiClient {
    fn call(&self, method: &str, params: &Value) -> Result<Value, String> { self.client.call(method, params) }
}

pub struct DesktopKimiWebApiFactory {
    http: crate::packages::app_core::src::api::daemon::http::Http,
    root_origin: String,
}

impl DesktopKimiWebApiFactory {
    pub fn new(http: crate::packages::app_core::src::api::daemon::http::Http) -> Self {
        let root_origin = if http.addr.starts_with("http://") || http.addr.starts_with("https://") { http.addr.clone() } else { format!("http://{}", http.addr) };
        Self { http, root_origin }
    }
}

impl KimiWebApiFactory for DesktopKimiWebApiFactory {
    type Client = DesktopKimiWebApiClient;
    fn daemon_client(&self, config: DaemonKimiWebApiConfig) -> Arc<Self::Client> {
        let client = crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi::new(self.http.clone());
        let prefix = format!("{}/api/v1/hosts/", self.root_origin.trim_end_matches('/'));
        let client = config.origin.strip_prefix(&prefix).and_then(|rest| rest.strip_suffix("/proxy"))
            .map(|host| client.for_host(&crate::packages::app_core::src::api::pathEncoding::percent_decode(host))).unwrap_or(client);
        Arc::new(DesktopKimiWebApiClient { config, client: Arc::new(client) })
    }
    fn host_router(&self, primary: Arc<Self::Client>, _client_for_host: &mut dyn FnMut(&str) -> Arc<Self::Client>) -> Arc<Self::Client> { primary }
}

pub fn create_desktop_kimi_web_api(http: crate::packages::app_core::src::api::daemon::http::Http) -> Arc<crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi> {
    let factory = DesktopKimiWebApiFactory::new(http);
    let api = createKimiWebApi(&CreateKimiWebApiDeps { origin: factory.root_origin.clone(), ..Default::default() }, &factory);
    api.client.clone()
}

pub trait KimiWebApiFactory {
    type Client: KimiWebApiClient + 'static;
    fn daemon_client(&self, config: DaemonKimiWebApiConfig) -> Arc<Self::Client>;
    fn host_router(
        &self,
        primary: Arc<Self::Client>,
        client_for_host: &mut dyn FnMut(&str) -> Arc<Self::Client>,
    ) -> Arc<Self::Client>;
}

pub fn host_proxy_origin(origin: &str, host_id: &str) -> String {
    format!("{}/api/v1/hosts/{}/proxy", origin, url_escape_segment(host_id))
}

pub fn createKimiWebApi<F: KimiWebApiFactory>(deps: &CreateKimiWebApiDeps, factory: &F) -> Arc<F::Client> {
    let base = DaemonKimiWebApiConfig {
        origin: deps.origin.clone(),
        identity: deps.identity.clone(),
        tracer: deps.tracer.clone(),
        credential_store: deps.credentialStore.clone(),
        include_hosts: true,
    };
    let primary = factory.daemon_client(base.clone());
    let origin = deps.origin.clone();
    let mut for_host = |host_id: &str| {
        factory.daemon_client(DaemonKimiWebApiConfig {
            origin: host_proxy_origin(&origin, host_id),
            include_hosts: false,
            ..base.clone()
        })
    };
    factory.host_router(primary, &mut for_host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Clone, Debug, PartialEq)]
    struct Client(DaemonKimiWebApiConfig, Vec<DaemonKimiWebApiConfig>);
    impl KimiWebApiClient for Client {
        fn config(&self) -> DaemonKimiWebApiConfig { self.0.clone() }
    }
    struct Factory(RefCell<Vec<DaemonKimiWebApiConfig>>);
    impl KimiWebApiFactory for Factory {
        type Client = Client;
        fn daemon_client(&self, config: DaemonKimiWebApiConfig) -> Arc<Client> {
            self.0.borrow_mut().push(config.clone());
            Arc::new(Client(config, vec![]))
        }
        fn host_router(&self, primary: Arc<Client>, client_for_host: &mut dyn FnMut(&str) -> Arc<Client>) -> Arc<Client> {
            let secondary = client_for_host("a/b");
            Arc::new(Client(primary.0.clone(), vec![secondary.0.clone()]))
        }
    }

    #[core::prelude::v1::test]
    fn creates_primary_and_host_proxy_clients() {
        assert_eq!(host_proxy_origin("https://kimi.test", "host a/b"), "https://kimi.test/api/v1/hosts/host%20a%2Fb/proxy");
        let factory = Factory(RefCell::new(vec![]));
        let deps = CreateKimiWebApiDeps { origin: "https://kimi.test".into(), identity: Value::from("id"), tracer: Value::Null, credentialStore: Value::Null };
        let api = createKimiWebApi(&deps, &factory);
        assert!(api.0.include_hosts);
        assert_eq!(api.0.origin, "https://kimi.test");
        assert!(!api.1[0].include_hosts);
        assert_eq!(api.1[0].origin, "https://kimi.test/api/v1/hosts/a%2Fb/proxy");
        assert_eq!(api.1[0].identity, Value::from("id"));
    }
}