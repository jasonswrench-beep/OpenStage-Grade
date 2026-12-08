// SPDX-License-Identifier: Apache-2.0
//! Rubric arithmetic. Every score is kept in thousandths of a point (milli-points) as a whole number, so sums are exact and match hand
//! arithmetic. A criterion with lettered sub-rows scores as the sum of its sub-rows. A rubric scores in points (the sum of the criteria) or,
//! when it uses percentage weights, as a percentage: each criterion adds (score / max) x weight, summed exactly as fractions and rounded once,
//! at the end, half up, to the assignment's rounding rule.

use serde::{Deserialize, Serialize};

/// A score or a maximum, in thousandths of a point.
pub type Milli = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rounding {
    /// Keep the exact total (to the thousandth).
    None,
    /// Round half up to one decimal place.
    Tenth,
    /// Round half up to a whole number.
    Whole,
}

impl Rounding {
    pub fn parse(s: &str) -> Rounding {
        match s {
            "tenth" => Rounding::Tenth,
            "whole" => Rounding::Whole,
            _ => Rounding::None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Rounding::None => "none",
            Rounding::Tenth => "tenth",
            Rounding::Whole => "whole",
        }
    }
    fn step(self) -> i128 {
        match self {
            Rounding::None => 1,
            Rounding::Tenth => 100,
            Rounding::Whole => 1000,
        }
    }
}

