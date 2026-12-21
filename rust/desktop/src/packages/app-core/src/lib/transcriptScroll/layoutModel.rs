//! Port of packages/app-core/src/lib/transcriptScroll/layoutModel.ts.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use super::heights::HistoryHeights;

#[derive(Clone, Debug, PartialEq)]
pub enum RowRevision {
    Number(f64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowMeasurement {
    pub height: f64,
    pub width: i64,
    pub font_scale: String,
    pub rev: RowRevision,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowRecord {
    pub measured: Option<RowMeasurement>,
    pub estimate: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutRow {
    pub key: String,
    pub estimate: f64,
    pub kind: Option<String>,
    pub rev: Option<RowRevision>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutEnvironment {
    pub width: i64,
    pub font_scale: String,
}

#[derive(Clone, Debug, Default)]
pub struct RenderRangeOptions {
    pub overscan_px: Option<f64>,
    pub tail: Option<f64>,
    pub protected: BTreeSet<String>,
    pub render_all: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderedRow {
    pub index: usize,
    pub key: String,
    pub space_before: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderRange {
    pub rows: Vec<RenderedRow>,
    pub space_after: f64,
}

pub const ROW_CACHE_LIMIT: usize = 5000;
pub const MIN_ROW_HEIGHT: f64 = 1.0;

pub struct RowHeightCache {
    limit: usize,
    records: Vec<(String, RowRecord)>,
}

impl RowHeightCache {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            records: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn get(&mut self, key: &str) -> Option<RowRecord> {
        let index = self.records.iter().position(|(item, _)| item == key)?;
        let entry = self.records.remove(index);
        let record = entry.1.clone();
        self.records.push(entry);
        Some(record)
    }

    pub fn set(&mut self, key: &str, record: RowRecord) {
        if let Some(index) = self.records.iter().position(|(item, _)| item == key) {
            self.records.remove(index);
        }
        self.records.push((key.to_string(), record));
        while self.records.len() > self.limit {
            self.records.remove(0);
        }
    }

    pub fn delete(&mut self, key: &str) {
        if let Some(index) = self.records.iter().position(|(item, _)| item == key) {
            self.records.remove(index);
        }
    }

    pub fn clear(&mut self) {
        self.records.clear();
    }
}

impl Default for RowHeightCache {
    fn default() -> Self {
        Self::new(ROW_CACHE_LIMIT)
    }
}

thread_local! {
    static SHARED_ROW_HEIGHT_CACHE: Rc<RefCell<RowHeightCache>> =
        Rc::new(RefCell::new(RowHeightCache::new(ROW_CACHE_LIMIT)));
}

pub fn shared_row_height_cache() -> Rc<RefCell<RowHeightCache>> {
    SHARED_ROW_HEIGHT_CACHE.with(Rc::clone)
}

#[derive(Clone, Debug, Default)]
pub struct PartialLayoutEnvironment {
    pub width: Option<i64>,
    pub font_scale: Option<String>,
}

pub struct LayoutModelOptions {
    pub scope: String,
    pub cache: Option<Rc<RefCell<RowHeightCache>>>,
    pub environment: Option<PartialLayoutEnvironment>,
}

impl LayoutModelOptions {
    pub fn new(scope: impl Into<String>) -> Self {
        Self {
            scope: scope.into(),
            cache: None,
            environment: None,
        }
    }
}

#[derive(Clone)]
struct RowMeta {
    kind: String,
    rev: RowRevision,
}

#[derive(Clone, Copy)]
struct Learned {
    sum: f64,
    count: usize,
}

#[derive(Clone)]
struct Contribution {
    bucket: String,
    ratio: f64,
}

pub struct LayoutModel {
    scope_key: String,
    cache: Rc<RefCell<RowHeightCache>>,
    env: LayoutEnvironment,
    keys: Vec<String>,
    meta: Vec<RowMeta>,
    records: Vec<RowRecord>,
    positions: HashMap<String, usize>,
    heights: HistoryHeights,
    learned: HashMap<String, Learned>,
    contributions: HashMap<String, Contribution>,
    learned_dirty: bool,
}

impl LayoutModel {
    pub fn new(options: LayoutModelOptions) -> Self {
        let environment = options.environment.unwrap_or_default();
        Self {
            scope_key: options.scope,
            cache: options.cache.unwrap_or_else(shared_row_height_cache),
            env: LayoutEnvironment {
                width: environment.width.unwrap_or(0),
                font_scale: environment.font_scale.unwrap_or_else(|| "medium".to_string()),
            },
            keys: Vec::new(),
            meta: Vec::new(),
            records: Vec::new(),
            positions: HashMap::new(),
            heights: HistoryHeights::new(),
            learned: HashMap::new(),
            contributions: HashMap::new(),
            learned_dirty: false,
        }
    }

    pub fn with_default_options(scope: impl Into<String>) -> Self {
        Self::new(LayoutModelOptions::new(scope))
    }

    pub fn scope(&self) -> &str {
        &self.scope_key
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn environment(&self) -> &LayoutEnvironment {
        &self.env
    }

    pub fn set_scope(&mut self, scope: &str) {
        if scope == self.scope_key {
            return;
        }
        self.scope_key = scope.to_string();
        self.learned.clear();
        self.contributions.clear();
        self.learned_dirty = false;
        self.set_rows(&[]);
    }

    pub fn set_rows(&mut self, rows: &[LayoutRow]) {
        self.positions.clear();
        self.keys.clear();
        self.meta.clear();
        self.records.clear();
        for (index, row) in rows.iter().enumerate() {
            self.positions.insert(row.key.clone(), index);
            self.keys.push(row.key.clone());
            self.meta.push(RowMeta {
                kind: row.kind.clone().unwrap_or_else(|| "row".to_string()),
                rev: row.rev.clone().unwrap_or(RowRevision::Number(0.0)),
            });
            let cache_key = self.cache_key(&row.key);
            let mut record = self
                .cache
                .borrow_mut()
                .get(&cache_key)
                .unwrap_or(RowRecord {
                    measured: None,
                    estimate: row.estimate,
                });
            record.estimate = row.estimate;
            self.cache.borrow_mut().set(&cache_key, record.clone());
            self.records.push(record);
        }
        let stale: Vec<String> = self
            .contributions
            .keys()
            .filter(|key| !self.positions.contains_key(*key))
            .cloned()
            .collect();
        for key in stale {
            self.drop_contribution(&key);
        }
        self.learned_dirty = false;
        self.rebuild();
    }

    pub fn set_environment(&mut self, environment: PartialLayoutEnvironment) -> bool {
        let width = environment.width.unwrap_or(self.env.width);
        let font_scale = environment
            .font_scale
            .unwrap_or_else(|| self.env.font_scale.clone());
        if width == self.env.width && font_scale == self.env.font_scale {
            return false;
        }
        self.env = LayoutEnvironment { width, font_scale };
        self.learned_dirty = false;
        self.rebuild();
        true
    }

    pub fn measure(&mut self, key: &str, height: f64) -> bool {
        let index = self.positions.get(key).copied();
        let cache_key = self.cache_key(key);
        let (mut record, rev) = match index {
            Some(index) => {
                let record = self.records[index].clone();
                let rev = self.meta[index].rev.clone();
                (record, rev)
            }
            None => {
                let record = self
                    .cache
                    .borrow_mut()
                    .get(&cache_key)
                    .unwrap_or(RowRecord {
                        measured: None,
                        estimate: height,
                    });
                let rev = record
                    .measured
                    .as_ref()
                    .map(|measured| measured.rev.clone())
                    .unwrap_or(RowRevision::Number(0.0));
                (record, rev)
            }
        };
        record.measured = Some(RowMeasurement {
            height,
            width: self.env.width,
            font_scale: self.env.font_scale.clone(),
            rev,
        });
        let Some(index) = index else {
            self.cache.borrow_mut().set(&cache_key, record);
            return false;
        };
        let previous = self.heights.get(index);
        let kind = self.meta[index].kind.clone();
        self.records[index] = record.clone();
        self.learn(key, &kind, &record);
        if previous == height {
            return false;
        }
        self.heights.set(index, height);
        true
    }

    pub fn refresh_estimates(&mut self) -> bool {
        if !self.learned_dirty {
            return false;
        }
        self.learned_dirty = false;
        let mut changed = false;
        for index in 0..self.keys.len() {
            let height = self.effective(index);
            if height != self.heights.get(index) {
                self.heights.set(index, height);
                changed = true;
            }
        }
        changed
    }

    pub fn record(&mut self, key: &str) -> Option<RowRecord> {
        if let Some(index) = self.positions.get(key).copied() {
            return Some(self.records[index].clone());
        }
        let cache_key = self.cache_key(key);
        self.cache.borrow_mut().get(&cache_key)
    }

    pub fn is_measured(&self, key: &str) -> bool {
        let Some(index) = self.positions.get(key).copied() else {
            return false;
        };
        match self.records[index].measured.as_ref() {
            Some(measured) => self.fresh(measured, &self.meta[index].rev),
            None => false,
        }
    }

    pub fn index_of(&self, key: &str) -> Option<usize> {
        self.positions.get(key).copied()
    }

    pub fn key_at(&self, index: usize) -> Option<&str> {
        self.keys.get(index).map(String::as_str)
    }

    pub fn height(&self, index: usize) -> f64 {
        self.heights.get(index)
    }

    pub fn top(&self, index: usize) -> f64 {
        self.heights
            .top(index.min(self.keys.len()))
    }

    pub fn index_at(&self, offset: f64) -> usize {
        self.heights.at(offset)
    }

    pub fn total(&self) -> f64 {
        self.heights.top(self.keys.len())
    }

    pub fn range(
        &self,
        view_top: f64,
        view_bottom: f64,
        options: &RenderRangeOptions,
    ) -> RenderRange {
        let n = self.keys.len();
        if n == 0 {
            return RenderRange {
                rows: Vec::new(),
                space_after: 0.0,
            };
        }
        let mut chosen: BTreeSet<usize> = BTreeSet::new();
        if options.render_all {
            for index in 0..n {
                chosen.insert(index);
            }
        } else {
            let overscan = options.overscan_px.unwrap_or(0.0).max(0.0);
            let total = self.total();
            let from = view_top - overscan;
            let to = view_bottom + overscan;
            if to >= 0.0 && from <= total {
                let first = self.index_at(from.max(0.0));
                let last = self.index_at(to.min(total).max(0.0));
                for index in first..=last {
                    chosen.insert(index);
                }
            }
            let tail = options.tail.unwrap_or(0.0).max(0.0) as usize;
            for index in n.saturating_sub(tail)..n {
                chosen.insert(index);
            }
            for key in &options.protected {
                if let Some(index) = self.positions.get(key) {
                    chosen.insert(*index);
                }
            }
        }
        let mut rows = Vec::new();
        let mut end = 0usize;
        for index in chosen {
            rows.push(RenderedRow {
                index,
                key: self.keys[index].clone(),
                space_before: self.top(index) - self.top(end),
            });
            end = index + 1;
        }
        RenderRange {
            rows,
            space_after: self.total() - self.top(end),
        }
    }

    fn cache_key(&self, key: &str) -> String {
        format!("{}:{key}", self.scope_key)
    }

    fn bucket(&self, kind: &str) -> String {
        format!("{kind}\u{0000}{}\u{0000}{}", self.env.width, self.env.font_scale)
    }

    fn fresh(&self, measured: &RowMeasurement, rev: &RowRevision) -> bool {
        measured.width == self.env.width
            && measured.font_scale == self.env.font_scale
            && &measured.rev == rev
    }

    fn effective(&self, index: usize) -> f64 {
        let record = &self.records[index];
        if let Some(measured) = record.measured.as_ref() {
            return measured.height;
        }
        let learned = self.learned.get(&self.bucket(&self.meta[index].kind));
        let base = MIN_ROW_HEIGHT.max(record.estimate);
        if let Some(learned) = learned {
            if learned.count > 0 {
                return MIN_ROW_HEIGHT
                    .max(base * (learned.sum / learned.count as f64));
            }
        }
        base
    }

    fn learn(&mut self, key: &str, kind: &str, record: &RowRecord) {
        if !(record.estimate > 0.0) {
            return;
        }
        let Some(measured) = record.measured.as_ref() else {
            return;
        };
        let bucket = self.bucket(kind);
        let ratio = measured.height / record.estimate;
        let previous_bucket = self.contributions.get(key).map(|item| item.bucket.as_str());
        if previous_bucket != Some(bucket.as_str()) {
            self.learned_dirty = true;
        }
        self.drop_contribution(key);
        let learned = self.learned.entry(bucket.clone()).or_insert(Learned {
            sum: 0.0,
            count: 0,
        });
        learned.sum += ratio;
        learned.count += 1;
        self.contributions.insert(
            key.to_string(),
            Contribution { bucket, ratio },
        );
    }

    fn drop_contribution(&mut self, key: &str) {
        let Some(previous) = self.contributions.remove(key) else {
            return;
        };
        let Some(learned) = self.learned.get_mut(&previous.bucket) else {
            return;
        };
        learned.sum -= previous.ratio;
        if learned.count > 0 {
            learned.count -= 1;
        }
        if learned.count == 0 {
            self.learned.remove(&previous.bucket);
        }
    }

    fn rebuild(&mut self) {
        let heights: Vec<f64> = (0..self.keys.len())
            .map(|index| self.effective(index))
            .collect();
        self.heights.reset(&heights);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeSet;
    use std::rc::Rc;

    use super::*;

    fn row(key: &str, estimate: f64, kind: &str) -> LayoutRow {
        LayoutRow {
            key: key.to_string(),
            estimate,
            kind: Some(kind.to_string()),
            rev: Some(RowRevision::Number(1.0)),
        }
    }

    fn model() -> LayoutModel {
        let cache = Rc::new(RefCell::new(RowHeightCache::new(2)));
        let mut options = LayoutModelOptions::new("s1");
        options.cache = Some(cache);
        LayoutModel::new(options)
    }

    #[core::prelude::v1::test]
    fn cache_is_lru_and_evicts_oldest() {
        let mut cache = RowHeightCache::new(2);
        let record = |estimate: f64| RowRecord { measured: None, estimate };
        cache.set("a", record(1.0));
        cache.set("b", record(2.0));
        assert!(cache.get("a").is_some());
        assert_eq!(cache.len(), 2);
        cache.set("c", record(3.0));
        assert_eq!(cache.len(), 2);
        assert!(cache.get("b").is_none());
        assert_eq!(cache.get("a").unwrap().estimate, 1.0);
        cache.delete("a");
        assert_eq!(cache.len(), 1);
        cache.clear();
        assert!(cache.is_empty());
    }

    #[core::prelude::v1::test]
    fn builds_layout_measures_and_reuses_cache() {
        let mut layout = model();
        layout.set_rows(&[
            row("a", 10.0, "text"),
            row("b", 20.0, "text"),
            row("c", 8.0, "text"),
        ]);
        assert_eq!(layout.len(), 3);
        assert_eq!(layout.total(), 38.0);
        assert_eq!(layout.key_at(1), Some("b"));
        assert_eq!(layout.index_of("a"), Some(0));
        assert!(layout.measure("a", 40.0));
        assert_eq!(layout.height(0), 40.0);
        assert!(layout.is_measured("a"));
        assert!(!layout.measure("a", 40.0));
        layout.measure("b", 10.0);
        // learned ratio = (40/10 + 10/20) / 2 = 2.25
        assert!(layout.refresh_estimates());
        assert!(!layout.refresh_estimates());
        assert_eq!(layout.height(2), 18.0);
        assert_eq!(layout.total(), 68.0);
        let mut fresh = model();
        fresh.set_rows(&[row("c", 8.0, "text")]);
        assert!(!fresh.measure("missing", 10.0));
        assert_eq!(fresh.record("missing").unwrap().estimate, 10.0);
        assert!(fresh.record("missing").unwrap().measured.is_some());
    }

    #[core::prelude::v1::test]
    fn recomputes_on_environment_and_scope_changes() {
        let mut layout = model();
        layout.set_rows(&[row("a", 10.0, "text")]);
        assert!(layout.measure("a", 20.0));
        assert!(!layout.set_environment(PartialLayoutEnvironment {
            width: None,
            font_scale: None,
        }));
        assert!(layout.set_environment(PartialLayoutEnvironment {
            width: Some(100),
            font_scale: Some("large".to_string()),
        }));
        assert!(!layout.is_measured("a"));
        assert_eq!(layout.environment().width, 100);
        layout.set_scope("s2");
        assert_eq!(layout.scope(), "s2");
        assert_eq!(layout.len(), 0);
        assert_eq!(layout.total(), 0.0);
    }

    #[core::prelude::v1::test]
    fn renders_ranges_with_overscan_tail_and_protection() {
        let mut layout = model();
        let rows: Vec<LayoutRow> = (0..5)
            .map(|index| row(&format!("k{index}"), 10.0, "row"))
            .collect();
        layout.set_rows(&rows);
        let mut options = RenderRangeOptions::default();
        options.overscan_px = Some(5.0);
        options.tail = Some(1.0);
        options.protected.insert("k0".to_string());
        let range = layout.range(15.0, 15.0, &options);
        let keys: Vec<&str> = range.rows.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(keys, vec!["k0", "k1", "k2", "k4"]);
        assert_eq!(range.rows[0].space_before, 0.0);
        assert_eq!(range.rows[1].space_before, 0.0);
        assert_eq!(range.rows[2].space_before, 0.0);
        assert_eq!(range.rows[3].space_before, 10.0);
        assert_eq!(range.space_after, 0.0);
        let mut all = RenderRangeOptions::default();
        all.render_all = true;
        assert_eq!(layout.range(0.0, 0.0, &all).rows.len(), 5);
        let mut protected = RenderRangeOptions::default();
        protected.protected = BTreeSet::from(["k3".to_string()]);
        let empty = layout.range(-1000.0, -900.0, &protected);
        assert_eq!(empty.rows.len(), 1);
        assert_eq!(empty.rows[0].key, "k3");
        assert_eq!(empty.rows[0].space_before, 30.0);
        assert_eq!(empty.space_after, 10.0);
    }
}