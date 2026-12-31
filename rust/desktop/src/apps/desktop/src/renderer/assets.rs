//! Embedded Kimi desktop static assets (SVG icons, PNG app icons, favicon).
//! Falls back to `gpui_kit::assets::Assets` for built-in Lucide icons.
#![allow(dead_code)]

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

const EMBEDDED_ASSETS: &[(&str, &[u8])] = &[
    ("kimi/add-conversation.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/add-conversation.svg")),
    ("kimi/add.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/add.svg")),
    ("kimi/archive.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/archive.svg")),
    ("kimi/arrow-down.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/arrow-down.svg")),
    ("kimi/arrow-left.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/arrow-left.svg")),
    ("kimi/arrow-right.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/arrow-right.svg")),
    ("kimi/arrow-up.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/arrow-up.svg")),
    ("kimi/at.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/at.svg")),
    ("kimi/browser-pointer.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/browser-pointer.svg")),
    ("kimi/browser.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/browser.svg")),
    ("kimi/check-check.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/check-check.svg")),
    ("kimi/check.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/check.svg")),
    ("kimi/checkbox-checked.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/checkbox-checked.svg")),
    ("kimi/chevron-down.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/chevron-down.svg")),
    ("kimi/chevron-right.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/chevron-right.svg")),
    ("kimi/chevron-up.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/chevron-up.svg")),
    ("kimi/circle-check-filled.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/circle-check-filled.svg")),
    ("kimi/circle-check.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/circle-check.svg")),
    ("kimi/circle-empty.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/circle-empty.svg")),
    ("kimi/clip.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/clip.svg")),
    ("kimi/clock.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/clock.svg")),
    ("kimi/close.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/close.svg")),
    ("kimi/collapse.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/collapse.svg")),
    ("kimi/comment.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/comment.svg")),
    ("kimi/copy.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/copy.svg")),
    ("kimi/dark-mode.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/dark-mode.svg")),
    ("kimi/download.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/download.svg")),
    ("kimi/edit.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/edit.svg")),
    ("kimi/expand.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/expand.svg")),
    ("kimi/feedback.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/feedback.svg")),
    ("kimi/file-text.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/file-text.svg")),
    ("kimi/file.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/file.svg")),
    ("kimi/folder-jump.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/folder-jump.svg")),
    ("kimi/folder-open.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/folder-open.svg")),
    ("kimi/folder-plus.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/folder-plus.svg")),
    ("kimi/folder-tree.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/folder-tree.svg")),
    ("kimi/folder.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/folder.svg")),
    ("kimi/follow-system.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/follow-system.svg")),
    ("kimi/full-access.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/full-access.svg")),
    ("kimi/gen-title.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/gen-title.svg")),
    ("kimi/git-branch-cloud.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/git-branch-cloud.svg")),
    ("kimi/git-fork-cloud.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/git-fork-cloud.svg")),
    ("kimi/git-fork-off.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/git-fork-off.svg")),
    ("kimi/globe.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/globe.svg")),
    ("kimi/grip.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/grip.svg")),
    ("kimi/hand.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/hand.svg")),
    ("kimi/histogram.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/histogram.svg")),
    ("kimi/image-failed.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/image-failed.svg")),
    ("kimi/image.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/image.svg")),
    ("kimi/info.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/info.svg")),
    ("kimi/key-arrow-down.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-arrow-down.svg")),
    ("kimi/key-arrow-left.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-arrow-left.svg")),
    ("kimi/key-arrow-right.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-arrow-right.svg")),
    ("kimi/key-arrow-up.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-arrow-up.svg")),
    ("kimi/key-backspace.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-backspace.svg")),
    ("kimi/key-command.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-command.svg")),
    ("kimi/key-control.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-control.svg")),
    ("kimi/key-enter.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-enter.svg")),
    ("kimi/key-option.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-option.svg")),
    ("kimi/key-plus.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-plus.svg")),
    ("kimi/key-shift.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-shift.svg")),
    ("kimi/key-tab.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/key-tab.svg")),
    ("kimi/keyboard.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/keyboard.svg")),
    ("kimi/kimi.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/kimi.svg")),
    ("kimi/left-panel-expand.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/left-panel-expand.svg")),
    ("kimi/left-panel.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/left-panel.svg")),
    ("kimi/light-mode.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/light-mode.svg")),
    ("kimi/link.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/link.svg")),
    ("kimi/list.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/list.svg")),
    ("kimi/mail.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/mail.svg")),
    ("kimi/mcp.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/mcp.svg")),
    ("kimi/microscope.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/microscope.svg")),
    ("kimi/minus.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/minus.svg")),
    ("kimi/model.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/model.svg")),
    ("kimi/more.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/more.svg")),
    ("kimi/music.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/music.svg")),
    ("kimi/pause.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/pause.svg")),
    ("kimi/pencil.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/pencil.svg")),
    ("kimi/pin-to-top.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/pin-to-top.svg")),
    ("kimi/play.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/play.svg")),
    ("kimi/plugin.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/plugin.svg")),
    ("kimi/power.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/power.svg")),
    ("kimi/question.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/question.svg")),
    ("kimi/refresh.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/refresh.svg")),
    ("kimi/right-panel-expand.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/right-panel-expand.svg")),
    ("kimi/right-panel.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/right-panel.svg")),
    ("kimi/robot.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/robot.svg")),
    ("kimi/screenshot.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/screenshot.svg")),
    ("kimi/search.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/search.svg")),
    ("kimi/send.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/send.svg")),
    ("kimi/server.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/server.svg")),
    ("kimi/session-info.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/session-info.svg")),
    ("kimi/setting.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/setting.svg")),
    ("kimi/shield-question.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/shield-question.svg")),
    ("kimi/side-chat.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/side-chat.svg")),
    ("kimi/sign-in.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/sign-in.svg")),
    ("kimi/sign-out.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/sign-out.svg")),
    ("kimi/skill.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/skill.svg")),
    ("kimi/sliders.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/sliders.svg")),
    ("kimi/stop.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/stop.svg")),
    ("kimi/tab-close-others.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/tab-close-others.svg")),
    ("kimi/tab-close-right.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/tab-close-right.svg")),
    ("kimi/tab-new-right.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/tab-new-right.svg")),
    ("kimi/target.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/target.svg")),
    ("kimi/task.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/task.svg")),
    ("kimi/terminal.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/terminal.svg")),
    ("kimi/thinking.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/thinking.svg")),
    ("kimi/todo.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/todo.svg")),
    ("kimi/translate.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/translate.svg")),
    ("kimi/trash.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/trash.svg")),
    ("kimi/undo.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/undo.svg")),
    ("kimi/unpin-from-top.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/unpin-from-top.svg")),
    ("kimi/user.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/user.svg")),
    ("kimi/view-switch.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/view-switch.svg")),
    ("kimi/warning.svg", include_bytes!("../../../../../assets/packages/app-ui/src/icons/kimi/warning.svg")),
    ("feedback/add-media.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/add-media.svg")),
    ("feedback/checked-option.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/checked-option.svg")),
    ("feedback/dialog-close.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/dialog-close.svg")),
    ("feedback/dislike.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/dislike.svg")),
    ("feedback/drop-full.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/drop-full.svg")),
    ("feedback/drop-media.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/drop-media.svg")),
    ("feedback/help.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/help.svg")),
    ("feedback/like.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/like.svg")),
    ("feedback/play-media.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/play-media.svg")),
    ("feedback/remove-media.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/remove-media.svg")),
    ("feedback/submit-error.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/submit-error.svg")),
    ("feedback/unchecked-option.svg", include_bytes!("../../../../../assets/apps/desktop/src/renderer/components/feedback/assets/unchecked-option.svg")),
    ("app-icons/arc.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/arc.png")),
    ("app-icons/brave.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/brave.png")),
    ("app-icons/chrome.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/chrome.png")),
    ("app-icons/cursor.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/cursor.png")),
    ("app-icons/edge.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/edge.png")),
    ("app-icons/explorer.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/explorer.png")),
    ("app-icons/finder.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/finder.png")),
    ("app-icons/firefox.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/firefox.png")),
    ("app-icons/ghostty.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/ghostty.png")),
    ("app-icons/git-bash.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/git-bash.png")),
    ("app-icons/iterm2.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/iterm2.png")),
    ("app-icons/kitty.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/kitty.png")),
    ("app-icons/preview.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/preview.png")),
    ("app-icons/safari.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/safari.png")),
    ("app-icons/terminal.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/terminal.png")),
    ("app-icons/vscode-insiders.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/vscode-insiders.png")),
    ("app-icons/vscode.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/vscode.png")),
    ("app-icons/warp.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/warp.png")),
    ("app-icons/windows-terminal.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/windows-terminal.png")),
    ("app-icons/xcode.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/xcode.png")),
    ("app-icons/zed.png", include_bytes!("../../../../../assets/apps/desktop/src/renderer/assets/app-icons/zed.png")),
    ("favicon.ico", include_bytes!("../../../../../assets/apps/desktop/src/renderer/public/favicon.ico")),
];

