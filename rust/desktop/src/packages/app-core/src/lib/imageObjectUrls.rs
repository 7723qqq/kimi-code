//! Port of `packages/app-core/src/lib/imageObjectUrls.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-core/src/lib/imageObjectUrls.ts";
pub const TS_LINES: usize = 25;

pub const TS_FUNCTIONS: &[&str] = &[
    "createImageObjectUrl",
    "retainImageObjectUrl",
    "releaseImageObjectUrl",
];

pub trait ImageObjectUrlApi {
    fn create_object_url(&mut self) -> String;
    fn revoke_object_url(&mut self, url: &str);
}

#[derive(Clone, Debug, Default)]
pub struct MemoryImageObjectUrlApi {
    pub next_id: u64,
    pub active: std::collections::BTreeSet<String>,
}

impl ImageObjectUrlApi for MemoryImageObjectUrlApi {
    fn create_object_url(&mut self) -> String {
        self.next_id += 1;
        let url = format!("blob:kimi-desktop/{}", self.next_id);
        self.active.insert(url.clone());
        url
    }
    fn revoke_object_url(&mut self, url: &str) {
        self.active.remove(url);
    }
}

fn owners() -> &'static Mutex<HashMap<String, usize>> {
    static OWNERS: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    OWNERS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn create_image_object_url(api: &mut dyn ImageObjectUrlApi) -> String {
    let url = api.create_object_url();
    owners().lock().unwrap().insert(url.clone(), 1);
    url
}

pub fn retain_image_object_url(url: &str) -> bool {
    if !url.starts_with("blob:") {
        return false;
    }
    let mut map = owners().lock().unwrap();
    match map.get_mut(url) {
        Some(count) => {
            *count += 1;
            true
        }
        None => false,
    }
}

pub fn release_image_object_url(api: &mut dyn ImageObjectUrlApi, url: &str) {
    let should_revoke = {
        let mut map = owners().lock().unwrap();
        match map.get_mut(url) {
            None => return,
            Some(count) if *count > 1 => {
                *count -= 1;
                false
            }
            Some(_) => {
                map.remove(url);
                true
            }
        }
    };
    if should_revoke {
        api.revoke_object_url(url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        created: usize,
        revoked: Vec<String>,
    }

    impl ImageObjectUrlApi for Host {
        fn create_object_url(&mut self) -> String {
            let url = format!("blob:mock-{}", self.created);
            self.created += 1;
            url
        }
        fn revoke_object_url(&mut self, url: &str) {
            self.revoked.push(url.to_string());
        }
    }

    #[core::prelude::v1::test]
    fn tracks_owners_and_revokes_once() {
        let mut host = Host::default();
        let url = create_image_object_url(&mut host);
        assert_eq!(url, "blob:mock-0");
        assert!(retain_image_object_url(&url));
        assert!(!retain_image_object_url("blob:unknown"));
        assert!(!retain_image_object_url("https://example.com/a.png"));
        release_image_object_url(&mut host, &url);
        assert_eq!(host.revoked, Vec::<String>::new());
        release_image_object_url(&mut host, &url);
        assert_eq!(host.revoked, vec!["blob:mock-0"]);
        release_image_object_url(&mut host, &url);
        assert_eq!(host.revoked, vec!["blob:mock-0"]);

        let second = create_image_object_url(&mut host);
        assert_eq!(second, "blob:mock-1");
        assert!(retain_image_object_url(&second));
        release_image_object_url(&mut host, &second);
        assert_eq!(host.revoked, vec!["blob:mock-0"]);
        release_image_object_url(&mut host, &second);
        assert_eq!(host.revoked, vec!["blob:mock-0", "blob:mock-1"]);
        release_image_object_url(&mut host, &second);
        assert_eq!(host.revoked, vec!["blob:mock-0", "blob:mock-1"]);
        release_image_object_url(&mut host, "blob:never-created");
        assert_eq!(host.revoked.len(), 2);
    }
}
