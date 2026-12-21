//! Port of `apps/desktop/src/main/browser/browser-receipt-worker.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-receipt-worker.ts";
pub const TS_LINES: usize = 11;
pub const TS_FUNCTIONS: &[&str] = &["handleReceiptCropMessage"];
#[derive(Clone, Debug, PartialEq)]
pub struct ReceiptCropJob {
    pub id: u32,
    pub bytes: Vec<u8>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ReceiptCropBitmap {
    pub bgra: Vec<u8>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ReceiptWorkerReply {
    pub id: u32,
    pub bitmap: Option<ReceiptCropBitmap>,
    pub error: Option<String>,
}
pub fn handle_receipt_crop_message(
    job: ReceiptCropJob,
    crop: &dyn Fn(&ReceiptCropJob) -> Result<Option<ReceiptCropBitmap>, String>,
) -> ReceiptWorkerReply {
    match crop(&job) {
        Ok(bitmap) => ReceiptWorkerReply { id: job.id, bitmap, error: None },
        Err(err) => ReceiptWorkerReply { id: job.id, bitmap: None, error: Some(err) },
    }
}
#[cfg(test)]
mod tests {
    use super::{handle_receipt_crop_message, ReceiptCropBitmap, ReceiptCropJob};
    #[test]
    fn wraps_success_and_failure() {
        let job = ReceiptCropJob { id: 2, bytes: vec![1] };
        let ok = handle_receipt_crop_message(job.clone(), &|_| Ok(Some(ReceiptCropBitmap { bgra: vec![7] })));
        assert_eq!(ok.bitmap.unwrap().bgra, vec![7]);
        let err = handle_receipt_crop_message(job, &|_| Err("bad".into()));
        assert_eq!(err.error.as_deref(), Some("bad"));
        assert!(err.bitmap.is_none());
    }
}