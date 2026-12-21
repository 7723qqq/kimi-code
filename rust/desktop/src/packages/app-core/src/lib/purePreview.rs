pub fn is_pure_preview_file(path: &str, mime: &str) -> bool {
    if mime.starts_with("image/") || mime == "application/pdf" {
        return true;
    }
    path.to_lowercase().ends_with(".pdf")
}

pub fn is_office_document_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    let dot = match lower.rfind('.') {
        Some(index) => index,
        None => return false,
    };
    let ext = &lower[dot + 1..];
    let bytes = ext.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    if !matches!(ext, "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx") {
        return false;
    }
    let _ = bytes;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_previewable_mime_and_pdf_paths() {
        assert!(is_pure_preview_file("a.bin", "image/png"));
        assert!(is_pure_preview_file("a.bin", "application/pdf"));
        assert!(is_pure_preview_file("REPORT.PDF", "application/octet-stream"));
        assert!(!is_pure_preview_file("a.txt", "text/plain"));
    }

    #[core::prelude::v1::test]
    fn detects_office_extensions_case_insensitively() {
        for path in ["a.doc", "a.docx", "a.xls", "a.xlsx", "a.ppt", "a.pptx", "DIR/A.DOCX"] {
            assert!(is_office_document_path(path), "{path}");
        }
        assert!(!is_office_document_path("a.docx.bak"));
        assert!(!is_office_document_path("docx"));
    }
}