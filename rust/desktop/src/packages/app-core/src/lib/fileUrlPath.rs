//! Port of packages/app-core/src/lib/fileUrlPath.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub fn file_url_path(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if !trimmed.to_ascii_lowercase().starts_with("file:") {
        return None;
    }
    let rest = &trimmed[5..];
    if rest.starts_with("///") {
        let path = percent_decode(&rest[2..]);
        if path.len() >= 4 {
            let bytes = path.as_bytes();
            if bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' && bytes[3] == b'/' {
                return Some(path[1..].to_string());
            }
        }
        return Some(path);
    }
    if let Some(stripped) = rest.strip_prefix("//") {
        let slash = stripped.find('/')?;
        let host = &stripped[..slash];
        if host.is_empty() {
            return None;
        }
        let path = percent_decode(&stripped[slash..]);
        return Some(format!("\\\\{}{}", host, path.replace('/', "\\")));
    }
    let path = percent_decode(rest.split(['?', '#']).next().unwrap_or(""));
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::file_url_path;

    #[core::prelude::v1::test]
    fn parses_file_urls() {
        assert_eq!(file_url_path("file:///C:/Users/a%20b/x.txt"), Some("C:/Users/a b/x.txt".to_string()));
        assert_eq!(file_url_path("file://server/share/f.txt"), Some("\\\\server\\share\\f.txt".to_string()));
        assert_eq!(file_url_path("file:///tmp/a.txt"), Some("/tmp/a.txt".to_string()));
        assert_eq!(file_url_path("https://example.com/a"), None);
        assert_eq!(file_url_path("not a url"), None);
    }
}