//! Port of packages/app-core/src/lib/serverAuth.ts with injectable storage/time.

use std::collections::HashMap;

pub const STORAGE_KEY: &str = "kimi-web.server-credential";
pub const FRAGMENT_PARAM: &str = "token";
pub const CREDENTIAL_TTL_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct StoredCredential {
    pub version: i64,
    pub credential: String,
    pub expires_at: f64,
}

pub trait AuthStorage {
    fn local_get(&self, key: &str) -> Option<String>;
    fn local_set(&mut self, key: &str, value: &str) -> Result<(), ()>;
    fn local_remove(&mut self, key: &str) -> Result<(), ()>;
    fn session_get(&self, key: &str) -> Option<String>;
    fn session_remove(&mut self, key: &str) -> Result<(), ()>;
}

#[derive(Default, Debug, Clone)]
pub struct MemoryAuthStorage {
    pub local: HashMap<String, String>,
    pub session: HashMap<String, String>,
    pub fail_local_set: bool,
    pub fail_local_remove: bool,
    pub fail_session_remove: bool,
}

impl AuthStorage for MemoryAuthStorage {
    fn local_get(&self, key: &str) -> Option<String> {
        self.local.get(key).cloned()
    }

    fn local_set(&mut self, key: &str, value: &str) -> Result<(), ()> {
        if self.fail_local_set {
            return Err(());
        }
        self.local.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn local_remove(&mut self, key: &str) -> Result<(), ()> {
        if self.fail_local_remove {
            return Err(());
        }
        self.local.remove(key);
        Ok(())
    }

    fn session_get(&self, key: &str) -> Option<String> {
        self.session.get(key).cloned()
    }

    fn session_remove(&mut self, key: &str) -> Result<(), ()> {
        if self.fail_session_remove {
            return Err(());
        }
        self.session.remove(key);
        Ok(())
    }
}

fn create_stored_credential(credential: &str, now_ms: f64) -> StoredCredential {
    StoredCredential {
        version: 1,
        credential: credential.to_string(),
        expires_at: now_ms + CREDENTIAL_TTL_MS,
    }
}

fn encode_stored_credential(stored: &StoredCredential) -> String {
    serde_json::json!({
        "version": stored.version,
        "credential": stored.credential,
        "expiresAt": stored.expires_at,
    })
    .to_string()
}

fn decode_stored_credential(raw: &str) -> Option<StoredCredential> {
    let parsed: serde_json::Value = serde_json::from_str(raw).ok()?;
    let object = parsed.as_object()?;
    if object.get("version").and_then(serde_json::Value::as_i64) != Some(1) {
        return None;
    }
    let credential = object.get("credential")?.as_str()?;
    if credential.is_empty() {
        return None;
    }
    let expires_at = object.get("expiresAt")?.as_f64()?;
    if !expires_at.is_finite() {
        return None;
    }
    Some(StoredCredential {
        version: 1,
        credential: credential.to_string(),
        expires_at,
    })
}

pub fn read_fragment_token(hash: &str) -> Option<String> {
    find_fragment_token(hash)
}

pub fn init_server_auth(storage: Box<dyn AuthStorage>) -> ServerAuth {
    ServerAuth::new(storage)
}

pub fn find_fragment_token(hash: &str) -> Option<String> {
    let rest = hash.strip_prefix('#')?;
    for pair in rest.split('&') {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or("");
        if key != FRAGMENT_PARAM {
            continue;
        }
        let raw = parts.next().unwrap_or("");
        let decoded = decode_form_component(raw);
        if decoded.is_empty() {
            return None;
        }
        return Some(decoded);
    }
    None
}

fn decode_form_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'+' {
            out.push(b' ');
            index += 1;
        } else if byte == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(byte_value) = hex.and_then(|text| u8::from_str_radix(text, 16).ok()) {
                out.push(byte_value);
                index += 3;
            } else {
                out.push(byte);
                index += 1;
            }
        } else {
            out.push(byte);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub struct ServerAuth {
    memory: Option<StoredCredential>,
    storage: Box<dyn AuthStorage>,
    listeners: HashMap<u64, Box<dyn Fn()>>,
    next_listener_id: u64,
}

impl ServerAuth {
    pub fn new(storage: Box<dyn AuthStorage>) -> Self {
        Self {
            memory: None,
            storage,
            listeners: HashMap::new(),
            next_listener_id: 1,
        }
    }

    pub fn storage(&self) -> &dyn AuthStorage {
        self.storage.as_ref()
    }

    fn persist_credential(&mut self, stored: &StoredCredential) {
        let _ = self
            .storage
            .local_set(STORAGE_KEY, &encode_stored_credential(stored));
    }

    fn load_stored(&mut self, now_ms: f64) -> Option<StoredCredential> {
        let raw = self.storage.local_get(STORAGE_KEY);
        if let Some(raw) = raw.filter(|value| !value.is_empty()) {
            let stored = decode_stored_credential(&raw);
            if stored.is_none() {
                let migrated = create_stored_credential(&raw, now_ms);
                let mut migration_recorded = false;
                if self
                    .storage
                    .local_set(STORAGE_KEY, &encode_stored_credential(&migrated))
                    .is_ok()
                {
                    migration_recorded = true;
                }
                if !migration_recorded {
                    let mut removed_ok = true;
                    if self.storage.local_get(STORAGE_KEY).as_deref() == Some(raw.as_str()) {
                        removed_ok = self.storage.local_remove(STORAGE_KEY).is_ok();
                    }
                    if removed_ok {
                        migration_recorded = true;
                    }
                }
                let _ = self.storage.session_remove(STORAGE_KEY);
                return if migration_recorded { Some(migrated) } else { None };
            }
            let stored = stored?;
            if stored.expires_at > now_ms {
                return Some(stored);
            }
            let _ = self.storage.session_remove(STORAGE_KEY);
            if self.storage.local_get(STORAGE_KEY).as_deref() == Some(raw.as_str()) {
                let _ = self.storage.local_remove(STORAGE_KEY);
            }
            return None;
        }
        let legacy = self
            .storage
            .session_get(STORAGE_KEY)
            .filter(|value| !value.is_empty());
        if let Some(legacy) = legacy {
            let migrated = create_stored_credential(&legacy, now_ms);
            let mut migration_recorded = false;
            if self
                .storage
                .local_set(STORAGE_KEY, &encode_stored_credential(&migrated))
                .is_ok()
            {
                migration_recorded = true;
            }
            if self.storage.session_remove(STORAGE_KEY).is_ok() {
                migration_recorded = true;
            }
            return if migration_recorded { Some(migrated) } else { None };
        }
        None
    }

    pub fn init(&mut self, fragment_token: Option<&str>, now_ms: f64) -> bool {
        if let Some(token) = fragment_token.filter(|token| !token.is_empty()) {
            self.set_credential(token, now_ms);
            return true;
        }
        self.memory = self.load_stored(now_ms);
        self.memory.is_some()
    }

    pub fn get_credential(&mut self, now_ms: f64) -> Option<String> {
        let memory = self.memory.clone()?;
        if memory.expires_at <= now_ms {
            self.clear_expired_credential(&memory);
            return None;
        }
        Some(memory.credential)
    }

    fn clear_expired_credential(&mut self, expired: &StoredCredential) {
        self.memory = None;
        let _ = self.storage.session_remove(STORAGE_KEY);
        let raw = self.storage.local_get(STORAGE_KEY);
        let stored = raw
            .as_deref()
            .and_then(decode_stored_credential);
        let matches_expired = match stored {
            None => raw.as_deref() == Some(expired.credential.as_str()),
            Some(stored) => {
                stored.credential == expired.credential && stored.expires_at == expired.expires_at
            }
        };
        if matches_expired {
            let _ = self.storage.local_remove(STORAGE_KEY);
        }
    }

    pub fn set_credential(&mut self, value: &str, now_ms: f64) {
        let stored = create_stored_credential(value, now_ms);
        self.memory = Some(stored.clone());
        self.persist_credential(&stored);
        let _ = self.storage.session_remove(STORAGE_KEY);
    }

    pub fn clear_credential(&mut self) {
        let rejected = self.memory.take();
        let raw = self.storage.local_get(STORAGE_KEY);
        let stored = raw
            .as_deref()
            .and_then(decode_stored_credential);
        let persisted_credential = stored
            .as_ref()
            .map(|stored| stored.credential.clone())
            .or_else(|| raw.clone());
        let matches_rejected = rejected
            .as_ref()
            .map(|rejected| persisted_credential.as_deref() == Some(rejected.credential.as_str()))
            .unwrap_or(false);
        if matches_rejected {
            let _ = self.storage.local_remove(STORAGE_KEY);
        }
        let _ = self.storage.session_remove(STORAGE_KEY);
    }

    pub fn on_auth_required(&mut self, listener: Box<dyn Fn()>) -> u64 {
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.listeners.insert(id, listener);
        id
    }

    pub fn unsubscribe(&mut self, listener_id: u64) {
        self.listeners.remove(&listener_id);
    }

    pub fn mark_auth_required(&mut self) {
        self.clear_credential();
        for listener in self.listeners.values() {
            listener();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[core::prelude::v1::test]
    fn extracts_fragment_token_and_decodes_form_component() {
        assert_eq!(find_fragment_token("#a=1&token=abc%2Fd+e").as_deref(), Some("abc/d e"));
        assert_eq!(find_fragment_token("#token="), None);
        assert_eq!(find_fragment_token("token=abc"), None);
        assert_eq!(find_fragment_token("#other=1"), None);
    }

    #[core::prelude::v1::test]
    fn decodes_and_encodes_stored_credentials() {
        let stored = StoredCredential { version: 1, credential: "tok".to_string(), expires_at: 123.0 };
        let encoded = encode_stored_credential(&stored);
        assert_eq!(decode_stored_credential(&encoded), Some(stored));
        assert_eq!(decode_stored_credential("{\"version\":2,\"credential\":\"a\",\"expiresAt\":1}"), None);
        assert_eq!(decode_stored_credential("{\"version\":1,\"credential\":\"\",\"expiresAt\":1}"), None);
        assert_eq!(decode_stored_credential("legacy-raw-token"), None);
    }

    #[core::prelude::v1::test]
    fn migrates_legacy_raw_and_session_values() {
        let mut storage = MemoryAuthStorage::default();
        storage.local.insert(STORAGE_KEY.to_string(), "raw-token".to_string());
        let mut auth = ServerAuth::new(Box::new(storage));
        assert!(auth.init(None, 1000.0));
        assert_eq!(auth.get_credential(1000.0).as_deref(), Some("raw-token"));
        let persisted = auth.storage().local_get(STORAGE_KEY).unwrap();
        let decoded = decode_stored_credential(&persisted).unwrap();
        assert_eq!(decoded.expires_at, 1000.0 + CREDENTIAL_TTL_MS);

        let mut storage = MemoryAuthStorage::default();
        storage.session.insert(STORAGE_KEY.to_string(), "session-token".to_string());
        let mut auth = ServerAuth::new(Box::new(storage));
        assert!(auth.init(None, 2000.0));
        assert_eq!(auth.get_credential(2000.0).as_deref(), Some("session-token"));
        assert!(auth.storage().session_get(STORAGE_KEY).is_none());
        assert!(auth.storage().local_get(STORAGE_KEY).is_some());
    }

    #[core::prelude::v1::test]
    fn expires_clears_and_notifies_listeners() {
        let mut auth = ServerAuth::new(Box::new(MemoryAuthStorage::default()));
        assert!(!auth.init(None, 0.0));
        assert!(auth.init(Some("fragment-token"), 1000.0));
        let called = Rc::new(Cell::new(0usize));
        let flag = called.clone();
        let listener_id = auth.on_auth_required(Box::new(move || flag.set(flag.get() + 1)));
        assert_eq!(auth.get_credential(1000.0).as_deref(), Some("fragment-token"));
        assert_eq!(auth.get_credential(1000.0 + CREDENTIAL_TTL_MS + 1.0), None);
        assert!(auth.storage().local_get(STORAGE_KEY).is_none());
        auth.set_credential("again", 5000.0);
        auth.mark_auth_required();
        assert_eq!(called.get(), 1);
        assert!(auth.get_credential(5000.0).is_none());
        assert!(auth.storage().local_get(STORAGE_KEY).is_none());
        auth.unsubscribe(listener_id);
        auth.mark_auth_required();
        assert_eq!(called.get(), 1);
    }
}