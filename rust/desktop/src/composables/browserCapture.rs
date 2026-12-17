// Browser capture/reference parsing (shared/browser-annotation*.ts, browser-reference).

#[derive(Clone, Debug)]
struct BrowserCaptureScreenshotData {
    attachment_id: String,
    crop: (f64, f64, f64, f64),
    pixel_width: i64,
    pixel_height: i64,
}

#[derive(Clone, Debug)]
struct BrowserCaptureData {
    id: String,
    binding_id: Option<String>,
    ordinal: i64,
    label: String,
    captured_at: String,
    captured_ms: i64,
    page_url: String,
    page_title: String,
    is_region: bool,
    tag_name: String,
    attributes: Vec<(String, String)>,
    attributes_truncated: bool,
    role: Option<String>,
    accessible_name: Option<String>,
    text: Option<String>,
    selector: Option<String>,
    xpath: Option<String>,
    frame_path: Vec<String>,
    bounds: (f64, f64, f64, f64),
    viewport: (f64, f64, f64, f64, f64, f64),
    screenshot: Option<BrowserCaptureScreenshotData>,
    tab_id: String,
}

#[derive(Clone, Debug)]
struct BrowserReferenceData {
    id: String,
    capture_id: String,
    comment: Option<String>,
    include_screenshot: Option<bool>,
}

#[derive(Clone, Debug)]
struct BrowserAnnotationPending {
    capture_id: String,
    existing_ref: Option<String>,
    read_only: bool,
}

fn browser_ref_id_valid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn browser_capture_days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn browser_capture_civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn browser_format_iso_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let rem = ms.rem_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (y, mo, d) = browser_capture_civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}.{rem:03}Z",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

fn browser_capture_epoch_ms(value: &str) -> Option<i64> {
    let b = value.as_bytes();
    if b.len() != 24
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'.'
        || b[23] != b'Z'
    {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<i64> {
        let mut n: i64 = 0;
        for &c in &b[from..to] {
            if !c.is_ascii_digit() {
                return None;
            }
            n = n * 10 + (c - b'0') as i64;
        }
        Some(n)
    };
    let (y, mo, d, h, mi, s, msec) = (
        num(0, 4)?,
        num(5, 7)?,
        num(8, 10)?,
        num(11, 13)?,
        num(14, 16)?,
        num(17, 19)?,
        num(20, 23)?,
    );
    if !(1..=12).contains(&mo) || d < 1 || d > 31 || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    let days = browser_capture_days_from_civil(y, mo, d);
    let ms = (((days * 86400 + h * 3600 + mi * 60 + s) * 1000) + msec) as i64;
    if browser_format_iso_ms(ms) != value {
        return None;
    }
    Some(ms)
}

fn browser_format_abs_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (y, mo, d) = browser_capture_civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02}",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

fn browser_capture_rect(value: &Value) -> Option<(f64, f64, f64, f64)> {
    let num = |k: &str, min: f64, max: f64| -> Option<f64> {
        let v = value.get(k)?.as_f64()?;
        if v.is_finite() && v >= min && v <= max {
            Some(v)
        } else {
            None
        }
    };
    Some((
        num("x", -1_000_000.0, 1_000_000.0)?,
        num("y", -1_000_000.0, 1_000_000.0)?,
        num("width", 0.01, 1_000_000.0)?,
        num("height", 0.01, 1_000_000.0)?,
    ))
}

fn parse_browser_capture(value: &Value, tab_id: &str) -> Option<BrowserCaptureData> {
    let binding_id = match value.get("bindingId") {
        None => None,
        Some(v) => {
            let s = v.as_str()?;
            if !browser_ref_id_valid(s) {
                return None;
            }
            Some(s.to_string())
        }
    };
    if value.get("version").and_then(Value::as_i64) != Some(1) {
        return None;
    }
    let id = value.get("id").and_then(Value::as_str)?;
    if !browser_ref_id_valid(id) {
        return None;
    }
    let ordinal = value.get("ordinal").and_then(Value::as_i64)?;
    if ordinal < 1 || ordinal > 1_000_000 {
        return None;
    }
    let label = value.get("label").and_then(Value::as_str)?;
    if label.is_empty() || label.chars().count() > 256 {
        return None;
    }
    let captured_at = value.get("capturedAt").and_then(Value::as_str)?;
    let captured_ms = browser_capture_epoch_ms(captured_at)?;
    let page = value.get("page")?;
    let page_url = page.get("url").and_then(Value::as_str)?;
    let page_title = page.get("title").and_then(Value::as_str)?;
    if page_url.chars().count() > 32_768 || page_title.chars().count() > 1_024 {
        return None;
    }
    let lower_url = page_url.to_ascii_lowercase();
    if !(lower_url.starts_with("http://")
        || lower_url.starts_with("https://")
        || lower_url.starts_with("file:"))
    {
        return None;
    }
    let target = value.get("target")?;
    let bounds = browser_capture_rect(target.get("bounds")?)?;
    let kind = target.get("kind").and_then(Value::as_str)?;
    let mut out = BrowserCaptureData {
        id: id.to_string(),
        binding_id,
        ordinal,
        label: label.to_string(),
        captured_at: captured_at.to_string(),
        captured_ms,
        page_url: page_url.to_string(),
        page_title: page_title.to_string(),
        is_region: false,
        tag_name: String::new(),
        attributes: Vec::new(),
        attributes_truncated: false,
        role: None,
        accessible_name: None,
        text: None,
        selector: None,
        xpath: None,
        frame_path: Vec::new(),
        bounds,
        viewport: (0.0, 0.0, 0.0, 0.0, 1.0, 1.0),
        screenshot: None,
        tab_id: tab_id.to_string(),
    };
    if kind == "region" {
        out.is_region = true;
    } else if kind == "element" {
        let tag = target.get("tagName").and_then(Value::as_str)?;
        if tag.is_empty() || tag.chars().count() > 128 {
            return None;
        }
        out.tag_name = tag.to_string();
        let opt_text = |k: &str, max: usize| -> Option<Option<String>> {
            match target.get(k) {
                None => Some(None),
                Some(v) => {
                    let s = v.as_str()?;
                    if s.chars().count() > max {
                        return None;
                    }
                    Some(Some(s.to_string()))
                }
            }
        };
        out.role = opt_text("role", 128)?;
        out.accessible_name = opt_text("accessibleName", 2000)?;
        out.text = opt_text("text", 4000)?;
        if let Some(attrs) = target.get("attributes") {
            let obj = attrs.as_object()?;
            if obj.len() > 128 {
                return None;
            }
            let re_ok = |k: &str| -> bool {
                const FIXED: [&str; 11] = [
                    "id", "class", "href", "target", "src", "alt", "type", "name", "placeholder",
                    "disabled", "readonly",
                ];
                FIXED.contains(&k)
                    || (k.starts_with("data-")
                        && k.len() > 5
                        && k[5..]
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || "_-. :".contains(c) || c == ':'))
            };
            let mut total = 0usize;
            for (k, v) in obj {
                let val = v.as_str()?;
                if !re_ok(k) || k.len() > 128 || val.chars().count() > 4096 {
                    return None;
                }
                total += k.len() + val.len();
                if total > 32768 {
                    return None;
                }
                out.attributes.push((k.clone(), val.to_string()));
            }
        }
        if let Some(v) = target.get("attributesTruncated") {
            out.attributes_truncated = v.as_bool()?;
        }
        if let Some(loc) = target.get("locator") {
            out.selector = opt_in(loc.get("selector"), 4096)?;
            out.xpath = opt_in(loc.get("xpath"), 4096)?;
            if let Some(fp) = loc.get("framePath") {
                let arr = fp.as_array()?;
                if arr.len() > 16 {
                    return None;
                }
                for item in arr {
                    let s = item.as_str()?;
                    if s.chars().count() > 4096 {
                        return None;
                    }
                    out.frame_path.push(s.to_string());
                }
            }
        }
    } else {
        return None;
    }
    fn opt_in(v: Option<&Value>, max: usize) -> Option<Option<String>> {
        match v {
            None => Some(None),
            Some(v) => {
                let s = v.as_str()?;
                if s.chars().count() > max {
                    return None;
                }
                Some(Some(s.to_string()))
            }
        }
    }
    let vp = value.get("viewport")?;
    let vp_num = |k: &str, min: f64, max: f64| -> Option<f64> {
        let v = vp.get(k)?.as_f64()?;
        if v.is_finite() && v >= min && v <= max {
            Some(v)
        } else {
            None
        }
    };
    out.viewport = (
        vp_num("width", 1.0, 1_000_000.0)?,
        vp_num("height", 1.0, 1_000_000.0)?,
        vp_num("scrollX", -1_000_000.0, 1_000_000.0)?,
        vp_num("scrollY", -1_000_000.0, 1_000_000.0)?,
        vp_num("zoomFactor", 0.01, 64.0)?,
        vp_num("devicePixelRatio", 0.01, 64.0)?,
    );
    if let Some(raw) = value.get("screenshot") {
        let attachment_id = raw
            .get("attachmentId")
            .and_then(Value::as_str)?
            .to_string();
        if !browser_ref_id_valid(&attachment_id) {
            return None;
        }
        let pw = raw.get("pixelWidth").and_then(Value::as_i64)?;
        let ph = raw.get("pixelHeight").and_then(Value::as_i64)?;
        if !(1..=32768).contains(&pw) || !(1..=32768).contains(&ph) {
            return None;
        }
        let crop = browser_capture_rect(raw.get("crop")?)?;
        if crop.0 < 0.0
            || crop.1 < 0.0
            || crop.0 + crop.2 > out.viewport.0 + 1.0
            || crop.1 + crop.3 > out.viewport.1 + 1.0
        {
            return None;
        }
        out.screenshot = Some(BrowserCaptureScreenshotData {
            attachment_id,
            crop,
            pixel_width: pw,
            pixel_height: ph,
        });
    }
    Some(out)
}

