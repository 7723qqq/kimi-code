//! Port of packages/app-components/src/settings/webBridgeExtension.ts.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WebBridgeExtensionLink {
    pub label: &'static str,
    pub url: &'static str,
}

pub const CHROME_WEB_BRIDGE: WebBridgeExtensionLink = WebBridgeExtensionLink {
    label: "Chrome",
    url: "https://chromewebstore.google.com/detail/kimi-webbridge/fldmhceldgbpfpkbgopacenieobmligc",
};

pub const EDGE_WEB_BRIDGE: WebBridgeExtensionLink = WebBridgeExtensionLink {
    label: "Edge",
    url: "https://microsoftedge.microsoft.com/addons/detail/kimi-webbridge/bnlffdbcfnanfbknnlaflhlhkocccckg",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebBridgeBrowser {
    Chrome,
    Edge,
}

pub fn webbridge_extension_link(browser: WebBridgeBrowser) -> WebBridgeExtensionLink {
    match browser {
        WebBridgeBrowser::Chrome => CHROME_WEB_BRIDGE,
        WebBridgeBrowser::Edge => EDGE_WEB_BRIDGE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn exposes_browser_store_links() {
        let chrome = webbridge_extension_link(WebBridgeBrowser::Chrome);
        assert_eq!(chrome.label, "Chrome");
        assert!(chrome.url.starts_with("https://chromewebstore.google.com/"));
        let edge = webbridge_extension_link(WebBridgeBrowser::Edge);
        assert_eq!(edge.label, "Edge");
        assert!(edge.url.starts_with("https://microsoftedge.microsoft.com/"));
    }
}