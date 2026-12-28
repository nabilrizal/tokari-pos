//! Finding names by what someone typed, mistakes and all.

fn words(text: &str) -> Vec<Vec<char>> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase().chars().collect())
        .collect()
}

/// Edits that turn `typed` into the start of `word`, or `max + 1` if more. Two
/// letters that changed places are one edit.
fn edits_to_prefix(typed: &[char], word: &[char], max: usize) -> usize {
    let word = &word[..word.len().min(typed.len() + max)];
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=word.len()).collect();
    for (i, t) in typed.iter().enumerate() {
        let mut row = vec![i + 1];
        for (j, w) in word.iter().enumerate() {
            let mut best = (last[j] + usize::from(t != w))
                .min(last[j + 1] + 1)
                .min(row[j] + 1);
            if i > 0 && j > 0 && *t == word[j - 1] && typed[i - 1] == *w {
                best = best.min(before[j - 1] + 1);
            }
            row.push(best);
        }
        if row.iter().min().is_none_or(|m| *m > max) {
            return max + 1;
        }
        before = std::mem::replace(&mut last, row);
    }
    last.into_iter().min().unwrap_or(max + 1).min(max + 1)
}

/// What someone typed, ready to be compared with many names.
pub struct Typed(Vec<Vec<char>>);

impl Typed {
    /// `None` if it is too short to guess at.
    pub fn new(text: &str) -> Option<Typed> {
        let words = words(text);
        words.iter().any(|w| w.len() >= 4).then_some(Typed(words))
    }

    /// How far `name` is from it, or `None` if they are not alike. One mistake
    /// is allowed in words of four letters, two in words of eight.
    pub fn distance(&self, name: &str) -> Option<usize> {
        let names = words(name);
        self.0.iter().try_fold(0, |sum, typed| {
            let max = (typed.len() / 4).min(2);
            names
                .iter()
                .map(|word| edits_to_prefix(typed, word, max))
                .min()
                .filter(|n| *n <= max)
                .map(|n| sum + n)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distance(typed: &str, name: &str) -> Option<usize> {
        Typed::new(typed)?.distance(name)
    }

    #[test]
    fn small_mistakes_are_forgiven() {
        assert_eq!(distance("indomei", "Indomie Goreng 85g"), Some(1));
        assert_eq!(distance("indmie", "Indomie Goreng 85g"), Some(1));
        assert_eq!(distance("goring indomie", "Indomie Goreng 85g"), Some(1));
        assert_eq!(distance("telor", "Telur Ayam"), Some(1));
        assert_eq!(distance("supermy", "Supermi Ayam"), Some(1));
        assert_eq!(distance("mentegaa", "Mentega 200g"), Some(1));
    }

    #[test]
    fn other_goods_are_not_offered() {
        assert_eq!(distance("indomie", "Teh Botol"), None);
        assert_eq!(distance("telur", "Tepung Terigu"), None);
        // Three letters could be anything.
        assert!(Typed::new("teg").is_none());
        assert_eq!(distance("teh sosrro", "Kopi Sosro"), None);
    }
}