fn browser_capture_truncate_graphemes(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        text.to_string()
    } else {
        chars[..max].iter().collect()
    }
}

fn browser_target_name(capture: &BrowserCaptureData) -> (String, Option<String>) {
    if capture.is_region {
        return ("region".to_string(), None);
    }
    let tag = capture.tag_name.to_lowercase();
    let role = capture.role.as_deref().map(|r| r.to_lowercase());
    let kind = if role.as_deref() == Some("button") || tag == "button" {
        "button"
    } else if role.as_deref() == Some("img") || tag == "img" {
        "image"
    } else if role.as_deref() == Some("link") || tag == "a" {
        "link"
    } else if role.as_deref() == Some("heading")
        || (tag.len() == 2 && tag.starts_with('h') && tag[1..].chars().all(|c| ('1'..='6').contains(&c)))
    {
        "heading"
    } else if matches!(
        role.as_deref(),
        Some("textbox" | "searchbox" | "combobox" | "checkbox" | "radio" | "switch" | "slider")
    ) || ["input", "textarea", "select"].contains(&tag.as_str())
    {
        "input"
    } else {
        "element"
    };
    let collapsed = |s: &str| -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    if let Some(name) = &capture.accessible_name {
        let name = collapsed(name);
        if !name.is_empty() {
            return (
                kind.to_string(),
                Some(browser_capture_truncate_graphemes(&name, 32)),
            );
        }
    }
    if let Some(text) = &capture.text {
        let visible = text.trim();
        let gqlen = visible.chars().count();
        if !visible.is_empty()
            && (kind != "element" || ["span", "p", "label"].contains(&tag.as_str()))
            && !visible.contains('\n')
            && !visible.contains('\r')
            && gqlen <= 64
        {
            return (
                kind.to_string(),
                Some(browser_capture_truncate_graphemes(&collapsed(visible), 32)),
            );
        }
    }
    (kind.to_string(), None)
}

fn browser_annotation_crop(
    bounds: (f64, f64, f64, f64),
    viewport_w: f64,
    viewport_h: f64,
) -> Option<(f64, f64, f64, f64)> {
    if ![bounds.0, bounds.1, bounds.2, bounds.3, viewport_w, viewport_h]
        .iter()
        .all(|v| v.is_finite())
    {
        return None;
    }
    if viewport_w <= 0.0 || viewport_h <= 0.0 || bounds.2 <= 0.0 || bounds.3 <= 0.0 {
        return None;
    }
    let x = bounds.0.max(0.0);
    let y = bounds.1.max(0.0);
    let right = (bounds.0 + bounds.2).min(viewport_w);
    let bottom = (bounds.1 + bounds.3).min(viewport_h);
    if right <= x || bottom <= y {
        return None;
    }
    Some((x, y, right - x, bottom - y))
}

fn browser_annotation_css_color(c: Hsla) -> String {
    format!(
        "hsla({:.1},{:.0}%,{:.0}%,{:.3})",
        c.h * 360.0,
        c.s * 100.0,
        c.l * 100.0,
        c.a
    )
}

#[derive(Clone, Debug)]
struct BrowserAnnotationPickMsg {
    tab_id: String,
    id: String,
    cancelled: bool,
    capture: Option<Value>,
}

