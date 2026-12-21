//! Port of `apps/desktop/src/renderer/lib/desktopFailureToasts.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/desktopFailureToasts.ts";
pub const TS_LINES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyLink {
    pub label: String,
    pub copied_label: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppNotice {
    pub severity: String,
    pub title: String,
    pub message: String,
    pub copy_link: Option<CopyLink>,
}

pub fn desktop_failure_notice(
    kind: &str,
    t: &impl Fn(&str) -> String,
    url: Option<&str>,
) -> AppNotice {
    let prefix = if kind == "external-link" { "externalLinkOpenFailed" } else { "screenshotSaveFailed" };
    AppNotice {
        severity: "warning".to_string(),
        title: t(&format!("app.{prefix}Title")),
        message: t(&format!("app.{prefix}Message")),
        copy_link: if kind == "external-link" {
            url.map(|u| CopyLink {
                label: t("app.externalLinkOpenFailedCopy"),
                copied_label: t("app.externalLinkOpenFailedCopied"),
                url: u.to_string(),
            })
        } else {
            None
        },
    }
}

pub fn observe_desktop_failure_toasts(
    subscribe: Option<Box<dyn Fn(Box<dyn Fn(&str, Option<&str>)>) -> Box<dyn Fn()>>>,
    notify: impl Fn(AppNotice) + 'static,
    t: impl Fn(&str) -> String + 'static,
) -> Box<dyn Fn()> {
    match subscribe {
        Some(sub) => {
            let off = sub(Box::new(move |kind, url| {
                notify(desktop_failure_notice(kind, &t, url));
            }));
            off
        }
        None => Box::new(|| {}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_notice_with_optional_copy_link() {
        let t = |k: &str| k.to_string();
        let n = desktop_failure_notice("external-link", &t, Some("https://x"));
        assert_eq!(n.title, "app.externalLinkOpenFailedTitle");
        assert_eq!(n.copy_link.unwrap().url, "https://x");
        let n2 = desktop_failure_notice("screenshot", &t, Some("https://x"));
        assert_eq!(n2.title, "app.screenshotSaveFailedTitle");
        assert!(n2.copy_link.is_none());
    }
}