#[derive(Clone, Copy, Debug, Default)]
pub struct KimiAssets;

impl KimiAssets {
    pub fn embedded_count() -> usize {
        EMBEDDED_ASSETS.len()
    }

    pub fn lookup(path: &str) -> Option<&'static [u8]> {
        EMBEDDED_ASSETS
            .iter()
            .find_map(|(k, v)| if *k == path { Some(*v) } else { None })
    }
}

impl AssetSource for KimiAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = Self::lookup(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items: Vec<SharedString> = EMBEDDED_ASSETS
            .iter()
            .map(|(k, _)| *k)
            .filter(|k| k.starts_with(path))
            .map(SharedString::from)
            .collect();
        if let Ok(mut fallback) = gpui_kit::assets::Assets.list(path) {
            items.append(&mut fallback);
        }
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn embeds_every_kimi_svg_feedback_svg_app_icon_and_favicon() {
        assert!(KimiAssets::embedded_count() >= 145);
        for (key, bytes) in EMBEDDED_ASSETS {
            assert!(!bytes.is_empty(), "empty embedded asset: {key}");
        }
        assert!(KimiAssets::lookup("kimi/kimi.svg").is_some());
        assert!(KimiAssets::lookup("kimi/terminal.svg").is_some());
        assert!(KimiAssets::lookup("app-icons/vscode.png").is_some());
        assert!(KimiAssets::lookup("feedback/like.svg").is_some());
        assert!(KimiAssets::lookup("favicon.ico").is_some());
        let loaded = KimiAssets.load("kimi/terminal.svg").unwrap().unwrap();
        assert!(std::str::from_utf8(&loaded).unwrap().contains("<svg"));
        let listed = KimiAssets.list("kimi/").unwrap();
        assert!(listed.len() >= 110);
    }
}