fn browser_annotation_inbox() -> &'static std::sync::Mutex<Vec<BrowserAnnotationPickMsg>> {
    static INBOX: std::sync::OnceLock<std::sync::Mutex<Vec<BrowserAnnotationPickMsg>>> =
        std::sync::OnceLock::new();
    INBOX.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn browser_annotation_picker_script(id: &str, options: &Value) -> String {
    let id_json = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_string());
    let opt_json = serde_json::to_string(options).unwrap_or_else(|_| "{}".to_string());
    format!(
        r##"(() => {{
    const id = {id_json};
    const options = {opt_json};
    const state = globalThis.__kimiBrowserAnnotations ??= {{ targets: new Map(), cancel: null }};
    if (!state.contextTracking) {{
      state.contextTracking = true;
      document.addEventListener('contextmenu', event => {{
        if (!event.isTrusted) return;
        state.contextElement = event.composedPath().find(node => node instanceof Element) ?? null;
        state.contextTarget = null;
      }}, true);
    }}
    const post = o => {{ try {{ if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(JSON.stringify(o)); }} catch (e) {{}} }};
    state.cancel?.();
    const glass = document.createElement('div');
    const highlight = document.createElement('div');
    const badge = document.createElement('div');
    const ancestorHighlight = document.createElement('div');
    glass.dataset.kimiBrowserPicker = 'true';
    Object.assign(glass.style, {{ position: 'fixed', inset: '0', zIndex: '2147483647', cursor: 'crosshair', touchAction: 'none' }});
    Object.assign(highlight.style, {{ position: 'absolute', pointerEvents: 'none', border: '2px solid', borderColor: options.borderColor, backgroundColor: options.fillColor, borderRadius: options.borderRadius, transitionDuration: options.transitionDuration, transitionTimingFunction: options.transitionTiming, boxSizing: 'border-box', display: 'none' }});
    Object.assign(badge.style, {{ position: 'absolute', display: 'none', pointerEvents: 'none', backgroundColor: options.borderColor, color: options.labelColor, borderRadius: options.borderRadius, fontFamily: options.labelFont, fontSize: options.labelFontSize, lineHeight: 'normal', padding: options.labelPadding, overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis', boxSizing: 'border-box', transitionDuration: options.transitionDuration, transitionTimingFunction: options.transitionTiming }});
    Object.assign(ancestorHighlight.style, {{ position: 'absolute', pointerEvents: 'none', border: '2px solid', borderColor: options.ancestorColor, borderRadius: options.borderRadius, transitionDuration: options.transitionDuration, transitionTimingFunction: options.transitionTiming, transitionProperty: 'left, top, width, height', boxSizing: 'border-box', display: 'none' }});
    glass.append(highlight, badge, ancestorHighlight);
    document.documentElement.append(glass);
    let start = null;
    let selected = null;
    let pointer = null;
    let paintFrame = 0;
    let finished = false;
    let ancestorBase = null;
    let pendingAncestor = null;
    let committedAncestor = null;
    let ancestorTimer = 0;
    let wheelDistance = 0;
    const resetAncestor = () => {{
      clearTimeout(ancestorTimer);
      ancestorTimer = 0;
      ancestorBase = pendingAncestor = committedAncestor = null;
      wheelDistance = 0;
      ancestorHighlight.style.display = 'none';
    }};
    const viewport = () => ({{ width: innerWidth, height: innerHeight, scrollX, scrollY, zoomFactor: 1, devicePixelRatio }});
    const rect = r => ({{ x: r.x, y: r.y, width: r.width, height: r.height }});
    const clean = (value, max) => String(value || '').replace(/\s+/g, ' ').trim().slice(0, max);
    const selector = element => {{
      if (element.getRootNode() !== document) return undefined;
      if (element.id) {{
        const query = '#' + CSS.escape(element.id);
        try {{ if (document.querySelectorAll(query).length === 1) return query; }} catch {{}}
      }}
      const parts = [];
      for (let current = element; current && parts.length < 10; current = current.parentElement) {{
        const tag = current.tagName.toLowerCase();
        const siblings = current.parentElement ? [...current.parentElement.children].filter(child => child.tagName === current.tagName) : [];
        parts.unshift(tag + (siblings.length > 1 ? ':nth-of-type(' + (siblings.indexOf(current) + 1) + ')' : ''));
      }}
      return parts.join(' > ');
    }};
    const xpath = element => {{
      if (element.getRootNode() !== document) return undefined;
      const parts = [];
      for (let current = element; current; current = current.parentElement) {{
        const siblings = current.parentElement ? [...current.parentElement.children].filter(child => child.localName === current.localName) : [current];
        parts.unshift('*[local-name()="' + current.localName + '"][' + (siblings.indexOf(current) + 1) + ']');
      }}
      const value = '/' + parts.join('/');
      return value.length <= 4096 ? value : undefined;
    }};
    const describe = element => {{
      const tagName = element.tagName.toLowerCase();
      let accessibleName = element.getAttribute('aria-label');
      if (!accessibleName && element.getAttribute('aria-labelledby')) {{
        accessibleName = element.getAttribute('aria-labelledby').split(/\s+/).map(id => document.getElementById(id)?.textContent || '').join(' ');
      }}
      if (!accessibleName) accessibleName = element.getAttribute('alt') || element.getAttribute('title') || element.getAttribute('placeholder') || '';
      if (!accessibleName && element.labels) accessibleName = [...element.labels].map(label => label.textContent || '').join(' ');
      const sensitive = element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement || element.isContentEditable;
      const attributes = {{}};
      let attributesTruncated = false;
      let size = 0;
      for (const attribute of element.attributes) {{
        if (!/^(id|class|href|target|src|alt|type|name|placeholder|disabled|readonly|data-[a-zA-Z0-9_.:-]+)$/.test(attribute.name)) continue;
        if (attribute.name.length > 128 || attribute.value.length > 4096 || Object.keys(attributes).length >= 128 || size + attribute.name.length + attribute.value.length > 32768) {{ attributesTruncated = true; continue; }}
        attributes[attribute.name] = attribute.value;
        size += attribute.name.length + attribute.value.length;
      }}
      return {{
        kind: 'element', tagName, attributes, attributesTruncated,
        role: element.getAttribute('role') || undefined,
        accessibleName: clean(accessibleName, 2000) || undefined,
        text: sensitive ? undefined : clean(element.innerText || element.textContent, 4000) || undefined,
        locator: {{ selector: selector(element), xpath: xpath(element) }},
        bounds: rect(element.getBoundingClientRect())
      }};
    }};
    const under = (x, y) => {{
      glass.style.pointerEvents = 'none';
      let element = document.elementFromPoint(x, y);
      glass.style.pointerEvents = 'auto';
      while (element?.shadowRoot && typeof element.shadowRoot.elementFromPoint === 'function') {{
        const nested = element.shadowRoot.elementFromPoint(x, y);
        if (!nested || nested === element) break;
        element = nested;
      }}
      return element instanceof Element && element !== document.documentElement && element !== document.body ? element : null;
    }};
    const paint = (bounds, element, original = null) => {{
      if (!bounds) {{ highlight.style.display = 'none'; badge.style.display = 'none'; ancestorHighlight.style.display = 'none'; return; }}
      const selectedBounds = original?.getBoundingClientRect() ?? bounds;
      highlight.style.borderStyle = original ? 'dashed' : 'solid';
      Object.assign(ancestorHighlight.style, {{ display: original ? 'block' : 'none', left: bounds.x + 'px', top: bounds.y + 'px', width: bounds.width + 'px', height: bounds.height + 'px' }});
      badge.style.backgroundColor = original ? options.ancestorColor : options.borderColor;
      highlight.style.transitionProperty = start ? 'none' : 'left, top, width, height';
      Object.assign(highlight.style, {{ display: 'block', left: selectedBounds.x + 'px', top: selectedBounds.y + 'px', width: selectedBounds.width + 'px', height: selectedBounds.height + 'px' }});
      const description = element ? element.tagName.toLowerCase() + (element.id ? '#' + element.id : '') + [...element.classList].map(name => '.' + name).join('') : options.regionLabel;
      badge.textContent = description.length > 2048 ? description.slice(0, 2047) + '…' : description;
      badge.title = badge.textContent;
      const gap = parseFloat(options.labelGap) || 0;
      Object.assign(badge.style, {{ display: 'block', maxWidth: Math.max(0, Math.min(parseFloat(options.labelMaxWidth), innerWidth - gap * 2)) + 'px', transitionProperty: 'none' }});
      const left = Math.max(gap, Math.min(bounds.x, innerWidth - gap - badge.offsetWidth));
      const above = bounds.y - gap - badge.offsetHeight;
      const below = bounds.y + bounds.height + gap;
      const top = above >= gap ? above : below;
      if (top < gap || top + badge.offsetHeight > innerHeight - gap) {{ badge.style.display = 'none'; return; }}
      Object.assign(badge.style, {{ left: left + 'px', top: top + 'px' }});
    }};
    const scheduleRepaint = () => {{
      if (start || !pointer || finished || paintFrame) return;
      paintFrame = requestAnimationFrame(() => {{
        paintFrame = 0;
        if (start || !pointer || finished) return;
        const element = pendingAncestor ?? committedAncestor ?? under(pointer.x, pointer.y);
        paint(element?.getBoundingClientRect(), element, pendingAncestor ? ancestorBase : null);
      }});
    }};
    const selectionRect = event => ({{ x: Math.min(start.x, event.clientX), y: Math.min(start.y, event.clientY), width: Math.abs(start.x - event.clientX), height: Math.abs(start.y - event.clientY) }});
    const finish = result => {{
      if (finished) return;
      finished = true;
      resetAncestor();
      glass.remove();
      document.removeEventListener('keydown', keydown, true);
      document.removeEventListener('scroll', scheduleRepaint, true);
      window.removeEventListener('resize', scheduleRepaint);
      if (paintFrame) cancelAnimationFrame(paintFrame);
      paintFrame = 0;
      state.cancel = null;
      if (result) post({{ kimiAnnotation: true, kind: 'picked', id, capture: result }});
      else post({{ kimiAnnotation: true, kind: 'cancelled', id }});
    }};
    const keydown = event => {{
      event.preventDefault(); event.stopImmediatePropagation();
      if (event.key === 'Escape') finish(null);
    }};
    state.cancel = () => finish(null);
    document.addEventListener('keydown', keydown, true);
    document.addEventListener('scroll', scheduleRepaint, true);
    window.addEventListener('resize', scheduleRepaint);
    glass.addEventListener('contextmenu', event => event.preventDefault());
    glass.addEventListener('pointerdown', event => {{
      if (!event.isTrusted || event.button !== 0) return;
      event.preventDefault(); event.stopImmediatePropagation();
      start = {{ x: event.clientX, y: event.clientY, scrollX, scrollY }};
      selected = pendingAncestor ?? committedAncestor ?? under(event.clientX, event.clientY);
      resetAncestor();
      glass.setPointerCapture(event.pointerId);
    }});
    glass.addEventListener('pointermove', event => {{
      if (pointer && (pointer.x !== event.clientX || pointer.y !== event.clientY)) resetAncestor();
      pointer = {{ x: event.clientX, y: event.clientY }};
      if (start) {{
        paint(selectionRect(event));
      }} else {{
        const element = pendingAncestor ?? committedAncestor ?? under(event.clientX, event.clientY);
        paint(element?.getBoundingClientRect(), element, pendingAncestor ? ancestorBase : null);
      }}
    }});
    glass.addEventListener('pointerleave', () => {{ resetAncestor(); pointer = null; if (!start) paint(null); }});
    glass.addEventListener('wheel', event => {{
      if (!event.isTrusted || start || finished) return;
      if (pointer && (pointer.x !== event.clientX || pointer.y !== event.clientY)) resetAncestor();
      pointer = {{ x: event.clientX, y: event.clientY }};
      if (event.deltaY >= 0) {{ resetAncestor(); scheduleRepaint(); return; }}
      event.preventDefault();
      event.stopImmediatePropagation();
      wheelDistance += -event.deltaY * (event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? innerHeight : 1);
      if (wheelDistance >= 48) {{
        wheelDistance = 0;
        const base = ancestorBase ?? committedAncestor ?? under(pointer.x, pointer.y);
        const candidate = (pendingAncestor ?? base)?.parentElement;
        if (candidate?.isConnected) {{
          ancestorBase = base;
          pendingAncestor = candidate;
          paint(candidate.getBoundingClientRect(), candidate, base);
        }}
      }}
      clearTimeout(ancestorTimer);
      ancestorTimer = setTimeout(() => {{
        if (finished || !pendingAncestor) return;
        committedAncestor = pendingAncestor.isConnected ? pendingAncestor : null;
        pendingAncestor = ancestorBase = null;
        wheelDistance = 0;
        const element = committedAncestor ?? under(pointer.x, pointer.y);
        paint(element?.getBoundingClientRect(), element);
      }}, 1000);
    }}, {{ passive: false }});
    glass.addEventListener('pointercancel', () => finish(null));
    const captureTarget = (target, element) => {{
      if (target.bounds.width < 1 || target.bounds.height < 1) {{ finish(null); return; }}
      state.targets.set(id, {{ element, target, scrollX, scrollY, marker: null }});
      finish({{ version: 1, id, ordinal: options.ordinal ?? 1, label: target.kind === 'region' ? 'Region' : 'Element', capturedAt: new Date().toISOString(), page: {{ url: location.href, title: document.title }}, target, viewport: viewport() }});
    }};
    glass.addEventListener('pointerup', event => {{
      if (!event.isTrusted || !start) return;
      event.preventDefault(); event.stopImmediatePropagation();
      if (scrollX !== start.scrollX || scrollY !== start.scrollY) {{ finish(null); return; }}
      const box = selectionRect(event);
      const dragged = box.width >= 4 && box.height >= 4;
      if (!dragged && (!selected || selected.tagName === 'IFRAME')) {{ start = null; paint(null); return; }}
      const target = dragged ? {{ kind: 'region', bounds: box }} : describe(selected);
      captureTarget(target, dragged ? null : selected);
    }});
    if (options.contextTargetId !== undefined) {{
      const saved = state.contextTarget;
      state.contextTarget = null;
      if (saved?.id !== options.contextTargetId || !saved.element?.isConnected) {{ finish(null); return; }}
      captureTarget(describe(saved.element), saved.element);
    }}
  }})()"##

fn browser_annotation_command_script(
    action: &str,
    id: &str,
    ordinal: i64,
    color: &str,
    font: &str,
) -> String {
    let action_json = serde_json::to_string(action).unwrap_or_else(|_| "\"\"".to_string());
    let id_json = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_string());
    let ordinal_json = serde_json::to_string(&ordinal).unwrap_or_else(|_| "1".to_string());
    let color_json = serde_json::to_string(color).unwrap_or_else(|_| "\"\"".to_string());
    let font_json = serde_json::to_string(font).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r##"(() => {{
    const state = globalThis.__kimiBrowserAnnotations;
    if (!state) return false;
    if ({action_json} === 'cancel') {{ state.cancel?.(); return true; }}
    state.updateMarkers = () => {{
      state.markerFrame = 0;
      let tracking = false;
      for (const [id, saved] of state.targets) {{
        if (!saved.marker || !saved.element) continue;
        if (!saved.element.isConnected) {{
          state.markerResize?.unobserve(saved.element);
          saved.marker.remove();
          saved.marker = null;
          state.targets.delete(id);
          continue;
        }}
        tracking = true;
        const bounds = saved.element.getBoundingClientRect();
        const style = {{ left: bounds.x + scrollX + 'px', top: bounds.y + scrollY + 'px', width: Math.max(1, bounds.width) + 'px', height: Math.max(1, bounds.height) + 'px', display: bounds.width > 0 && bounds.height > 0 ? '' : 'none' }};
        for (const [key, value] of Object.entries(style)) {{
          if (saved.marker.style[key] !== value) saved.marker.style[key] = value;
        }}
      }}
      if (!tracking) state.stopMarkerTracking?.();
    }};
    state.scheduleMarkers ??= () => {{
      if (!state.markerFrame) state.markerFrame = requestAnimationFrame(state.updateMarkers);
    }};
    state.stopMarkerTracking ??= () => {{
      if (state.markerFrame) cancelAnimationFrame(state.markerFrame);
      state.markerFrame = 0;
      state.markerTracking = false;
      state.markerMutations?.disconnect();
      state.markerResize?.disconnect();
      window.removeEventListener('scroll', state.scheduleMarkers, true);
      window.removeEventListener('resize', state.scheduleMarkers);
      document.removeEventListener('transitionend', state.scheduleMarkers, true);
      document.removeEventListener('animationend', state.scheduleMarkers, true);
    }};
    const refreshMarkers = () => {{
      if (state.markerFrame) cancelAnimationFrame(state.markerFrame);
      state.updateMarkers();
      const elements = [...state.targets.values()].filter(saved => saved.marker && saved.element?.isConnected).map(saved => saved.element);
      if (!elements.length) return;
      if (!state.markerTracking) {{
        state.markerTracking = true;
        window.addEventListener('scroll', state.scheduleMarkers, true);
        window.addEventListener('resize', state.scheduleMarkers);
        document.addEventListener('transitionend', state.scheduleMarkers, true);
        document.addEventListener('animationend', state.scheduleMarkers, true);
        const owned = node => node instanceof Element && (node.hasAttribute('data-kimi-browser-annotation') || node.closest('[data-kimi-browser-annotation]'));
        state.markerMutations ??= new MutationObserver(records => {{
          if (records.some(record => !owned(record.target) && (record.type !== 'childList' || [...record.addedNodes, ...record.removedNodes].some(node => !owned(node))))) state.scheduleMarkers();
        }});
        state.markerMutations.observe(document.documentElement, {{ subtree: true, childList: true, attributes: true, characterData: true }});
      }}
      state.markerResize ??= new ResizeObserver(state.scheduleMarkers);
      state.markerResize.disconnect();
      state.markerResize.observe(document.documentElement);
      for (const element of elements) state.markerResize.observe(element);
    }};
    const target = state.targets.get({id_json});
    if (!target) return false;
    if ({action_json} === 'remove') {{ target.marker?.remove(); state.targets.delete({id_json}); refreshMarkers(); return true; }}
    if ({action_json} === 'unmark') {{ target.marker?.remove(); target.marker = null; refreshMarkers(); return true; }}
    if (target.element && !target.element.isConnected) return false;
    if ({action_json} === 'locate') {{
      if (target.element) target.element.scrollIntoView({{ block: 'center', inline: 'center' }});
      else window.scrollTo(target.scrollX, target.scrollY);
    }}
    target.marker?.remove();
    const bounds = target.element ? target.element.getBoundingClientRect() : {{ ...target.target.bounds, x: target.target.bounds.x + target.scrollX - scrollX, y: target.target.bounds.y + target.scrollY - scrollY }};
    const marker = document.createElement('div');
    marker.dataset.kimiBrowserAnnotation = {id_json};
    const badge = document.createElement('span');
    badge.textContent = String({ordinal_json});
    Object.assign(badge.style, {{ position: 'absolute', left: '50%', bottom: '0', transform: 'translate(-50%, 50%)', width: '1.3rem', minWidth: '0', maxWidth: 'none', height: '1.3rem', minHeight: '0', maxHeight: 'none', padding: '0', border: '0', boxSizing: 'border-box', borderRadius: '50%', display: 'grid', placeItems: 'center', backgroundColor: {color_json}, color: 'white', fontFamily: {font_json}, fontSize: '0.75rem', lineHeight: '1', fontVariantNumeric: 'tabular-nums' }});
    marker.append(badge);
    Object.assign(marker.style, {{ position: 'absolute', left: bounds.x + scrollX + 'px', top: bounds.y + scrollY + 'px', width: Math.max(1, bounds.width) + 'px', height: Math.max(1, bounds.height) + 'px', border: '2px solid', borderColor: {color_json}, color: {color_json}, pointerEvents: 'none', zIndex: '2147483646', boxSizing: 'border-box', font: 'inherit' }});
    marker.style.visibility = state.screenshotMasks?.size ? 'hidden' : '';
    target.marker = marker; document.documentElement.append(marker); refreshMarkers(); return true;
  }})()"##

