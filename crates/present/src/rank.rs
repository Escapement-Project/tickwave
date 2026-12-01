//! A filtered list's ranking of its choices against what a reader typed: the decoder dialog's
//! decoders and presets, the List's kinds. The page asks the decode worker for it and egui calls
//! it, so a choice ranks the same in both.

use fuzzy_matcher::FuzzyMatcher;
use fuzzy_matcher::skim::SkimMatcherV2;

/// The places of `choices` that match `typed`, fuzzily and whatever the case, best first and the
/// equal in their order, each with the places of the characters that matched, in order. Each
/// word typed matches on its own. Where `typed` holds nothing but spaces, every choice in order,
/// none matched. A place counts characters, as a page splits a string into them.
pub fn rank<S: AsRef<str>>(typed: &str, choices: &[S]) -> Vec<(usize, Vec<u32>)> {
    let matcher = SkimMatcherV2::default().ignore_case();
    let words: Vec<&str> = typed.split_whitespace().collect();
    let mut ranked: Vec<(i64, usize, Vec<u32>)> = (choices.iter().enumerate())
        .filter_map(|(k, c)| {
            let (mut score, mut at) = (0, vec![]);
            for w in &words {
                let (s, more) = matcher.fuzzy_indices(c.as_ref(), w)?;
                score += s;
                at.extend(more.into_iter().map(|i| i as u32));
            }
            at.sort_unstable();
            at.dedup();
            Some((score, k, at))
        })
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, k, at)| (k, at)).collect()
}

#[cfg(test)]
mod tests {
    use super::rank;

    fn order(typed: &str, choices: &[&str]) -> Vec<usize> {
        rank(typed, choices).into_iter().map(|(k, _)| k).collect()
    }

    #[test]
    fn nothing_typed_keeps_every_choice_in_its_order() {
        let choices = ["SWD", "JTAG", "cJTAG"];
        assert_eq!(
            rank("", &choices),
            vec![(0, vec![]), (1, vec![]), (2, vec![])]
        );
        assert_eq!(order("  ", &choices), vec![0, 1, 2]);
    }

    #[test]
    fn a_choice_that_holds_what_was_typed_ranks_and_others_go() {
        let choices = ["Clock", "SWD sessions", "JTAG"];
        assert_eq!(rank("sess", &choices), vec![(1, vec![4, 5, 6, 7])]);
        assert_eq!(order("xyz", &choices), Vec::<usize>::new());
    }

    #[test]
    fn a_place_counts_characters_not_bytes() {
        assert_eq!(rank("win", &["µs window"]), vec![(0, vec![3, 4, 5])]);
    }

    #[test]
    fn case_doesnt_matter() {
        assert_eq!(order("swd", &["Clock", "SWD"]), vec![1]);
        assert_eq!(order("SWD", &["Clock", "swd"]), vec![1]);
    }

    /// Best first, not in the choices' order: the whole word ahead of the same letters spread
    /// through a longer name.
    #[test]
    fn the_closest_match_ranks_first_whatever_its_place() {
        let choices = ["Serial wire data", "SWD"];
        assert_eq!(order("swd", &choices), vec![1, 0]);
    }

    #[test]
    fn each_word_typed_matches_on_its_own() {
        let choices = ["SWD on SWD", "ADIv5 on SWD", "MEM-AP on ADIv5"];
        assert_eq!(order("adi swd", &choices), vec![1]);
        // Out of their order too: not one pattern spaces and all.
        assert_eq!(order("swd adi", &choices), vec![1]);
    }
}