/// One scored row: a criterion without sub-rows, or one lettered sub-row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RowInput {
    pub max: Milli,
    pub score: Option<Milli>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriterionInput {
    pub max: Milli,
    /// Percentage weight in thousandths of a percent (25% = 25000); used only when the rubric uses weights.
    pub weight: Option<Milli>,
    /// The criterion's own score, used when it has no sub-rows.
    pub score: Option<Milli>,
    pub subrows: Vec<RowInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CriterionResult {
    /// Sum of the sub-rows, or the criterion's own score. None when nothing is scored yet.
    pub score: Option<Milli>,
    pub complete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Total {
    pub criteria: Vec<CriterionResult>,
    /// Points earned (points mode) or percentage in thousandths of a percent (weighted mode), after rounding.
    pub value: Milli,
    /// Points possible (points mode) or 100000 (weighted mode).
    pub possible: Milli,
    pub weighted: bool,
    /// Every row has a score.
    pub complete: bool,
}

pub fn criterion_score(c: &CriterionInput) -> CriterionResult {
    if c.subrows.is_empty() {
        return CriterionResult { score: c.score, complete: c.score.is_some() };
    }
    let scored: Vec<Milli> = c.subrows.iter().filter_map(|r| r.score).collect();
    CriterionResult {
        score: if scored.is_empty() { None } else { Some(scored.iter().sum()) },
        complete: scored.len() == c.subrows.len(),
    }
}

/// The maximum of a criterion: its own maximum, or when that is zero and it has sub-rows, the sum of theirs.
pub fn criterion_max(c: &CriterionInput) -> Milli {
    if c.max == 0 && !c.subrows.is_empty() {
        c.subrows.iter().map(|r| r.max).sum()
    } else {
        c.max
    }
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Rounds num/den (den > 0) half up (away from zero for halves) to a multiple of `step`.
fn round_div(num: i128, den: i128, step: i128) -> i128 {
    let d = den * step;
    let q = num.div_euclid(d);
    let r = num.rem_euclid(d);
    let up = if num >= 0 { 2 * r >= d } else { 2 * r > d };
    (q + i128::from(up)) * step
}

pub fn total(criteria: &[CriterionInput], weighted: bool, rounding: Rounding) -> Total {
    let results: Vec<CriterionResult> = criteria.iter().map(criterion_score).collect();
    let complete = results.iter().all(|r| r.complete);
    if !weighted {
        let sum: i128 = results.iter().filter_map(|r| r.score).map(i128::from).sum();
        let possible: Milli = criteria.iter().map(criterion_max).sum();
        return Total { criteria: results, value: round_div(sum, 1, rounding.step()) as Milli, possible, weighted, complete };
    }
    // Exact sum of fractions score*weight/max, in thousandths of a percent.
    let (mut num, mut den): (i128, i128) = (0, 1);
    for (c, r) in criteria.iter().zip(&results) {
        let max = i128::from(criterion_max(c));
        let (Some(score), Some(weight)) = (r.score, c.weight) else { continue };
        if max == 0 {
            continue;
        }
        let (tn, td) = (i128::from(score) * i128::from(weight), max);
        num = num * td + tn * den;
        den *= td;
        let g = gcd(num, den).max(1);
        num /= g;
        den /= g;
    }
    Total { criteria: results, value: round_div(num, den, rounding.step()) as Milli, possible: 100_000, weighted, complete }
}

/// Reads "12", "12.5", "-0.25" or "12,5" into milli-points. At most three decimals.
pub fn parse_milli(s: &str) -> Option<Milli> {
    let s = s.trim().replace(',', ".");
    if s.is_empty() {
        return None;
    }
    let (neg, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.as_str()),
    };
    let (whole, frac) = body.split_once('.').unwrap_or((body, ""));
    if (whole.is_empty() && frac.is_empty()) || frac.len() > 3 || !whole.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let w: i64 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    let f: i64 = format!("{frac:0<3}").parse().ok()?;
    let v = w.checked_mul(1000)?.checked_add(f)?;
    Some(if neg { -v } else { v })
}

/// Shortest exact text for milli-points: 12500 -> "12.5", 12000 -> "12", 12345 -> "12.345".
pub fn format_milli(v: Milli) -> String {
    let neg = v < 0;
    let a = v.unsigned_abs();
    let mut s = format!("{}", a / 1000);
    let frac = a % 1000;
    if frac != 0 {
        let f = format!("{frac:03}");
        s.push('.');
        s.push_str(f.trim_end_matches('0'));
    }
    if neg {
        format!("-{s}")
    } else {
        s
    }
}

/// Fixed decimals for display, rounding half up: (12345, 2) -> "12.35".
pub fn format_fixed(v: Milli, decimals: u32) -> String {
    let decimals = decimals.min(3);
    let step = 10i128.pow(3 - decimals);
    let r = round_div(i128::from(v), 1, step) as i64;
    let neg = r < 0;
    let a = r.unsigned_abs();
    let whole = a / 1000;
    let mut s = whole.to_string();
    if decimals > 0 {
        let frac = (a % 1000) / 10u64.pow(3 - decimals);
        s.push('.');
        s.push_str(&format!("{frac:0width$}", width = decimals as usize));
    }
    if neg {
        format!("-{s}")
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(max: &str, score: Option<&str>) -> CriterionInput {
        CriterionInput { max: parse_milli(max).unwrap(), weight: None, score: score.map(|s| parse_milli(s).unwrap()), subrows: vec![] }
    }
    fn sub(max: &str, rows: &[(&str, Option<&str>)]) -> CriterionInput {
        CriterionInput {
            max: parse_milli(max).unwrap(),
            weight: None,
            score: None,
            subrows: rows.iter().map(|(m, s)| RowInput { max: parse_milli(m).unwrap(), score: s.map(|s| parse_milli(s).unwrap()) }).collect(),
        }
    }

    #[test]
    fn parses_and_formats() {
        assert_eq!(parse_milli("12.5"), Some(12500));
        assert_eq!(parse_milli("0.125"), Some(125));
        assert_eq!(parse_milli(".5"), Some(500));
        assert_eq!(parse_milli("3,25"), Some(3250));
        assert_eq!(parse_milli("-1"), Some(-1000));
        assert_eq!(parse_milli("1.2345"), None);
        assert_eq!(parse_milli("abc"), None);
        assert_eq!(parse_milli(""), None);
        assert_eq!(format_milli(12500), "12.5");
        assert_eq!(format_milli(12000), "12");
        assert_eq!(format_milli(125), "0.125");
        assert_eq!(format_milli(-1500), "-1.5");
        assert_eq!(format_fixed(12345, 2), "12.35");
        assert_eq!(format_fixed(12344, 2), "12.34");
        assert_eq!(format_fixed(12000, 2), "12.00");
        assert_eq!(format_fixed(12500, 0), "13");
        assert_eq!(format_fixed(5, 2), "0.01");
    }

    #[test]
    fn points_total_matches_hand_arithmetic() {
        // 8.5 + 7 + 9.25 = 24.75 of 30
        let t = total(&[c("10", Some("8.5")), c("10", Some("7")), c("10", Some("9.25"))], false, Rounding::None);
        assert_eq!((t.value, t.possible, t.complete), (24750, 30000, true));
        assert_eq!(total(&[c("10", Some("8.5")), c("10", Some("7")), c("10", Some("9.25"))], false, Rounding::Whole).value, 25000);
        assert_eq!(total(&[c("10", Some("8.5")), c("10", Some("7")), c("10", Some("9.25"))], false, Rounding::Tenth).value, 24800);
    }

    #[test]
    fn decimal_tenths_sum_exactly() {
        // The classic float trap: 0.1 + 0.2 must be exactly 0.3.
        let t = total(&[c("1", Some("0.1")), c("1", Some("0.2"))], false, Rounding::None);
        assert_eq!(t.value, 300);
    }

    #[test]
    fn subrows_roll_up() {
        // Criterion 1: A 4/5, B 3.5/5 = 7.5 of 10. Criterion 2: 12 of 15. Total 19.5 of 25.
        let t = total(&[sub("10", &[("5", Some("4")), ("5", Some("3.5"))]), c("15", Some("12"))], false, Rounding::None);
        assert_eq!(t.criteria[0], CriterionResult { score: Some(7500), complete: true });
        assert_eq!((t.value, t.possible), (19500, 25000));
    }

    #[test]
    fn subrow_max_defaults_to_sum() {
        let t = total(&[sub("0", &[("5", Some("5")), ("3", Some("2"))])], false, Rounding::None);
        assert_eq!((t.value, t.possible), (7000, 8000));
    }

    #[test]
    fn partial_scoring_is_incomplete() {
        let t = total(&[sub("10", &[("5", Some("4")), ("5", None)]), c("10", None)], false, Rounding::None);
        assert_eq!(t.criteria[0], CriterionResult { score: Some(4000), complete: false });
        assert_eq!(t.criteria[1], CriterionResult { score: None, complete: false });
        assert_eq!(t.value, 4000);
        assert!(!t.complete);
    }

    #[test]
    fn weighted_percent() {
        // 8/10 at 50% = 40, 2/3 at 30% = 20, 5/5 at 20% = 20. Total 80%.
        let mut a = c("10", Some("8"));
        a.weight = Some(50_000);
        let mut b = c("3", Some("2"));
        b.weight = Some(30_000);
        let mut d = c("5", Some("5"));
        d.weight = Some(20_000);
        let t = total(&[a.clone(), b.clone(), d.clone()], true, Rounding::None);
        assert_eq!((t.value, t.possible), (80_000, 100_000));
        // 1/3 at 100% = 33.3333...% -> 33.333 exact to the thousandth, 33.3 tenth, 33 whole.
        let mut e = c("3", Some("1"));
        e.weight = Some(100_000);
        assert_eq!(total(&[e.clone()], true, Rounding::None).value, 33_333);
        assert_eq!(total(&[e.clone()], true, Rounding::Tenth).value, 33_300);
        assert_eq!(total(&[e], true, Rounding::Whole).value, 33_000);
        // 2/3 at 100% = 66.6667 -> 66.667
        let mut f = c("3", Some("2"));
        f.weight = Some(100_000);
        assert_eq!(total(&[f], true, Rounding::None).value, 66_667);
    }

    #[test]
    fn weighted_sums_fractions_before_rounding() {
        // Three thirds at 33.333...% each must not drift: 1/3*w + 1/3*w + 1/3*w where w = 100/3 is not representable, so use
        // weights 30, 30, 40 with 1/3 scores: 10 + 10 + 13.333... = 33.333...
        let mk = |w: i64| {
            let mut x = c("3", Some("1"));
            x.weight = Some(w);
            x
        };
        assert_eq!(total(&[mk(30_000), mk(30_000), mk(40_000)], true, Rounding::None).value, 33_333);
        // Half-up at the rounding point: 2.5/10 at 100% with whole rounding -> 25%; 0.125/1 at 10% -> 1.25% -> tenth 1.3.
        let mut h = c("1", Some("0.125"));
        h.weight = Some(10_000);
        assert_eq!(total(&[h], true, Rounding::Tenth).value, 1_300);
    }
}