fn browser_annotation_screenshot_script(id: &str, hidden: bool, frame: Option<Value>) -> String {
    let id_json = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_string());
    let hidden_json = if hidden { "true" } else { "false" };
    let frame_json = serde_json::to_string(&frame).unwrap_or_else(|_| "null".to_string());
    format!(
        r##"(() => {{
    const state = globalThis.__kimiBrowserAnnotations;
    if (!state) return;
    const masks = state.screenshotMasks ??= new Set();
    if ({hidden_json}) {id_json} && masks.add({id_json});
    else masks.delete({id_json});
    for (const target of state.targets.values()) {{
      if (target.marker) target.marker.style.visibility = masks.size ? 'hidden' : '';
    }}
    const frames = state.screenshotFrames ??= new Map();
    frames.get({id_json})?.remove();
    frames.delete({id_json});
    const frame = {frame_json};
    if (!{hidden_json} || !frame) return;
    for (const existing of frames.values()) existing.style.visibility = 'hidden';
    const layer = document.createElement('div');
    const outline = document.createElement('div');
    const badge = document.createElement('div');
    layer.setAttribute('aria-hidden', 'true');
    Object.assign(layer.style, {{ position: 'fixed', inset: '0', pointerEvents: 'none', zIndex: '2147483647' }});
    const {{ bounds, ordinal, options }} = frame;
    Object.assign(outline.style, {{ position: 'absolute', left: bounds.x + 'px', top: bounds.y + 'px', width: bounds.width + 'px', height: bounds.height + 'px', border: '2px solid', borderColor: options.borderColor, borderRadius: options.borderRadius, boxSizing: 'border-box' }});
    const diameter = Math.max(1, (parseFloat(options.labelFontSize) || 0) + (parseFloat(options.labelGap) || 0) * 2);
    badge.textContent = String(frame.ordinal);
    Object.assign(badge.style, {{ position: 'absolute', left: Math.max(0, Math.min(innerWidth - diameter, bounds.x + bounds.width / 2 - diameter / 2)) + 'px', top: Math.max(0, Math.min(innerHeight - diameter, bounds.y + bounds.height - diameter / 2)) + 'px', width: diameter + 'px', minWidth: '0', maxWidth: 'none', height: diameter + 'px', minHeight: '0', maxHeight: 'none', padding: '0', border: '0', boxSizing: 'border-box', display: 'grid', placeItems: 'center', borderRadius: '50%', backgroundColor: options.borderColor, color: options.labelColor, fontFamily: options.labelFont, fontSize: options.labelFontSize, lineHeight: '1' }});
    layer.append(outline, badge);
    document.documentElement.append(layer);
    frames.set({id_json}, layer);
  }})()"##

fn browser_text_value(v: Option<&Value>) -> String {
    match v.and_then(Value::as_str) {
        Some(s) => s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect(),
        None => String::new(),
    }
}

fn browser_point_of(v: &Value, kx: &str, ky: &str) -> String {
    let x = v.get(kx).and_then(Value::as_f64).filter(|n| n.is_finite());
    let y = v.get(ky).and_then(Value::as_f64).filter(|n| n.is_finite());
    match (x, y) {
        (Some(x), Some(y)) => format!("({}, {})", x.round() as i64, y.round() as i64),
        _ => String::new(),
    }
}
#[derive(Clone, Debug)]
struct BrowserCaptureScreenshotData {
    attachment_id: String,
    crop: (f64, f64, f64, f64),
    pixel_width: i64,
    pixel_height: i64,
}

