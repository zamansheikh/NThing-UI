//! Quotes from books that are free of copyright, checked against their text.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quote {
    pub text: &'static str,
    pub author: &'static str,
    pub book: &'static str,
}

const FILE: &str = include_str!("../assets/quotes.txt");

fn all() -> impl Iterator<Item = Quote> {
    FILE.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(|line| {
        let mut parts = line.split(" | ");
        Some(Quote { text: parts.next()?, author: parts.next()?, book: parts.next()? })
    })
}

/// The quote for step `n`. Consecutive steps jump around the list, so the same
/// author does not come up twice in a row, and every quote gets its turn.
pub fn pick(n: u64) -> Quote {
    let count = all().count() as u64;
    let stride = (count * 5 / 13..).find(|&s| gcd(s, count) == 1).unwrap_or(1);
    let index = n % count * stride % count;
    all().nth(index as usize).expect("the index is within the list")
}

#[cfg(test)]
pub fn pick_count() -> u64 {
    all().count() as u64
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_line_is_complete_and_short_enough() {
        let lines = FILE.lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
        for line in lines {
            let parts: Vec<_> = line.split(" | ").collect();
            assert_eq!(parts.len(), 4, "{line}");
            assert!(parts.iter().all(|p| !p.trim().is_empty()), "{line}");
            assert!(parts[3].parse::<u32>().is_ok(), "{line}");
            assert!(parts[0].chars().count() <= 130, "too long: {line}");
        }
    }

    #[test]
    fn every_quote_is_shown_and_neighbours_differ() {
        let count = all().count() as u64;
        let seen: HashSet<_> = (0..count).map(|n| pick(n).text).collect();
        assert_eq!(seen.len() as u64, count);
        for n in 0..count * 2 {
            assert_ne!(pick(n).author, pick(n + 1).author);
        }
    }
}
