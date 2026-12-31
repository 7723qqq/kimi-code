//! Port of packages/app-client/src/stores/clientConfigLoader.ts (state machine).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigLoadState {
    Idle,
    Loading,
    Settled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RefreshFlight {
    request_id: u64,
    signal: Option<u64>,
    background: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientConfigLoader<T> {
    value: Option<T>,
    load_state: ConfigLoadState,
    refresh_flight: Option<RefreshFlight>,
    latest_request: Option<u64>,
    next_request: u64,
}

impl<T> Default for ClientConfigLoader<T> {
    fn default() -> Self {
        Self {
            value: None,
            load_state: ConfigLoadState::Idle,
            refresh_flight: None,
            latest_request: None,
            next_request: 0,
        }
    }
}

impl<T> ClientConfigLoader<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }

    pub fn load_state(&self) -> ConfigLoadState {
        self.load_state
    }

    pub fn accept_value(&mut self, value: Option<T>) {
        self.value = value;
        self.load_state = ConfigLoadState::Settled;
        self.latest_request = None;
        self.refresh_flight = None;
    }

    pub fn start_refresh(
        &mut self,
        signal: Option<u64>,
        background: bool,
        signal_aborted: bool,
    ) -> Option<u64> {
        if let Some(flight) = self.refresh_flight.as_ref() {
            if flight.signal == signal && flight.background == background && !signal_aborted {
                return None;
            }
        }
        self.value = None;
        self.load_state = ConfigLoadState::Loading;
        self.next_request += 1;
        let request_id = self.next_request;
        self.latest_request = Some(request_id);
        self.refresh_flight = Some(RefreshFlight { request_id, signal, background });
        Some(request_id)
    }

    pub fn complete(&mut self, request_id: u64, outcome: Result<Option<T>, ()>) -> bool {
        let is_latest = self.latest_request == Some(request_id);
        if is_latest {
            self.value = match outcome {
                Ok(value) => value,
                Err(()) => None,
            };
        }
        let was_active_flight = self
            .refresh_flight
            .as_ref()
            .map(|flight| flight.request_id == request_id)
            .unwrap_or(false);
        if was_active_flight {
            self.refresh_flight = None;
        }
        if is_latest {
            self.load_state = ConfigLoadState::Settled;
        }
        was_active_flight
    }

    pub fn needs_load(&self) -> bool {
        self.value.is_none() && self.load_state != ConfigLoadState::Settled
    }

    pub fn refresh(
        &mut self,
        name: &str,
        parse: impl FnOnce(&serde_json::Value) -> T,
        signal: Option<u64>,
        background: bool,
        signal_aborted: bool,
    ) -> Result<(), String> {
        let Some(request_id) = self.start_refresh(signal, background, signal_aborted) else { return Ok(()); };
        let result = if signal_aborted {
            Err("client config request aborted".to_string())
        } else {
            crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| {
                api.call("getClientConfig", &serde_json::json!([name, { "background": background }]))
            }).map(|raw| if raw.is_null() { None } else { Some(parse(&raw)) })
        };
        match result {
            Ok(value) => { self.complete(request_id, Ok(value)); Ok(()) }
            Err(error) => { self.complete(request_id, Err(())); Err(error) }
        }
    }

    pub fn reset(&mut self) {
        self.value = None;
        self.load_state = ConfigLoadState::Idle;
        self.refresh_flight = None;
        self.latest_request = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn dedupes_matching_in_flight_refresh() {
        let mut loader: ClientConfigLoader<String> = ClientConfigLoader::new();
        assert!(loader.needs_load());
        let first = loader.start_refresh(Some(1), true, false).unwrap();
        assert_eq!(loader.load_state(), ConfigLoadState::Loading);
        assert!(loader.needs_load());
        assert_eq!(loader.start_refresh(Some(1), true, false), None);
        assert!(loader.start_refresh(Some(1), false, false).is_some());
        assert!(loader.start_refresh(Some(1), true, true).is_some());
        assert!(!loader.complete(first, Ok(Some("v".to_string()))));
        assert_eq!(loader.value(), None);
        assert_eq!(loader.load_state(), ConfigLoadState::Loading);
    }

    #[core::prelude::v1::test]
    fn latest_request_wins_and_settles_state() {
        let mut loader: ClientConfigLoader<i32> = ClientConfigLoader::new();
        let first = loader.start_refresh(None, true, false).unwrap();
        let second = loader.start_refresh(None, true, false);
        assert_eq!(second, None);
        let second = loader.start_refresh(Some(2), true, false).unwrap();
        assert!(!loader.complete(first, Ok(Some(1))));
        assert_eq!(loader.value(), None);
        assert!(loader.complete(second, Ok(Some(2))));
        assert_eq!(loader.value(), Some(&2));
        assert_eq!(loader.load_state(), ConfigLoadState::Settled);
        assert!(!loader.needs_load());
        let third = loader.start_refresh(None, true, false).unwrap();
        assert_eq!(loader.value(), None);
        assert!(loader.complete(third, Err(())));
        assert_eq!(loader.value(), None);
        assert_eq!(loader.load_state(), ConfigLoadState::Settled);
        loader.reset();
        assert_eq!(loader.load_state(), ConfigLoadState::Idle);
        assert!(loader.needs_load());
    }
}


pub fn create_client_config_loader<T>() -> ClientConfigLoader<T> {
    ClientConfigLoader::new()
}

pub fn createClientConfigLoader<T>() -> ClientConfigLoader<T> {
    create_client_config_loader()
}