#[derive(Clone, Debug)]
struct BrowserCaptureData {
    id: String,
    binding_id: Option<String>,
    ordinal: i64,
    label: String,
    captured_at: String,
    captured_ms: i64,
    page_url: String,
    page_title: String,
    is_region: bool,
    tag_name: String,
    attributes: Vec<(String, String)>,
    attributes_truncated: bool,
    role: Option<String>,
    accessible_name: Option<String>,
    text: Option<String>,
    selector: Option<String>,
    xpath: Option<String>,
    frame_path: Vec<String>,
    bounds: (f64, f64, f64, f64),
    viewport: (f64, f64, f64, f64, f64, f64),
    screenshot: Option<BrowserCaptureScreenshotData>,
    tab_id: String,
}

#[derive(Clone, Debug)]
struct BrowserReferenceData {
    id: String,
    capture_id: String,
    comment: Option<String>,
    include_screenshot: Option<bool>,
}

#[derive(Clone, Debug)]
struct BrowserAnnotationPending {
    capture_id: String,
    existing_ref: Option<String>,
    read_only: bool,
}

fn browser_ref_id_valid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn browser_capture_days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn browser_capture_civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn browser_format_iso_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let rem = ms.rem_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (y, mo, d) = browser_capture_civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}.{rem:03}Z",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

fn browser_capture_epoch_ms(value: &str) -> Option<i64> {
    let b = value.as_bytes();
    if b.len() != 24
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'.'
        || b[23] != b'Z'
    {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<i64> {
        let mut n: i64 = 0;
        for &c in &b[from..to] {
            if !c.is_ascii_digit() {
                return None;
            }
            n = n * 10 + (c - b'0') as i64;
        }
        Some(n)
    };
    let (y, mo, d, h, mi, s, msec) = (
        num(0, 4)?,
        num(5, 7)?,
        num(8, 10)?,
        num(11, 13)?,
        num(14, 16)?,
        num(17, 19)?,
        num(20, 23)?,
    );
    if !(1..=12).contains(&mo) || d < 1 || d > 31 || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    let days = browser_capture_days_from_civil(y, mo, d);
    let ms = (((days * 86400 + h * 3600 + mi * 60 + s) * 1000) + msec) as i64;
    if browser_format_iso_ms(ms) != value {
        return None;
    }
    Some(ms)
}

fn browser_format_abs_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (y, mo, d) = browser_capture_civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02}",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

fn browser_capture_rect(value: &Value) -> Option<(f64, f64, f64, f64)> {
    let num = |k: &str, min: f64, max: f64| -> Option<f64> {
        let v = value.get(k)?.as_f64()?;
        if v.is_finite() && v >= min && v <= max {
            Some(v)
        } else {
            None
        }
    };
    Some((
        num("x", -1_000_000.0, 1_000_000.0)?,
        num("y", -1_000_000.0, 1_000_000.0)?,
        num("width", 0.01, 1_000_000.0)?,
        num("height", 0.01, 1_000_000.0)?,
    ))
}

fn parse_browser_capture(value: &Value, tab_id: &str) -> Option<BrowserCaptureData> {
    let binding_id = match value.get("bindingId") {
        None => None,
        Some(v) => {
            let s = v.as_str()?;
            if !browser_ref_id_valid(s) {
                return None;
            }
            Some(s.to_string())
        }
    };
    if value.get("version").and_then(Value::as_i64) != Some(1) {
        return None;
    }
    let id = value.get("id").and_then(Value::as_str)?;
    if !browser_ref_id_valid(id) {
        return None;
    }
    let ordinal = value.get("ordinal").and_then(Value::as_i64)?;
    if ordinal < 1 || ordinal > 1_000_000 {
        return None;
    }
    let label = value.get("label").and_then(Value::as_str)?;
    if label.is_empty() || label.chars().count() > 256 {
        return None;
    }
    let captured_at = value.get("capturedAt").and_then(Value::as_str)?;
    let captured_ms = browser_capture_epoch_ms(captured_at)?;
    let page = value.get("page")?;
    let page_url = page.get("url").and_then(Value::as_str)?;
    let page_title = page.get("title").and_then(Value::as_str)?;
    if page_url.chars().count() > 32_768 || page_title.chars().count() > 1_024 {
        return None;
    }
    let lower_url = page_url.to_ascii_lowercase();
    if !(lower_url.starts_with("http://")
        || lower_url.starts_with("https://")
        || lower_url.starts_with("file:"))
    {
        return None;
    }
    let target = value.get("target")?;
    let bounds = browser_capture_rect(target.get("bounds")?)?;
    let kind = target.get("kind").and_then(Value::as_str)?;
    let mut out = BrowserCaptureData {
        id: id.to_string(),
        binding_id,
        ordinal,
        label: label.to_string(),
        captured_at: captured_at.to_string(),
        captured_ms,
        page_url: page_url.to_string(),
        page_title: page_title.to_string(),
        is_region: false,
        tag_name: String::new(),
        attributes: Vec::new(),
        attributes_truncated: false,
        role: None,
        accessible_name: None,
        text: None,
        selector: None,
        xpath: None,
        frame_path: Vec::new(),
        bounds,
        viewport: (0.0, 0.0, 0.0, 0.0, 1.0, 1.0),
        screenshot: None,
        tab_id: tab_id.to_string(),
    };
    if kind == "region" {
        out.is_region = true;
    } else if kind == "element" {
        let tag = target.get("tagName").and_then(Value::as_str)?;
        if tag.is_empty() || tag.chars().count() > 128 {
            return None;
        }
        out.tag_name = tag.to_string();
        let opt_text = |k: &str, max: usize| -> Option<Option<String>> {
            match target.get(k) {
                None => Some(None),
                Some(v) => {
                    let s = v.as_str()?;
                    if s.chars().count() > max {
                        return None;
                    }
                    Some(Some(s.to_string()))
                }
            }
        };
        out.role = opt_text("role", 128)?;
        out.accessible_name = opt_text("accessibleName", 2000)?;
        out.text = opt_text("text", 4000)?;
        if let Some(attrs) = target.get("attributes") {
            let obj = attrs.as_object()?;
            if obj.len() > 128 {
                return None;
            }
            let re_ok = |k: &str| -> bool {
                const FIXED: [&str; 11] = [
                    "id", "class", "href", "target", "src", "alt", "type", "name", "placeholder",
                    "disabled", "readonly",
                ];
                FIXED.contains(&k)
                    || (k.starts_with("data-")
                        && k.len() > 5
                        && k[5..]
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || "_-. :".contains(c) || c == ':'))
            };
            let mut total = 0usize;
            for (k, v) in obj {
                let val = v.as_str()?;
                if !re_ok(k) || k.len() > 128 || val.chars().count() > 4096 {
                    return None;
                }
                total += k.len() + val.len();
                if total > 32768 {
                    return None;
                }
                out.attributes.push((k.clone(), val.to_string()));
            }
        }
        if let Some(v) = target.get("attributesTruncated") {
            out.attributes_truncated = v.as_bool()?;
        }
        if let Some(loc) = target.get("locator") {
            out.selector = opt_in(loc.get("selector"), 4096)?;
            out.xpath = opt_in(loc.get("xpath"), 4096)?;
            if let Some(fp) = loc.get("framePath") {
                let arr = fp.as_array()?;
                if arr.len() > 16 {
                    return None;
                }
                for item in arr {
                    let s = item.as_str()?;
                    if s.chars().count() > 4096 {
                        return None;
                    }
                    out.frame_path.push(s.to_string());
                }
            }
        }
    } else {
        return None;
    }
    fn opt_in(v: Option<&Value>, max: usize) -> Option<Option<String>> {
        match v {
            None => Some(None),
            Some(v) => {
                let s = v.as_str()?;
                if s.chars().count() > max {
                    return None;
                }
                Some(Some(s.to_string()))
            }
        }
    }
    let vp = value.get("viewport")?;
    let vp_num = |k: &str, min: f64, max: f64| -> Option<f64> {
        let v = vp.get(k)?.as_f64()?;
        if v.is_finite() && v >= min && v <= max {
            Some(v)
        } else {
            None
        }
    };
    out.viewport = (
        vp_num("width", 1.0, 1_000_000.0)?,
        vp_num("height", 1.0, 1_000_000.0)?,
        vp_num("scrollX", -1_000_000.0, 1_000_000.0)?,
        vp_num("scrollY", -1_000_000.0, 1_000_000.0)?,
        vp_num("zoomFactor", 0.01, 64.0)?,
        vp_num("devicePixelRatio", 0.01, 64.0)?,
    );
    if let Some(raw) = value.get("screenshot") {
        let attachment_id = raw
            .get("attachmentId")
            .and_then(Value::as_str)?
            .to_string();
        if !browser_ref_id_valid(&attachment_id) {
            return None;
        }
        let pw = raw.get("pixelWidth").and_then(Value::as_i64)?;
        let ph = raw.get("pixelHeight").and_then(Value::as_i64)?;
        if !(1..=32768).contains(&pw) || !(1..=32768).contains(&ph) {
            return None;
        }
        let crop = browser_capture_rect(raw.get("crop")?)?;
        if crop.0 < 0.0
            || crop.1 < 0.0
            || crop.0 + crop.2 > out.viewport.0 + 1.0
            || crop.1 + crop.3 > out.viewport.1 + 1.0
        {
            return None;
        }
        out.screenshot = Some(BrowserCaptureScreenshotData {
            attachment_id,
            crop,
            pixel_width: pw,
            pixel_height: ph,
        });
    }
    Some(out)
}

