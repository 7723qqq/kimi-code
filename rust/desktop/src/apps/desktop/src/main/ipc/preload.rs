//! Port of `apps/desktop/src/main/ipc/preload.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/preload.ts";
pub const TS_LINES: usize = 16;
pub const GLOBAL_KEY: &str = "kimiDesktop";

pub type KimiDesktopApi = Value;

pub trait KimiDesktopBridges {
    fn window_bridge(&self) -> Map<String, Value>;
    fn release_bridge(&self) -> Map<String, Value>;
    fn system_bridge(&self) -> Map<String, Value>;
    fn browser_bridge(&self) -> Map<String, Value>;
}

pub fn kimi_desktop_api(bridges: &impl KimiDesktopBridges) -> KimiDesktopApi {
    let mut api = Map::new();
    for part in [bridges.window_bridge(), bridges.release_bridge(), bridges.system_bridge(), bridges.browser_bridge()] {
        for (key, value) in part {
            api.insert(key, value);
        }
    }
    Value::Object(api)
}

pub fn expose_kimi_desktop(bridges: &impl KimiDesktopBridges, mut expose: impl FnMut(&str, &KimiDesktopApi)) -> KimiDesktopApi {
    let api = kimi_desktop_api(bridges);
    expose(GLOBAL_KEY, &api);
    api
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Bridges;
    impl KimiDesktopBridges for Bridges {
        fn window_bridge(&self) -> Map<String, Value> { Map::from_iter([("minimize".into(), json!(1)), ("shared".into(), json!("w"))]) }
        fn release_bridge(&self) -> Map<String, Value> { Map::from_iter([("version".into(), json!("1"))]) }
        fn system_bridge(&self) -> Map<String, Value> { Map::from_iter([("msys2".into(), json!(true))]) }
        fn browser_bridge(&self) -> Map<String, Value> { Map::from_iter([("shared".into(), json!("b")), ("open".into(), json!(2))]) }
    }

    #[core::prelude::v1::test]
    fn merges_bridge_shape_and_exposes() {
        let mut exposed = Vec::new();
        let api = expose_kimi_desktop(&Bridges, |key, value| exposed.push((key.to_string(), value.clone())));
        assert_eq!(exposed[0].0, "kimiDesktop");
        assert_eq!(api["minimize"], json!(1));
        assert_eq!(api["version"], json!("1"));
        assert_eq!(api["msys2"], json!(true));
        assert_eq!(api["open"], json!(2));
        assert_eq!(api["shared"], json!("b"));
    }
}