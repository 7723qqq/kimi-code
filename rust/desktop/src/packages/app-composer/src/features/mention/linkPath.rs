use crate::packages::app_composer::src::model::link_codec::decode_uri_component_or_raw;

pub fn mention_href_to_path(href: &str) -> String {
    decode_uri_component_or_raw(href)
}

#[cfg(test)]
mod tests {
    use super::mention_href_to_path;

    #[core::prelude::v1::test]
    fn decodes_percent_encoded_paths_and_keeps_invalid_input() {
        assert_eq!(mention_href_to_path("src/a%20b.ts"), "src/a b.ts");
        assert_eq!(mention_href_to_path("src/%E4%B8%AD.ts"), "src/中.ts");
        assert_eq!(mention_href_to_path("src/%ZZ.ts"), "src/%ZZ.ts");
    }
}