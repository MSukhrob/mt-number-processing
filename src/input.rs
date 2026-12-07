//! Where the numbers come from: a seeded generator, or text typed / loaded by the user.

/// Settings for generated input. The same seed always gives the same list,
/// so a demo can be repeated exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenSpec {
    pub count: usize,
    pub low: i64,
    pub high: i64,
    pub seed: u64,
}

pub const MAX_COUNT: usize = 50_000_000;
pub const MAX_ABS_VALUE: i64 = 1_000_000_000_000;

/// SplitMix64: a tiny, well-known pseudo-random generator. Good enough for test
/// data and has no dependencies.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// `count` numbers drawn uniformly from `low..=high`.
pub fn generate(spec: GenSpec) -> Vec<i64> {
    let (low, high) = if spec.low <= spec.high { (spec.low, spec.high) } else { (spec.high, spec.low) };
    let width = (high - low) as u64 + 1;
    let mut rng = SplitMix64(spec.seed);
    (0..spec.count).map(|_| low + (rng.next() % width) as i64).collect()
}

/// Read whole numbers separated by spaces, commas, semicolons or new lines.
pub fn parse_list(text: &str) -> Result<Vec<i64>, String> {
    let mut numbers = Vec::new();
    for (line_no, line) in text.lines().enumerate() {
        for token in line.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|t| !t.is_empty()) {
            let value: i64 = token
                .parse()
                .map_err(|_| format!("line {}: \"{}\" is not a whole number", line_no + 1, shorten(token)))?;
            if value.abs() > MAX_ABS_VALUE {
                return Err(format!("line {}: {} is too large (limit is ±10^12)", line_no + 1, value));
            }
            numbers.push(value);
            if numbers.len() > MAX_COUNT {
                return Err(format!("more than {MAX_COUNT} numbers"));
            }
        }
    }
    if numbers.is_empty() {
        return Err("no numbers found".into());
    }
    Ok(numbers)
}

fn shorten(token: &str) -> String {
    if token.chars().count() > 16 { token.chars().take(16).collect::<String>() + "…" } else { token.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generator_is_repeatable_and_in_range() {
        let spec = GenSpec { count: 10_000, low: -5, high: 5, seed: 42 };
        let a = generate(spec);
        assert_eq!(a, generate(spec));
        assert!(a.iter().all(|&x| (-5..=5).contains(&x)));
        assert!(a.contains(&-5) && a.contains(&5));
    }

    #[test]
    fn parses_mixed_separators() {
        assert_eq!(parse_list("1, 2;3\n -4\t5").unwrap(), vec![1, 2, 3, -4, 5]);
        assert!(parse_list("1 two 3").unwrap_err().contains("two"));
        assert!(parse_list("   ").is_err());
    }
}
