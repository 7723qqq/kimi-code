//! Port of apps/desktop/src/shared/browser-receipt.ts.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReceiptImage {
    pub id: String,
    pub mime_type: String,
    pub data: String,
    pub width: f64,
    pub height: f64,
    pub point: Option<(f64, f64)>,
    pub box_rect: Option<(f64, f64, f64, f64)>,
}

pub fn is_receipt_id_text(text: &str) -> bool {
    text.len() == 14
        && text.starts_with("r-")
        && text[2..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn is_receipt_session_id_text(text: &str) -> bool {
    let units = text.encode_utf16().count();
    (1..=128).contains(&units)
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn read_unit(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    (number.is_finite() && (0.0..=1.0).contains(&number)).then_some(number)
}

fn read_size(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    (number.is_finite() && number > 0.0 && number <= 100_000.0).then_some(number)
}

pub fn parse_browser_receipt_image(value: &Value) -> Option<BrowserReceiptImage> {
    let object = value.as_object()?;
    let id = object.get("id")?.as_str()?;
    if !is_receipt_id_text(id) {
        return None;
    }
    let mime_type = object.get("mimeType")?.as_str()?;
    if mime_type != "image/jpeg" {
        return None;
    }
    let data = object.get("data")?.as_str()?;
    let data_units = data.encode_utf16().count();
    if data_units == 0 || data_units > 16_000_000 {
        return None;
    }
    let width = read_size(object.get("width")?)?;
    let height = read_size(object.get("height")?)?;
    let point = match object.get("point") {
        None => None,
        Some(Value::Null) => return None,
        Some(point) => {
            let point = point.as_object()?;
            Some((read_unit(point.get("x")?)?, read_unit(point.get("y")?)?))
        }
    };
    let box_rect = match object.get("box") {
        None => None,
        Some(Value::Null) => return None,
        Some(box_value) => {
            let box_object = box_value.as_object()?;
            Some((
                read_unit(box_object.get("x")?)?,
                read_unit(box_object.get("y")?)?,
                read_unit(box_object.get("width")?)?,
                read_unit(box_object.get("height")?)?,
            ))
        }
    };
    Some(BrowserReceiptImage {
        id: id.to_string(),
        mime_type: mime_type.to_string(),
        data: data.to_string(),
        width,
        height,
        point,
        box_rect,
    })
}

pub fn parse_browser_receipt_read(value: &Value) -> Option<(String, String)> {
    let object = value.as_object()?;
    let session_id = object.get("sessionId")?.as_str()?;
    let receipt_id = object.get("receiptId")?.as_str()?;
    (is_receipt_session_id_text(session_id) && is_receipt_id_text(receipt_id))
        .then(|| (session_id.to_string(), receipt_id.to_string()))
}

pub fn parse_browser_receipt_copy(value: &Value) -> Option<(String, String)> {
    let object = value.as_object()?;
    let source_id = object.get("sourceId")?.as_str()?;
    let target_id = object.get("targetId")?.as_str()?;
    (is_receipt_session_id_text(source_id) && is_receipt_session_id_text(target_id))
        .then(|| (source_id.to_string(), target_id.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_receipt_ids_and_images() {
        assert!(is_receipt_id_text("r-0123456789ab"));
        assert!(!is_receipt_id_text("r-0123456789AB"));
        assert!(!is_receipt_id_text("r-123"));
        let image = parse_browser_receipt_image(&json!({
            "id": "r-0123456789ab", "mimeType": "image/jpeg", "data": "abc",
            "width": 10, "height": 20, "point": {"x": 0.5, "y": 1}, "box": {"x": 0, "y": 0, "width": 1, "height": 0.5}
        }))
        .unwrap();
        assert_eq!(image.point, Some((0.5, 1.0)));
        assert_eq!(image.box_rect, Some((0.0, 0.0, 1.0, 0.5)));
        assert!(parse_browser_receipt_image(&json!({
            "id": "r-0123456789ab", "mimeType": "image/png", "data": "abc", "width": 10, "height": 20
        })).is_none());
        assert!(parse_browser_receipt_image(&json!({
            "id": "r-0123456789ab", "mimeType": "image/jpeg", "data": "abc", "width": 0, "height": 20
        })).is_none());
    }

    #[core::prelude::v1::test]
    fn validates_read_and_copy_payloads() {
        assert!(parse_browser_receipt_read(&json!({"sessionId": "s_1", "receiptId": "r-0123456789ab"})).is_some());
        assert!(parse_browser_receipt_read(&json!({"sessionId": "", "receiptId": "r-0123456789ab"})).is_none());
        assert_eq!(
            parse_browser_receipt_copy(&json!({"sourceId": "a", "targetId": "b"})),
            Some(("a".to_string(), "b".to_string()))
        );
        assert!(parse_browser_receipt_copy(&json!({"sourceId": "a"})).is_none());
    }
}