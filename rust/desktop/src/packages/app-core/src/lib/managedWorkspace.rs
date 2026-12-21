pub fn managed_workspace_display_name<'a>(
    kind: &str,
    name: &'a str,
    translate: impl Fn(&str) -> String,
) -> String {
    if kind == "business" && name.trim().is_empty() {
        return translate("account.unnamedWorkspace");
    }
    name.to_string()
}

#[cfg(test)]
mod tests {
    use super::managed_workspace_display_name;

    #[core::prelude::v1::test]
    fn substitutes_unnamed_business_workspace() {
        let t = |key: &str| format!("[{key}]");
        assert_eq!(managed_workspace_display_name("business", "   ", t), "[account.unnamedWorkspace]");
        assert_eq!(managed_workspace_display_name("business", "Acme", t), "Acme");
        assert_eq!(managed_workspace_display_name("personal", " ", t), " ");
    }
}