fn browser_capture_truncate_graphemes(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        text.to_string()
    } else {
        chars[..max].iter().collect()
    }
}

fn browser_target_name(capture: &BrowserCaptureData) -> (String, Option<String>) {
    if capture.is_region {
        return ("region".to_string(), None);
    }
    let tag = capture.tag_name.to_lowercase();
    let role = capture.role.as_deref().map(|r| r.to_lowercase());
    let kind = if role.as_deref() == Some("button") || tag == "button" {
        "button"
    } else if role.as_deref() == Some("img") || tag == "img" {
        "image"
    } else if role.as_deref() == Some("link") || tag == "a" {
        "link"
    } else if role.as_deref() == Some("heading")
        || (tag.len() == 2 && tag.starts_with('h') && tag[1..].chars().all(|c| ('1'..='6').contains(&c)))
    {
        "heading"
    } else if matches!(
        role.as_deref(),
        Some("textbox" | "searchbox" | "combobox" | "checkbox" | "radio" | "switch" | "slider")
    ) || ["input", "textarea", "select"].contains(&tag.as_str())
    {
        "input"
    } else {
        "element"
    };
    let collapsed = |s: &str| -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    if let Some(name) = &capture.accessible_name {
        let name = collapsed(name);
        if !name.is_empty() {
            return (
                kind.to_string(),
                Some(browser_capture_truncate_graphemes(&name, 32)),
            );
        }
    }
    if let Some(text) = &capture.text {
        let visible = text.trim();
        let gqlen = visible.chars().count();
        if !visible.is_empty()
            && (kind != "element" || ["span", "p", "label"].contains(&tag.as_str()))
            && !visible.contains('\n')
            && !visible.contains('\r')
            && gqlen <= 64
        {
            return (
                kind.to_string(),
                Some(browser_capture_truncate_graphemes(&collapsed(visible), 32)),
            );
        }
    }
    (kind.to_string(), None)
}

fn browser_annotation_crop(
    bounds: (f64, f64, f64, f64),
    viewport_w: f64,
    viewport_h: f64,
) -> Option<(f64, f64, f64, f64)> {
    if ![bounds.0, bounds.1, bounds.2, bounds.3, viewport_w, viewport_h]
        .iter()
        .all(|v| v.is_finite())
    {
        return None;
    }
    if viewport_w <= 0.0 || viewport_h <= 0.0 || bounds.2 <= 0.0 || bounds.3 <= 0.0 {
        return None;
    }
    let x = bounds.0.max(0.0);
    let y = bounds.1.max(0.0);
    let right = (bounds.0 + bounds.2).min(viewport_w);
    let bottom = (bounds.1 + bounds.3).min(viewport_h);
    if right <= x || bottom <= y {
        return None;
    }
    Some((x, y, right - x, bottom - y))
}

fn browser_annotation_css_color(c: Hsla) -> String {
    format!(
        "hsla({:.1},{:.0}%,{:.0}%,{:.3})",
        c.h * 360.0,
        c.s * 100.0,
        c.l * 100.0,
        c.a
    )
}

#[derive(Clone, Debug)]
struct BrowserAnnotationPickMsg {
    tab_id: String,
    id: String,
    cancelled: bool,
    capture: Option<Value>,
}

