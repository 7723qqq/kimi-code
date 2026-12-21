//! Port of `packages/app-composer/src/features/mention/icons.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::shared::icons::icon_svg;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/mention/icons.ts";
pub const TS_LINES: usize = 16;

pub fn file_mention_icon_svg(path: &str, _name: Option<&str>, is_folder: Option<bool>) -> String {
    if is_folder.unwrap_or(false) || path.ends_with('/') {
        icon_svg("folder", "sm")
    } else {
        icon_svg("file", "sm")
    }
}

pub fn mention_icon_svg(kind: &str, path: &str, name: Option<&str>) -> String {
    if kind == "skill" {
        return icon_svg("skill", "sm");
    }
    file_mention_icon_svg(path, name, Some(kind == "folder"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn picks_folder_file_and_skill_icons() {
        let folder = file_mention_icon_svg("/a/", None, None);
        let file = file_mention_icon_svg("/a/b.rs", None, None);
        assert_eq!(folder, icon_svg("folder", "sm"));
        assert_eq!(file, icon_svg("file", "sm"));
        assert_ne!(folder, file);
        assert_eq!(mention_icon_svg("skill", "/x", Some("x")), icon_svg("skill", "sm"));
        assert_eq!(mention_icon_svg("folder", "/x", Some("x")), icon_svg("folder", "sm"));
    }
}