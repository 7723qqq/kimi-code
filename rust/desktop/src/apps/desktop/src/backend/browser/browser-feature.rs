//! Port of `apps/desktop/src/backend/browser/browser-feature.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/backend/browser/browser-feature.ts";
pub const TS_LINES: usize = 19;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceContribution {
    pub lifecycle_scope: &'static str,
    pub contract: &'static str,
    pub implementation: &'static str,
    pub activation: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentServiceContribution {
    pub contract: &'static str,
    pub implementation: &'static str,
    pub activation: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostBrowserFeature {
    pub services: Vec<ServiceContribution>,
    pub agent_services: Vec<AgentServiceContribution>,
}

impl Default for HostBrowserFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl HostBrowserFeature {
    pub const NAME: &'static str = "hostBrowser";

    pub fn new() -> Self {
        Self {
            services: vec![ServiceContribution {
                lifecycle_scope: "Session",
                contract: "ISessionHostBrowserService",
                implementation: "SessionHostBrowserService",
                activation: "OnScopeCreated",
            }],
            agent_services: vec![AgentServiceContribution {
                contract: "IAgentHostBrowserService",
                implementation: "AgentHostBrowserService",
                activation: "OnScopeCreated",
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn contributes_session_and_agent_services() {
        let feature = HostBrowserFeature::new();
        assert_eq!(HostBrowserFeature::NAME, "hostBrowser");
        assert_eq!(feature.services.len(), 1);
        assert_eq!(feature.services[0].contract, "ISessionHostBrowserService");
        assert_eq!(feature.agent_services[0].contract, "IAgentHostBrowserService");
        assert_eq!(feature.agent_services[0].activation, "OnScopeCreated");
    }
}