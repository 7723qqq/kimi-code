pub const BOOT_STAGES: [&str; 5] = ["auth", "server", "config", "sessions", "session"];

pub fn is_boot_stage(value: &str) -> bool {
    BOOT_STAGES.contains(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn lists_boot_stages_in_order() {
        assert_eq!(BOOT_STAGES, ["auth", "server", "config", "sessions", "session"]);
        assert!(is_boot_stage("sessions"));
        assert!(!is_boot_stage("ready"));
    }
}