//! Port of `packages/product/src/resource-configs/common/definition.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use super::rules::ResourceConfigRules;

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/common/definition.ts";
pub const TS_LINES: usize = 15;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResourceConfigItem<T> {
    pub id: String,
    pub rules: ResourceConfigRules,
    pub content: T,
}

pub type ResourceConfigItemsFn = fn(&Value) -> Vec<Value>;
pub type ResourceConfigParseFn<T> = fn(&Value) -> Option<ResourceConfigItem<T>>;

pub struct ResourceConfigDefinition<T> {
    pub name: &'static str,
    pub client: &'static str,
    pub select: &'static str,
    pub items: ResourceConfigItemsFn,
    pub parse: ResourceConfigParseFn<T>,
}

impl<T> ResourceConfigDefinition<T> {
    pub fn items(&self, config: &Value) -> Vec<Value> {
        (self.items)(config)
    }

    pub fn parse(&self, raw: &Value) -> Option<ResourceConfigItem<T>> {
        (self.parse)(raw)
    }
}
