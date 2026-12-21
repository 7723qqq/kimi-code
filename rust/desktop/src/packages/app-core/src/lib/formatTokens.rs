// Port of packages/app-core/src/lib/formatTokens.ts.

pub fn formatTokens(n: i64) -> String {
    if n >= 1024 * 1024 {
        return format!("{}M", trimDecimal(n as f64 / (1024.0 * 1024.0)));
    }
    if n >= 1024 {
        let k = n as f64 / 1024.0;
        return if k >= 100.0 {
            format!("{}k", k.round() as i64)
        } else {
            format!("{}k", trimDecimal(k))
        };
    }
    n.to_string()
}

pub fn formatTokenEstimate(n: i64) -> String {
    format!("~{}", formatTokens(n))
}

pub fn formatTokenShare(tokens: i64, total: i64) -> String {
    let pct = if total > 0 {
        (tokens as f64 / total as f64) * 100.0
    } else {
        0.0
    };
    if pct > 0.0 && pct < 0.1 {
        "<0.1%".to_string()
    } else {
        format!("{}%", toFixed(pct, 1))
    }
}

pub fn trimDecimal(v: f64) -> String {
    let s = toFixed(v, 1);
    match s.strip_suffix(".0") {
        Some(cut) => cut.to_string(),
        None => s,
    }
}

// Number.prototype.toFixed: the spec picks the larger n on a tie, so the
// rounding is floor(x + 0.5) in scaled units for either sign.
pub fn toFixed(v: f64, digits: usize) -> String {
    let factor = 10f64.powi(digits as i32);
    let rounded = (v * factor + 0.5).floor() / factor;
    format!("{rounded:.digits$}")
}

pub fn format_token_estimate(n: i64) -> String {
    fn trim_decimal(v: f64) -> String {
        let s = format!("{v:.1}");
        s.strip_suffix(".0").unwrap_or(&s).to_string()
    }
    let n = n.max(0);
    if n >= 1024 * 1024 {
        format!("~{}M", trim_decimal(n as f64 / (1024.0 * 1024.0)))
    } else if n >= 1024 {
        let k = n as f64 / 1024.0;
        if k >= 100.0 {
            format!("~{}k", k.round() as i64)
        } else {
            format!("~{}k", trim_decimal(k))
        }
    } else {
        format!("~{n}")
    }
}

pub fn format_tokens(n: u64) -> String {
    format_tokens_cache(n as i64)
}

pub fn format_tokens_cache(n: i64) -> String {
    let trim = |v: f64| -> String {
        let s = format!("{v:.1}");
        s.strip_suffix(".0").map(|x| x.to_string()).unwrap_or(s)
    };
    if n >= 1024 * 1024 {
        format!("{}M", trim(n as f64 / (1024.0 * 1024.0)))
    } else if n >= 1024 {
        let k = n as f64 / 1024.0;
        if k >= 100.0 {
            format!("{}k", k.round() as i64)
        } else {
            format!("{}k", trim(k))
        }
    } else {
        n.to_string()
    }
}

pub fn format_tokens_count(n: i64) -> String {
    fn trim_decimal(v: f64) -> String {
        let s = format!("{v:.1}");
        s.strip_suffix(".0").unwrap_or(&s).to_string()
    }
    let n = n.max(0);
    if n >= 1024 * 1024 {
        format!("{}M", trim_decimal(n as f64 / (1024.0 * 1024.0)))
    } else if n >= 1024 {
        let k = n as f64 / 1024.0;
        if k >= 100.0 {
            format!("{}k", k.round() as i64)
        } else {
            format!("{}k", trim_decimal(k))
        }
    } else {
        n.to_string()
    }
}
