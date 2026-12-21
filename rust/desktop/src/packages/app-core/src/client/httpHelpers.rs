//! Port of the former `packages/app-core/src/client/httpHelpers.ts` (no longer present in the TS tree).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn req_or_error(http: &Http, method: &str, path: &str) -> Value {
    match http.request(method, path, None) {
        Ok(data) => data,
        Err(e) => json!({ "error": e }),
    }
}
