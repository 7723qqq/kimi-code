pub fn softmax_scaled(logits: &[f32], temperature: f32) -> Vec<f32> {
    if logits.is_empty() {
        return Vec::new();
    }
    let denom = temperature.max(1e-4);
    let scaled: Vec<f32> = logits.iter().map(|v| *v / denom).collect();
    let max_val = scaled.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = scaled.iter().map(|v| (*v - max_val).exp()).collect();
    let sum: f32 = exps.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        let u = 1.0 / (logits.len() as f32);
        return vec![u; logits.len()];
    }
    exps.into_iter().map(|v| v / sum).collect()
}

pub fn ece_10bin(confidences: &[f32], corrects: &[bool]) -> f32 {
    let n = confidences.len();
    if n == 0 || n != corrects.len() {
        return 0.0;
    }
    let mut ece = 0.0f32;
    for b in 0..10 {
        let lo = (b as f32) / 10.0;
        let hi = ((b + 1) as f32) / 10.0;
        let mut count = 0usize;
        let mut acc_sum = 0.0f32;
        let mut conf_sum = 0.0f32;
        for (c, ok) in confidences.iter().zip(corrects.iter()) {
            let in_bin = (*c >= lo && *c < hi) || (b == 9 && (*c - 1.0).abs() < 1e-6);
            if in_bin {
                count += 1;
                if *ok {
                    acc_sum += 1.0;
                }
                conf_sum += *c;
            }
        }
        if count > 0 {
            let acc = acc_sum / (count as f32);
            let conf = conf_sum / (count as f32);
            ece += ((count as f32) / (n as f32)) * (acc - conf).abs();
        }
    }
    ece
}

pub fn fit_temperature(logits_list: &[Vec<f32>], targets: &[usize]) -> f32 {
    if logits_list.is_empty() || logits_list.len() != targets.len() {
        return 1.0;
    }
    let mut best_t = 1.0f32;
    let mut best_nll = f32::INFINITY;
    for step in 10..=600 {
        if step % 5 != 0 {
            continue;
        }
        let t = (step as f32) / 100.0;
        let mut nll = 0.0f32;
        for (lg, target) in logits_list.iter().zip(targets.iter()) {
            let probs = softmax_scaled(lg, t);
            let p = probs.get(*target).copied().unwrap_or(1e-12).max(1e-12);
            nll -= p.ln();
        }
        if nll < best_nll {
            best_nll = nll;
            best_t = t;
        }
    }
    best_t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softmax_sums_to_one_and_softens_with_temperature() {
        let sharp = softmax_scaled(&[0.0, 4.0], 1.0);
        let soft = softmax_scaled(&[0.0, 4.0], 4.0);
        assert!((sharp[0] + sharp[1] - 1.0).abs() < 1e-5);
        assert!((soft[0] + soft[1] - 1.0).abs() < 1e-5);
        assert!(soft[1] < sharp[1]);
    }

    #[test]
    fn ece_zero_for_perfect_calibration() {
        let ece = ece_10bin(&[1.0, 1.0], &[true, true]);
        assert!(ece.abs() < 1e-6);
    }

    #[test]
    fn temperature_fit_increases_for_overconfident_errors() {
        let logits = vec![
            vec![0.0, 6.0],
            vec![0.0, 6.0],
            vec![6.0, 0.0],
        ];
        let targets = vec![1, 0, 0];
        let t = fit_temperature(&logits, &targets);
        assert!(t > 1.5, "expected T > 1.5, got {t}");
    }
}
