//! Port of `apps/desktop/src/renderer/components/mobile/MobileChatHeader.vue` (315 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/MobileChatHeader.vue";
pub const TS_LINES: usize = 315;

pub const TS_FUNCTIONS: &[&str] = &["permIcon", "validatedRename"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn mobile_chat_header_el(props: &Props, th: Theme) -> Div {
    div()
        .h(px(48.))
        .flex_none()
        .border_b(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .px(px(12.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .when(props.showBack, |d| d.child(div().text_color(th.muted).child("‹")))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(th.text).truncate().child(props.title.clone()))
                .when(!props.subtitle.is_empty(), |d| d.child(div().text_size(px(11.)).text_color(th.faint).truncate().child(props.subtitle.clone()))),
        )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub title: String,
    pub subtitle: String,
    pub permission: String,
    pub showBack: bool,
    pub canManageSession: bool,
    pub pinned: bool,
}

pub struct MobilePermissionOption {
    pub mode: &'static str,
    pub icon: &'static str,
    pub label_key: &'static str,
    pub desc_key: &'static str,
}

pub const PERM_OPTIONS: [MobilePermissionOption; 3] = [
    MobilePermissionOption {
        mode: "manual",
        icon: "hand",
        label_key: "status.permissionManual",
        desc_key: "status.permissionManualDesc",
    },
    MobilePermissionOption {
        mode: "yolo",
        icon: "shield-question",
        label_key: "status.permissionYolo",
        desc_key: "status.permissionYoloDesc",
    },
    MobilePermissionOption {
        mode: "auto",
        icon: "full-access",
        label_key: "status.permissionAuto",
        desc_key: "status.permissionAutoDesc",
    },
];

pub fn perm_icon(mode: &str) -> &'static str {
    PERM_OPTIONS
        .iter()
        .find(|opt| opt.mode == mode)
        .map(|opt| opt.icon)
        .unwrap_or("hand")
}

pub fn validated_rename(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MobileChatHeaderEvent {
    Back,
    SetPermission(String),
    Rename(String),
    TogglePin,
    Fork,
    OpenSideChat,
    Archive,
    DeleteSession,
}

#[derive(Clone, Debug)]
pub struct MobileChatHeaderState {
    pub props: Props,
    pub perm_open: bool,
    pub menu_open: bool,
    pub rename_open: bool,
    pub rename_value: String,
    pub events: Vec<MobileChatHeaderEvent>,
}

impl Default for MobileChatHeaderState {
    fn default() -> Self {
        Self {
            props: Props {
                permission: "manual".into(),
                showBack: true,
                ..Props::default()
            },
            perm_open: false,
            menu_open: false,
            rename_open: false,
            rename_value: String::new(),
            events: Vec::new(),
        }
    }
}

impl MobileChatHeaderState {
    pub fn perm_icon(&self) -> &'static str {
        perm_icon(&self.props.permission)
    }

    pub fn choose_perm(&mut self, mode: &str) -> bool {
        if !PERM_OPTIONS.iter().any(|option| option.mode == mode) {
            return false;
        }
        self.events
            .push(MobileChatHeaderEvent::SetPermission(mode.to_string()));
        self.perm_open = false;
        true
    }

    pub fn start_rename(&mut self) -> bool {
        if !self.props.canManageSession {
            return false;
        }
        self.menu_open = false;
        self.rename_value = self.props.title.clone();
        self.rename_open = true;
        true
    }

    pub fn submit_rename(&mut self) -> Option<String> {
        let title = validated_rename(&self.rename_value)?;
        self.events.push(MobileChatHeaderEvent::Rename(title.clone()));
        self.rename_open = false;
        Some(title)
    }

    pub fn back(&mut self) {
        self.events.push(MobileChatHeaderEvent::Back);
    }

    pub fn toggle_menu(&mut self) -> bool {
        self.menu_open = !self.menu_open;
        self.menu_open
    }

    pub fn toggle_pin(&mut self) {
        self.menu_open = false;
        self.events.push(MobileChatHeaderEvent::TogglePin);
    }

    pub fn fork(&mut self) {
        self.menu_open = false;
        self.events.push(MobileChatHeaderEvent::Fork);
    }

    pub fn open_side_chat(&mut self) {
        self.menu_open = false;
        self.events.push(MobileChatHeaderEvent::OpenSideChat);
    }

    pub fn archive(&mut self) {
        self.menu_open = false;
        self.events.push(MobileChatHeaderEvent::Archive);
    }

    pub fn delete_session(&mut self) {
        self.menu_open = false;
        self.events.push(MobileChatHeaderEvent::DeleteSession);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_permission_icons_and_trims_rename() {
        assert_eq!(perm_icon("manual"), "hand");
        assert_eq!(perm_icon("yolo"), "shield-question");
        assert_eq!(perm_icon("auto"), "full-access");
        assert_eq!(perm_icon("unknown"), "hand");
        assert_eq!(validated_rename("  New  ").as_deref(), Some("New"));
        assert_eq!(validated_rename("   "), None);
    }
}
