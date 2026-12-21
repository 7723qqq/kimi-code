//! Port of `apps/desktop/src/main/browser/browser-link-click-script.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-link-click-script.ts";
pub const TS_LINES: usize = 32;
pub const BROWSER_LINK_CLICK_MAX_AGE_MS: u64 = 5000;
pub const BROWSER_LINK_CLICK_QUERY_TIMEOUT_MS: u64 = 1000;

pub fn browser_link_click_tracking_script() -> String {
    r#"(() => {
    if (globalThis.__kimiBrowserLinkClick) return;
    const state = globalThis.__kimiBrowserLinkClick = { last: null };
    const linkUrl = node => {
      if (node instanceof HTMLAnchorElement || node instanceof HTMLAreaElement) return node.href || null;
      if (!(node instanceof SVGAElement)) return null;
      const value = node.href.baseVal || node.getAttributeNS('http://www.w3.org/1999/xlink', 'href');
      if (!value) return null;
      try { return new URL(value, node.baseURI).href; } catch { return null; }
    };
    const record = event => {
      let url = null;
      for (const node of event.composedPath()) if ((url = linkUrl(node)) !== null) break;
      state.last = event.isTrusted && event.button !== 2 && url !== null ? { url, at: Date.now() } : null;
    };
    addEventListener('click', record, true);
    addEventListener('auxclick', record, true);
  })()"#
        .to_string()
}

pub fn browser_link_clicked_script(url: &str) -> String {
    let url_json = serde_json::to_string(url).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
    const state = globalThis.__kimiBrowserLinkClick;
    const last = state?.last;
    if (state) state.last = null;
    return last != null && last.url === {url_json} && Date.now() - last.at < {BROWSER_LINK_CLICK_MAX_AGE_MS};
  }})()"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn scripts_embed_url_and_guard_duplicate_install() {
        let tracking = browser_link_click_tracking_script();
        assert!(tracking.contains("__kimiBrowserLinkClick"));
        assert!(tracking.contains("auxclick"));
        let clicked = browser_link_clicked_script("https://example.com/a\"b");
        assert!(clicked.contains(r#""https://example.com/a\"b""#));
        assert!(clicked.contains("5000"));
    }
}