fn browser_annotation_inbox() -> &'static std::sync::Mutex<Vec<BrowserAnnotationPickMsg>> {
    static INBOX: std::sync::OnceLock<std::sync::Mutex<Vec<BrowserAnnotationPickMsg>>> =
        std::sync::OnceLock::new();
    INBOX.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn browser_annotation_picker_script(id: &str, options: &Value) -> String {
    let id_json = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_string());
    let opt_json = serde_json::to_string(options).unwrap_or_else(|_| "{}".to_string());
    format!(
        r##"(() => {{
    const id = {id_json};
    const options = {opt_json};
    const state = globalThis.__kimiBrowserAnnotations ??= {{ targets: new Map(), cancel: null }};
    if (!state.contextTracking) {{
      state.contextTracking = true;
      document.addEventListener('contextmenu', event => {{
        if (!event.isTrusted) return;
        state.contextElement = event.composedPath().find(node => node instanceof Element) ?? null;
        state.contextTarget = null;
      }}, true);
    }}
    const post = o => {{ try {{ if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(JSON.stringify(o)); }} catch (e) {{}} }};
    state.cancel?.();
    const glass = document.createElement('div');
    const highlight = document.createElement('div');
    const badge = document.createElement('div');
    const ancestorHighlight = document.createElement('div');
    glass.dataset.kimiBrowserPicker = 'true';
    Object.assign(glass.style, {{ position: 'fixed', inset: '0', zIndex: '2147483647', cursor: 'crosshair', touchAction: 'none' }});
    Object.assign(highlight.style, {{ position: 'absolute', pointerEvents: 'none', border: '2px solid', borderColor: options.borderColor, backgroundColor: options.fillColor, borderRadius: options.borderRadius, transitionDuration: options.transitionDuration, transitionTimingFunction: options.transitionTiming, boxSizing: 'border-box', display: 'none' }});
    Object.assign(badge.style, {{ position: 'absolute', display: 'none', pointerEvents: 'none', backgroundColor: options.borderColor, color: options.labelColor, borderRadius: options.borderRadius, fontFamily: options.labelFont, fontSize: options.labelFontSize, lineHeight: 'normal', padding: options.labelPadding, overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis', boxSizing: 'border-box', transitionDuration: options.transitionDuration, transitionTimingFunction: options.transitionTiming }});
    Object.assign(ancestorHighlight.style, {{ position: 'absolute', pointerEvents: 'none', border: '2px solid', borderColor: options.ancestorColor, borderRadius: options.borderRadius, transitionDuration: options.transitionDuration, transitionTimingFunction: options.transitionTiming, transitionProperty: 'left, top, width, height', boxSizing: 'border-box', display: 'none' }});
    glass.append(highlight, badge, ancestorHighlight);
    document.documentElement.append(glass);
    let start = null;
    let selected = null;
    let pointer = null;
    let paintFrame = 0;
    let finished = false;
    let ancestorBase = null;
    let pendingAncestor = null;
    let committedAncestor = null;
    let ancestorTimer = 0;
    let wheelDistance = 0;
    const resetAncestor = () => {{
      clearTimeout(ancestorTimer);
      ancestorTimer = 0;
      ancestorBase = pendingAncestor = committedAncestor = null;
      wheelDistance = 0;
      ancestorHighlight.style.display = 'none';
    }};
    const viewport = () => ({{ width: innerWidth, height: innerHeight, scrollX, scrollY, zoomFactor: 1, devicePixelRatio }});
    const rect = r => ({{ x: r.x, y: r.y, width: r.width, height: r.height }});
    const clean = (value, max) => String(value || '').replace(/\s+/g, ' ').trim().slice(0, max);
    const selector = element => {{
      if (element.getRootNode() !== document) return undefined;
      if (element.id) {{
        const query = '#' + CSS.escape(element.id);
        try {{ if (document.querySelectorAll(query).length === 1) return query; }} catch {{}}
      }}
      const parts = [];
      for (let current = element; current && parts.length < 10; current = current.parentElement) {{
        const tag = current.tagName.toLowerCase();
        const siblings = current.parentElement ? [...current.parentElement.children].filter(child => child.tagName === current.tagName) : [];
        parts.unshift(tag + (siblings.length > 1 ? ':nth-of-type(' + (siblings.indexOf(current) + 1) + ')' : ''));
      }}
      return parts.join(' > ');
    }};
    const xpath = element => {{
      if (element.getRootNode() !== document) return undefined;
      const parts = [];
      for (let current = element; current; current = current.parentElement) {{
        const siblings = current.parentElement ? [...current.parentElement.children].filter(child => child.localName === current.localName) : [current];
        parts.unshift('*[local-name()="' + current.localName + '"][' + (siblings.indexOf(current) + 1) + ']');
      }}
      const value = '/' + parts.join('/');
      return value.length <= 4096 ? value : undefined;
    }};
    const describe = element => {{
      const tagName = element.tagName.toLowerCase();
      let accessibleName = element.getAttribute('aria-label');
      if (!accessibleName && element.getAttribute('aria-labelledby')) {{
        accessibleName = element.getAttribute('aria-labelledby').split(/\s+/).map(id => document.getElementById(id)?.textContent || '').join(' ');
      }}
      if (!accessibleName) accessibleName = element.getAttribute('alt') || element.getAttribute('title') || element.getAttribute('placeholder') || '';
      if (!accessibleName && element.labels) accessibleName = [...element.labels].map(label => label.textContent || '').join(' ');
      const sensitive = element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement || element.isContentEditable;
      const attributes = {{}};
      let attributesTruncated = false;
      let size = 0;
      for (const attribute of element.attributes) {{
        if (!/^(id|class|href|target|src|alt|type|name|placeholder|disabled|readonly|data-[a-zA-Z0-9_.:-]+)$/.test(attribute.name)) continue;
        if (attribute.name.length > 128 || attribute.value.length > 4096 || Object.keys(attributes).length >= 128 || size + attribute.name.length + attribute.value.length > 32768) {{ attributesTruncated = true; continue; }}
        attributes[attribute.name] = attribute.value;
        size += attribute.name.length + attribute.value.length;
      }}
      return {{
        kind: 'element', tagName, attributes, attributesTruncated,
        role: element.getAttribute('role') || undefined,
        accessibleName: clean(accessibleName, 2000) || undefined,
        text: sensitive ? undefined : clean(element.innerText || element.textContent, 4000) || undefined,
        locator: {{ selector: selector(element), xpath: xpath(element) }},
        bounds: rect(element.getBoundingClientRect())
      }};
    }};
    const under = (x, y) => {{
      glass.style.pointerEvents = 'none';
      let element = document.elementFromPoint(x, y);
      glass.style.pointerEvents = 'auto';
      while (element?.shadowRoot && typeof element.shadowRoot.elementFromPoint === 'function') {{
        const nested = element.shadowRoot.elementFromPoint(x, y);
        if (!nested || nested === element) break;
        element = nested;
      }}
      return element instanceof Element && element !== document.documentElement && element !== document.body ? element : null;
    }};
    const paint = (bounds, element, original = null) => {{
      if (!bounds) {{ highlight.style.display = 'none'; badge.style.display = 'none'; ancestorHighlight.style.display = 'none'; return; }}
      const selectedBounds = original?.getBoundingClientRect() ?? bounds;
      highlight.style.borderStyle = original ? 'dashed' : 'solid';
      Object.assign(ancestorHighlight.style, {{ display: original ? 'block' : 'none', left: bounds.x + 'px', top: bounds.y + 'px', width: bounds.width + 'px', height: bounds.height + 'px' }});
      badge.style.backgroundColor = original ? options.ancestorColor : options.borderColor;
      highlight.style.transitionProperty = start ? 'none' : 'left, top, width, height';
      Object.assign(highlight.style, {{ display: 'block', left: selectedBounds.x + 'px', top: selectedBounds.y + 'px', width: selectedBounds.width + 'px', height: selectedBounds.height + 'px' }});
      const description = element ? element.tagName.toLowerCase() + (element.id ? '#' + element.id : '') + [...element.classList].map(name => '.' + name).join('') : options.regionLabel;
      badge.textContent = description.length > 2048 ? description.slice(0, 2047) + '…' : description;
      badge.title = badge.textContent;
      const gap = parseFloat(options.labelGap) || 0;
      Object.assign(badge.style, {{ display: 'block', maxWidth: Math.max(0, Math.min(parseFloat(options.labelMaxWidth), innerWidth - gap * 2)) + 'px', transitionProperty: 'none' }});
      const left = Math.max(gap, Math.min(bounds.x, innerWidth - gap - badge.offsetWidth));
      const above = bounds.y - gap - badge.offsetHeight;
      const below = bounds.y + bounds.height + gap;
      const top = above >= gap ? above : below;
      if (top < gap || top + badge.offsetHeight > innerHeight - gap) {{ badge.style.display = 'none'; return; }}
      Object.assign(badge.style, {{ left: left + 'px', top: top + 'px' }});
    }};
    const scheduleRepaint = () => {{
      if (start || !pointer || finished || paintFrame) return;
      paintFrame = requestAnimationFrame(() => {{
        paintFrame = 0;
        if (start || !pointer || finished) return;
        const element = pendingAncestor ?? committedAncestor ?? under(pointer.x, pointer.y);
        paint(element?.getBoundingClientRect(), element, pendingAncestor ? ancestorBase : null);
      }});
    }};
    const selectionRect = event => ({{ x: Math.min(start.x, event.clientX), y: Math.min(start.y, event.clientY), width: Math.abs(start.x - event.clientX), height: Math.abs(start.y - event.clientY) }});
    const finish = result => {{
      if (finished) return;
      finished = true;
      resetAncestor();
      glass.remove();
      document.removeEventListener('keydown', keydown, true);
      document.removeEventListener('scroll', scheduleRepaint, true);
      window.removeEventListener('resize', scheduleRepaint);
      if (paintFrame) cancelAnimationFrame(paintFrame);
      paintFrame = 0;
      state.cancel = null;
      if (result) post({{ kimiAnnotation: true, kind: 'picked', id, capture: result }});
      else post({{ kimiAnnotation: true, kind: 'cancelled', id }});
    }};
    const keydown = event => {{
      event.preventDefault(); event.stopImmediatePropagation();
      if (event.key === 'Escape') finish(null);
    }};
    state.cancel = () => finish(null);
    document.addEventListener('keydown', keydown, true);
    document.addEventListener('scroll', scheduleRepaint, true);
    window.addEventListener('resize', scheduleRepaint);
    glass.addEventListener('contextmenu', event => event.preventDefault());
    glass.addEventListener('pointerdown', event => {{
      if (!event.isTrusted || event.button !== 0) return;
      event.preventDefault(); event.stopImmediatePropagation();
      start = {{ x: event.clientX, y: event.clientY, scrollX, scrollY }};
      selected = pendingAncestor ?? committedAncestor ?? under(event.clientX, event.clientY);
      resetAncestor();
      glass.setPointerCapture(event.pointerId);
    }});
    glass.addEventListener('pointermove', event => {{
      if (pointer && (pointer.x !== event.clientX || pointer.y !== event.clientY)) resetAncestor();
      pointer = {{ x: event.clientX, y: event.clientY }};
      if (start) {{
        paint(selectionRect(event));
      }} else {{
        const element = pendingAncestor ?? committedAncestor ?? under(event.clientX, event.clientY);
        paint(element?.getBoundingClientRect(), element, pendingAncestor ? ancestorBase : null);
      }}
    }});
    glass.addEventListener('pointerleave', () => {{ resetAncestor(); pointer = null; if (!start) paint(null); }});
    glass.addEventListener('wheel', event => {{
      if (!event.isTrusted || start || finished) return;
      if (pointer && (pointer.x !== event.clientX || pointer.y !== event.clientY)) resetAncestor();
      pointer = {{ x: event.clientX, y: event.clientY }};
      if (event.deltaY >= 0) {{ resetAncestor(); scheduleRepaint(); return; }}
      event.preventDefault();
      event.stopImmediatePropagation();
      wheelDistance += -event.deltaY * (event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? innerHeight : 1);
      if (wheelDistance >= 48) {{
        wheelDistance = 0;
        const base = ancestorBase ?? committedAncestor ?? under(pointer.x, pointer.y);
        const candidate = (pendingAncestor ?? base)?.parentElement;
        if (candidate?.isConnected) {{
          ancestorBase = base;
          pendingAncestor = candidate;
          paint(candidate.getBoundingClientRect(), candidate, base);
        }}
      }}
      clearTimeout(ancestorTimer);
      ancestorTimer = setTimeout(() => {{
        if (finished || !pendingAncestor) return;
        committedAncestor = pendingAncestor.isConnected ? pendingAncestor : null;
        pendingAncestor = ancestorBase = null;
        wheelDistance = 0;
        const element = committedAncestor ?? under(pointer.x, pointer.y);
        paint(element?.getBoundingClientRect(), element);
      }}, 1000);
    }}, {{ passive: false }});
    glass.addEventListener('pointercancel', () => finish(null));
    const captureTarget = (target, element) => {{
      if (target.bounds.width < 1 || target.bounds.height < 1) {{ finish(null); return; }}
      state.targets.set(id, {{ element, target, scrollX, scrollY, marker: null }});
      finish({{ version: 1, id, ordinal: options.ordinal ?? 1, label: target.kind === 'region' ? 'Region' : 'Element', capturedAt: new Date().toISOString(), page: {{ url: location.href, title: document.title }}, target, viewport: viewport() }});
    }};
    glass.addEventListener('pointerup', event => {{
      if (!event.isTrusted || !start) return;
      event.preventDefault(); event.stopImmediatePropagation();
      if (scrollX !== start.scrollX || scrollY !== start.scrollY) {{ finish(null); return; }}
      const box = selectionRect(event);
      const dragged = box.width >= 4 && box.height >= 4;
      if (!dragged && (!selected || selected.tagName === 'IFRAME')) {{ start = null; paint(null); return; }}
      const target = dragged ? {{ kind: 'region', bounds: box }} : describe(selected);
      captureTarget(target, dragged ? null : selected);
    }});
    if (options.contextTargetId !== undefined) {{
      const saved = state.contextTarget;
      state.contextTarget = null;
      if (saved?.id !== options.contextTargetId || !saved.element?.isConnected) {{ finish(null); return; }}
      captureTarget(describe(saved.element), saved.element);
    }}
  }})()"##

fn browser_annotation_command_script(
    action: &str,
    id: &str,
    ordinal: i64,
    color: &str,
    font: &str,
) -> String {
    let action_json = serde_json::to_string(action).unwrap_or_else(|_| "\"\"".to_string());
    let id_json = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_string());
    let ordinal_json = serde_json::to_string(&ordinal).unwrap_or_else(|_| "1".to_string());
    let color_json = serde_json::to_string(color).unwrap_or_else(|_| "\"\"".to_string());
    let font_json = serde_json::to_string(font).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r##"(() => {{
    const state = globalThis.__kimiBrowserAnnotations;
    if (!state) return false;
    if ({action_json} === 'cancel') {{ state.cancel?.(); return true; }}
    state.updateMarkers = () => {{
      state.markerFrame = 0;
      let tracking = false;
      for (const [id, saved] of state.targets) {{
        if (!saved.marker || !saved.element) continue;
        if (!saved.element.isConnected) {{
          state.markerResize?.unobserve(saved.element);
          saved.marker.remove();
          saved.marker = null;
          state.targets.delete(id);
          continue;
        }}
        tracking = true;
        const bounds = saved.element.getBoundingClientRect();
        const style = {{ left: bounds.x + scrollX + 'px', top: bounds.y + scrollY + 'px', width: Math.max(1, bounds.width) + 'px', height: Math.max(1, bounds.height) + 'px', display: bounds.width > 0 && bounds.height > 0 ? '' : 'none' }};
        for (const [key, value] of Object.entries(style)) {{
          if (saved.marker.style[key] !== value) saved.marker.style[key] = value;
        }}
      }}
      if (!tracking) state.stopMarkerTracking?.();
    }};
    state.scheduleMarkers ??= () => {{
      if (!state.markerFrame) state.markerFrame = requestAnimationFrame(state.updateMarkers);
    }};
    state.stopMarkerTracking ??= () => {{
      if (state.markerFrame) cancelAnimationFrame(state.markerFrame);
      state.markerFrame = 0;
      state.markerTracking = false;
      state.markerMutations?.disconnect();
      state.markerResize?.disconnect();
      window.removeEventListener('scroll', state.scheduleMarkers, true);
      window.removeEventListener('resize', state.scheduleMarkers);
      document.removeEventListener('transitionend', state.scheduleMarkers, true);
      document.removeEventListener('animationend', state.scheduleMarkers, true);
    }};
    const refreshMarkers = () => {{
      if (state.markerFrame) cancelAnimationFrame(state.markerFrame);
      state.updateMarkers();
      const elements = [...state.targets.values()].filter(saved => saved.marker && saved.element?.isConnected).map(saved => saved.element);
      if (!elements.length) return;
      if (!state.markerTracking) {{
        state.markerTracking = true;
        window.addEventListener('scroll', state.scheduleMarkers, true);
        window.addEventListener('resize', state.scheduleMarkers);
        document.addEventListener('transitionend', state.scheduleMarkers, true);
        document.addEventListener('animationend', state.scheduleMarkers, true);
        const owned = node => node instanceof Element && (node.hasAttribute('data-kimi-browser-annotation') || node.closest('[data-kimi-browser-annotation]'));
        state.markerMutations ??= new MutationObserver(records => {{
          if (records.some(record => !owned(record.target) && (record.type !== 'childList' || [...record.addedNodes, ...record.removedNodes].some(node => !owned(node))))) state.scheduleMarkers();
        }});
        state.markerMutations.observe(document.documentElement, {{ subtree: true, childList: true, attributes: true, characterData: true }});
      }}
      state.markerResize ??= new ResizeObserver(state.scheduleMarkers);
      state.markerResize.disconnect();
      state.markerResize.observe(document.documentElement);
      for (const element of elements) state.markerResize.observe(element);
    }};
    const target = state.targets.get({id_json});
    if (!target) return false;
    if ({action_json} === 'remove') {{ target.marker?.remove(); state.targets.delete({id_json}); refreshMarkers(); return true; }}
    if ({action_json} === 'unmark') {{ target.marker?.remove(); target.marker = null; refreshMarkers(); return true; }}
    if (target.element && !target.element.isConnected) return false;
    if ({action_json} === 'locate') {{
      if (target.element) target.element.scrollIntoView({{ block: 'center', inline: 'center' }});
      else window.scrollTo(target.scrollX, target.scrollY);
    }}
    target.marker?.remove();
    const bounds = target.element ? target.element.getBoundingClientRect() : {{ ...target.target.bounds, x: target.target.bounds.x + target.scrollX - scrollX, y: target.target.bounds.y + target.scrollY - scrollY }};
    const marker = document.createElement('div');
    marker.dataset.kimiBrowserAnnotation = {id_json};
    const badge = document.createElement('span');
    badge.textContent = String({ordinal_json});
    Object.assign(badge.style, {{ position: 'absolute', left: '50%', bottom: '0', transform: 'translate(-50%, 50%)', width: '1.3rem', minWidth: '0', maxWidth: 'none', height: '1.3rem', minHeight: '0', maxHeight: 'none', padding: '0', border: '0', boxSizing: 'border-box', borderRadius: '50%', display: 'grid', placeItems: 'center', backgroundColor: {color_json}, color: 'white', fontFamily: {font_json}, fontSize: '0.75rem', lineHeight: '1', fontVariantNumeric: 'tabular-nums' }});
    marker.append(badge);
    Object.assign(marker.style, {{ position: 'absolute', left: bounds.x + scrollX + 'px', top: bounds.y + scrollY + 'px', width: Math.max(1, bounds.width) + 'px', height: Math.max(1, bounds.height) + 'px', border: '2px solid', borderColor: {color_json}, color: {color_json}, pointerEvents: 'none', zIndex: '2147483646', boxSizing: 'border-box', font: 'inherit' }});
    marker.style.visibility = state.screenshotMasks?.size ? 'hidden' : '';
    target.marker = marker; document.documentElement.append(marker); refreshMarkers(); return true;
  }})()"##

