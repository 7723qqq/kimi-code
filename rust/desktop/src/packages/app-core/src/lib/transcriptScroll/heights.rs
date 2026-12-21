#[derive(Debug, Clone, Default, PartialEq)]
pub struct HistoryHeights {
    tree: Vec<f64>,
    sizes: Vec<f64>,
}

impl HistoryHeights {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self, sizes: &[f64]) {
        self.sizes = sizes.to_vec();
        self.tree = std::iter::once(0.0).chain(sizes.iter().copied()).collect();
        for i in 1..self.tree.len() {
            let parent = i + (i & i.wrapping_neg());
            if parent < self.tree.len() {
                self.tree[parent] += self.tree[i];
            }
        }
    }

    pub fn len(&self) -> usize {
        self.sizes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sizes.is_empty()
    }

    pub fn get(&self, index: usize) -> f64 {
        self.sizes.get(index).copied().unwrap_or(0.0)
    }

    pub fn set(&mut self, index: usize, size: f64) {
        let delta = size - self.get(index);
        if index < self.sizes.len() {
            self.sizes[index] = size;
        }
        let mut i = index + 1;
        while i < self.tree.len() {
            self.tree[i] += delta;
            i += i & i.wrapping_neg();
        }
    }

    pub fn top(&self, index: usize) -> f64 {
        let mut value = 0.0;
        let mut i = index;
        while i > 0 {
            value += self.tree.get(i).copied().unwrap_or(0.0);
            i -= i & i.wrapping_neg();
        }
        value
    }

    pub fn at(&self, offset: f64) -> usize {
        let mut index = 0usize;
        let mut total = 0.0;
        let n = self.sizes.len();
        let mut bit = if n == 0 { 1usize } else { 1usize << (usize::BITS - 1 - n.leading_zeros()) };
        while bit > 0 {
            let next = index + bit;
            if next < self.tree.len() && total + self.tree[next] <= offset {
                index = next;
                total += self.tree[next];
            }
            bit >>= 1;
        }
        index.min(n.saturating_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::HistoryHeights;

    #[core::prelude::v1::test]
    fn maintains_prefix_sums_and_binary_search() {
        let mut heights = HistoryHeights::new();
        heights.reset(&[10.0, 20.0, 30.0, 40.0]);
        assert_eq!(heights.len(), 4);
        assert_eq!(heights.get(2), 30.0);
        assert_eq!(heights.get(9), 0.0);
        assert_eq!(heights.top(0), 0.0);
        assert_eq!(heights.top(2), 30.0);
        assert_eq!(heights.top(4), 100.0);
        assert_eq!(heights.at(0.0), 0);
        assert_eq!(heights.at(10.0), 1);
        assert_eq!(heights.at(29.0), 1);
        assert_eq!(heights.at(30.0), 2);
        assert_eq!(heights.at(1000.0), 3);
        heights.set(1, 25.0);
        assert_eq!(heights.top(4), 105.0);
        assert_eq!(heights.get(1), 25.0);
    }

    #[core::prelude::v1::test]
    fn empty_history_clamps_to_zero() {
        let heights = HistoryHeights::new();
        assert_eq!(heights.at(0.0), 0);
        assert_eq!(heights.top(3), 0.0);
    }
}