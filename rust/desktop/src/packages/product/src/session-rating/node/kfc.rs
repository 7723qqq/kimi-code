//! Port of `packages/product/src/session-rating/node/kfc.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
pub const TS_SOURCE: &str = "packages/product/src/session-rating/node/kfc.ts";
pub const TS_LINES: usize = 11;
pub const TS_FUNCTIONS: &[&str] = &["kfcModelIdOf"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RatingModelRoute {
    pub model_id: Option<String>,
    pub base_url: Option<String>,
}
pub fn is_managed_kimi_code_base_url(base_url: Option<&str>) -> bool {
    let Some(url) = base_url else { return false; };
    url.starts_with("https://")
        && ["kimi.com", "moonshot.cn", "moonshot.ai"]
            .iter()
            .any(|host| url.contains(&format!("://{host}")) || url.contains(&format!(".{host}")))
}
pub fn kfc_model_id_of(route: &RatingModelRoute) -> Option<String> {
    let model = route.model_id.as_deref()?;
    if !is_managed_kimi_code_base_url(route.base_url.as_deref()) {
        return None;
    }
    Some(model.to_string())
}
#[cfg(test)]
mod tests {
    use super::{kfc_model_id_of, RatingModelRoute};
    #[test]
    fn only_returns_model_for_managed_base_url() {
        let managed = RatingModelRoute {
            model_id: Some("kimi-k2".into()),
            base_url: Some("https://api.kimi.com/v1".into()),
        };
        assert_eq!(kfc_model_id_of(&managed).as_deref(), Some("kimi-k2"));
        let custom = RatingModelRoute {
            model_id: Some("kimi-k2".into()),
            base_url: Some("https://example.com/v1".into()),
        };
        assert_eq!(kfc_model_id_of(&custom), None);
    }
}