fn browser_annotation_screenshot_script(id: &str, hidden: bool, frame: Option<Value>) -> String {
    let id_json = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_string());
    let hidden_json = if hidden { "true" } else { "false" };
    let frame_json = serde_json::to_string(&frame).unwrap_or_else(|_| "null".to_string());
    format!(
        r##"(() => {{
    const state = globalThis.__kimiBrowserAnnotations;
    if (!state) return;
    const masks = state.screenshotMasks ??= new Set();
    if ({hidden_json}) {id_json} && masks.add({id_json});
    else masks.delete({id_json});
    for (const target of state.targets.values()) {{
      if (target.marker) target.marker.style.visibility = masks.size ? 'hidden' : '';
    }}
    const frames = state.screenshotFrames ??= new Map();
    frames.get({id_json})?.remove();
    frames.delete({id_json});
    const frame = {frame_json};
    if (!{hidden_json} || !frame) return;
    for (const existing of frames.values()) existing.style.visibility = 'hidden';
    const layer = document.createElement('div');
    const outline = document.createElement('div');
    const badge = document.createElement('div');
    layer.setAttribute('aria-hidden', 'true');
    Object.assign(layer.style, {{ position: 'fixed', inset: '0', pointerEvents: 'none', zIndex: '2147483647' }});
    const {{ bounds, ordinal, options }} = frame;
    Object.assign(outline.style, {{ position: 'absolute', left: bounds.x + 'px', top: bounds.y + 'px', width: bounds.width + 'px', height: bounds.height + 'px', border: '2px solid', borderColor: options.borderColor, borderRadius: options.borderRadius, boxSizing: 'border-box' }});
    const diameter = Math.max(1, (parseFloat(options.labelFontSize) || 0) + (parseFloat(options.labelGap) || 0) * 2);
    badge.textContent = String(frame.ordinal);
    Object.assign(badge.style, {{ position: 'absolute', left: Math.max(0, Math.min(innerWidth - diameter, bounds.x + bounds.width / 2 - diameter / 2)) + 'px', top: Math.max(0, Math.min(innerHeight - diameter, bounds.y + bounds.height - diameter / 2)) + 'px', width: diameter + 'px', minWidth: '0', maxWidth: 'none', height: diameter + 'px', minHeight: '0', maxHeight: 'none', padding: '0', border: '0', boxSizing: 'border-box', display: 'grid', placeItems: 'center', borderRadius: '50%', backgroundColor: options.borderColor, color: options.labelColor, fontFamily: options.labelFont, fontSize: options.labelFontSize, lineHeight: '1' }});
    layer.append(outline, badge);
    document.documentElement.append(layer);
    frames.set({id_json}, layer);
  }})()"##

fn browser_text_value(v: Option<&Value>) -> String {
    match v.and_then(Value::as_str) {
        Some(s) => s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect(),
        None => String::new(),
    }
}

fn browser_point_of(v: &Value, kx: &str, ky: &str) -> String {
    let x = v.get(kx).and_then(Value::as_f64).filter(|n| n.is_finite());
    let y = v.get(ky).and_then(Value::as_f64).filter(|n| n.is_finite());
    match (x, y) {
        (Some(x), Some(y)) => format!("({}, {})", x.round() as i64, y.round() as i64),
        _ => String::new(),
    }
}
