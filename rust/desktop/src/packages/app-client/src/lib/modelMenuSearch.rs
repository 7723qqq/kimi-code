//! Port of packages/app-client/src/lib/modelMenuSearch.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchableModel {
    pub id: String,
    pub model: String,
    pub display_name: Option<String>,
    pub provider: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelSearchTextRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSearchResult {
    pub model: SearchableModel,
    pub model_name: String,
    pub provider_name: String,
    pub model_ranges: Vec<ModelSearchTextRange>,
    pub provider_ranges: Vec<ModelSearchTextRange>,
    pub matched_provider: bool,
}

fn find_ranges(text: &str, query: &str) -> Vec<ModelSearchTextRange> {
    if query.is_empty() {
        return Vec::new();
    }
    let lower: Vec<u16> = text.to_lowercase().encode_utf16().collect();
    let needle: Vec<u16> = query.encode_utf16().collect();
    if needle.is_empty() || needle.len() > lower.len() {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut from = 0usize;
    while from < lower.len() {
        let Some(index) = (from..=lower.len() - needle.len())
            .find(|start| lower[*start..*start + needle.len()] == needle[..])
        else {
            break;
        };
        let end = index + needle.len();
        ranges.push(ModelSearchTextRange { start: index, end });
        from = end;
    }
    ranges
}

fn relevance_score(result: &ModelSearchResult) -> i32 {
    if result.model_ranges.first().is_some_and(|r| r.start == 0) {
        3
    } else if !result.model_ranges.is_empty() {
        2
    } else if !result.provider_ranges.is_empty() {
        1
    } else {
        0
    }
}

pub fn search_models_for_menu<F: Fn(&str) -> String>(
    models: &[SearchableModel],
    query: &str,
    provider_label: F,
) -> Vec<ModelSearchResult> {
    let normalized = query.trim().to_lowercase();
    if normalized.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();
    for model in models {
        let model_name = model.display_name.clone().unwrap_or_else(|| model.model.clone());
        let provider_name = provider_label(&model.provider);
        let model_ranges = find_ranges(&model_name, &normalized);
        let provider_ranges = find_ranges(&provider_name, &normalized);
        let matches_raw_id = model_ranges.is_empty()
            && provider_ranges.is_empty()
            && model.id.to_lowercase().contains(&normalized);
        if model_ranges.is_empty() && provider_ranges.is_empty() && !matches_raw_id {
            continue;
        }
        results.push(ModelSearchResult {
            model: model.clone(),
            model_name,
            provider_name,
            matched_provider: !provider_ranges.is_empty(),
            model_ranges,
            provider_ranges,
        });
    }
    results.sort_by(|a, b| relevance_score(b).cmp(&relevance_score(a)));
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, name: Option<&str>, provider: &str) -> SearchableModel {
        SearchableModel {
            id: id.to_string(),
            model: id.to_string(),
            display_name: name.map(str::to_string),
            provider: provider.to_string(),
        }
    }

    #[core::prelude::v1::test]
    fn ranks_model_prefix_before_substring_and_provider() {
        let models = vec![
            model("kimi-k2", None, "moonshot"),
            model("kimi-pro", Some("Kimi Pro"), "moonshot"),
            model("other", Some("Other Kimi"), "moonshot"),
            model("kimi", Some("Kimi"), "kimi-code"),
        ];
        let results = search_models_for_menu(&models, "  KIMI ", |p| {
            if p == "kimi-code" { "Kimi Code".to_string() } else { p.to_string() }
        });
        assert_eq!(results.len(), 4);
        assert_eq!(results[0].model.id, "kimi-k2");
        assert_eq!(results[0].model_ranges, vec![ModelSearchTextRange { start: 0, end: 4 }]);
        assert_eq!(results[1].model.id, "kimi-pro");
        assert!(results.iter().any(|r| r.matched_provider));
        assert!(search_models_for_menu(&models, "   ", |p| p.to_string()).is_empty());
    }

    #[core::prelude::v1::test]
    fn search_ranges_use_utf16_offsets() {
        let models = vec![model("emoji", Some("😀Kimi"), "p")];
        let results = search_models_for_menu(&models, "kimi", |p| p.to_string());
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].model_ranges, vec![ModelSearchTextRange { start: 2, end: 6 }]);
    }
}