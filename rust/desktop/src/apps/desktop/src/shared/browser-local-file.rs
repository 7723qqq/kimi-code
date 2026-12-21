//! Port of apps/desktop/src/shared/browser-local-file.ts.

fn encode_file_path(path: &str) -> String {
    let mut out = String::new();
    for ch in path.chars() {
        let allowed = ch.is_ascii_alphanumeric() || matches!(ch, '/' | ':' | '-' | '_' | '.' | '~');
        if allowed {
            out.push(ch);
        } else {
            let mut utf8 = [0u8; 4];
            for byte in ch.encode_utf8(&mut utf8).as_bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

fn encode_file_path_preserving_percent(path: &str) -> String {
    let chars: Vec<char> = path.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '%' && i + 2 < chars.len() && chars[i + 1].is_ascii_hexdigit() && chars[i + 2].is_ascii_hexdigit() {
            out.push('%');
            out.push(chars[i + 1].to_ascii_uppercase());
            out.push(chars[i + 2].to_ascii_uppercase());
            i += 3;
            continue;
        }
        let allowed = ch.is_ascii_alphanumeric() || matches!(ch, '/' | ':' | '-' | '_' | '.' | '~');
        if allowed {
            out.push(ch);
        } else {
            let mut utf8 = [0u8; 4];
            for byte in ch.encode_utf8(&mut utf8).as_bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        i += 1;
    }
    out
}

fn normalize_file_url(input: &str) -> Option<String> {
    let rest = input.get(5..)?;
    let rest = rest.replace('\\', "/");
    if let Some(after) = rest.strip_prefix("//") {
        let (host, path) = match after.find('/') {
            Some(index) => (&after[..index], &after[index..]),
            None => (after, ""),
        };
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        if !path.starts_with('/') {
            return None;
        }
        return Some(format!("file://{}", encode_file_path_preserving_percent(path)));
    }
    if rest.starts_with('/') {
        return Some(format!("file://{}", encode_file_path_preserving_percent(&rest)));
    }
    None
}

pub fn local_file_address_url(address: &str, platform: &str) -> Option<String> {
    let input = address.trim();
    if input.is_empty() {
        return None;
    }
    if input
        .as_bytes()
        .get(..5)
        .map(|prefix| prefix.eq_ignore_ascii_case(b"file:"))
        .unwrap_or(false)
    {
        return normalize_file_url(input);
    }
    if input.contains('\0') {
        return None;
    }
    let windows = platform == "win32";
    let absolute = if windows {
        let bytes = input.as_bytes();
        bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/')
    } else {
        input.starts_with('/')
    };
    if !absolute {
        return None;
    }
    let normalized = if windows {
        let mut path = input.replace('\\', "/");
        if !path.starts_with('/') {
            path.insert(0, '/');
        }
        path
    } else {
        input.to_string()
    };
    Some(format!("file://{}", encode_file_path(&normalized)))
}

#[cfg(test)]
mod tests {
    use super::local_file_address_url;

    #[core::prelude::v1::test]
    fn converts_absolute_paths_and_file_urls() {
        assert_eq!(
            local_file_address_url("C:\\Users\\A B\\c.txt", "win32").as_deref(),
            Some("file:///C:/Users/A%20B/c.txt")
        );
        assert_eq!(
            local_file_address_url("/tmp/c.txt", "linux").as_deref(),
            Some("file:///tmp/c.txt")
        );
        assert_eq!(
            local_file_address_url("file:///tmp/c.txt", "linux").as_deref(),
            Some("file:///tmp/c.txt")
        );
        assert_eq!(
            local_file_address_url("file://localhost/tmp/A%20B.txt", "linux").as_deref(),
            Some("file:///tmp/A%20B.txt")
        );
        assert!(local_file_address_url("file://server/share/a", "win32").is_none());
        assert!(local_file_address_url("relative/path", "linux").is_none());
        assert!(local_file_address_url("/tmp/a\0b", "linux").is_none());
        assert!(local_file_address_url("C:/a", "linux").is_none());
    }
}