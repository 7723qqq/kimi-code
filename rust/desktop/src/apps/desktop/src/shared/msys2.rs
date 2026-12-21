//! Port of apps/desktop/src/shared/msys2.ts.

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Msys2Status {
    pub should_prompt: bool,
    pub installed: bool,
    pub bash_path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msys2InstallError {
    WingetNotFound,
    WingetFailed,
    BashNotFound,
}

impl Msys2InstallError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WingetNotFound => "winget-not-found",
            Self::WingetFailed => "winget-failed",
            Self::BashNotFound => "bash-not-found",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Msys2InstallResult {
    pub ok: bool,
    pub bash_path: Option<String>,
    pub error: Option<Msys2InstallError>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn exposes_msys2_contract_values() {
        assert_eq!(Msys2InstallError::WingetNotFound.as_str(), "winget-not-found");
        assert_eq!(Msys2InstallError::WingetFailed.as_str(), "winget-failed");
        assert_eq!(Msys2InstallError::BashNotFound.as_str(), "bash-not-found");
        assert_eq!(Msys2Status::default(), Msys2Status { should_prompt: false, installed: false, bash_path: None });
        assert!(!Msys2InstallResult::default().ok);
    }
}