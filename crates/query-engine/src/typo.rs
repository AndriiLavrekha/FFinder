//! Finds the word that was meant when a query with a typo matches nothing.
use super::*;

/// Shorter words are one letter away from too many others.
const MIN_LETTERS: usize = 4;

/// Replaces words that appear in no name by the most common word that is one
/// typo away. Also returns the words of the new query.
pub(super) fn correct(
    engine: &QueryEngine,
    query: &ParsedQuery,
    cancellation: &CancellationToken,
) -> Result<Option<(ParsedQuery, String)>, QueryEvaluationError> {
    let mut predicates = query.predicates().to_vec();
    let mut corrected = false;
    for predicate in &mut predicates {
        cancellation.check()?;
        let QueryPredicate::Literal(word) = predicate else {
            continue;
        };
        let typed = normalize_text(word);
        if typed.chars().count() < MIN_LETTERS
            || !typed.chars().all(char::is_alphanumeric)
            || !typed.chars().any(char::is_alphabetic)
        {
            continue;
        }
        let known = |part: &Arc<Partition>| part.rows.names.containing(&typed).contains(&true);
        if engine.partitions.iter().any(known) {
            continue;
        }
        if let Some(meant) = closest(engine, &typed, cancellation)? {
            *word = meant;
            corrected = true;
        }
    }
    if !corrected {
        return Ok(None);
    }
    let words: Vec<_> = predicates
        .iter()
        .filter_map(|predicate| match predicate {
            QueryPredicate::Literal(text) | QueryPredicate::Phrase(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let words = words.join(" ");
    Ok(Some((ParsedQuery::new(predicates), words)))
}

fn closest(
    engine: &QueryEngine,
    typed: &str,
    cancellation: &CancellationToken,
) -> Result<Option<String>, QueryEvaluationError> {
    let mut found: HashMap<&str, (Typo, usize)> = HashMap::new();
    for part in &engine.partitions {
        let names = &part.rows.names;
        for name in 0..names.len() as u32 {
            cancellation.check()?;
            for word in names.folded(name).split(|c: char| !c.is_alphanumeric()) {
                if let Some((typo, meant)) = near(typed, word) {
                    let (best, count) = found.entry(meant).or_insert((typo, 0));
                    *best = typo.min(*best);
                    *count += 1;
                }
            }
        }
    }
    // The text decides last, so that the answer never depends on hashing.
    let best = found.into_iter().min_by_key(|(text, (typo, count))| {
        let rarity = usize::MAX - count;
        (*typo, rarity, *text)
    });
    Ok(best.map(|(text, _)| text.to_owned()))
}

/// The most likely mistake first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Typo {
    Swapped,
    Whole,
    /// Only the start of a longer word fits.
    Start,
}

/// The part of `word` that is one typo away from `typed`.
fn near<'a>(typed: &str, word: &'a str) -> Option<(Typo, &'a str)> {
    let same: usize = typed
        .chars()
        .zip(word.chars())
        .take_while(|(a, b)| a == b)
        .map(|(letter, _)| letter.len_utf8())
        .sum();
    let (typed_rest, word_rest) = (&typed[same..], &word[same..]);
    let mut typed_after = typed_rest.chars();
    let first_typed = typed_after.next()?;
    let mut word_after = word_rest.chars();
    let first = word_after.next();
    let fits = |rest: &str, expected: &str| {
        rest.starts_with(expected).then(|| {
            let end = word.len() - rest.len() + expected.len();
            (end == word.len(), &word[..end])
        })
    };
    let (typed_after, word_after) = (typed_after.as_str(), word_after.as_str());
    if let Some(first) = first
        && let Some(typed_rest) = typed_after.strip_prefix(first)
        && let Some(word_rest) = word_after.strip_prefix(first_typed)
        && let Some((_, meant)) = fits(word_rest, typed_rest)
    {
        return Some((Typo::Swapped, meant));
    }
    // A wrong letter, a missing letter, an extra letter.
    let options = [
        fits(word_after, typed_after).filter(|_| first.is_some()),
        fits(word_after, typed_rest).filter(|_| first.is_some()),
        fits(word_rest, typed_after),
    ];
    let options = options.into_iter().flatten();
    let (whole, meant) = options.max_by_key(|(whole, _)| *whole)?;
    let typo = if whole { Typo::Whole } else { Typo::Start };
    Some((typo, meant))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_typo_of_every_kind_is_recognized() {
        for (typed, word, expected) in [
            ("reprot", "report", Some((Typo::Swapped, "report"))),
            ("reprot", "reports", Some((Typo::Swapped, "report"))),
            ("repprt", "report", Some((Typo::Whole, "report"))),
            ("reort", "report", Some((Typo::Whole, "report"))),
            ("repoort", "report", Some((Typo::Whole, "report"))),
            ("reportt", "report", Some((Typo::Whole, "report"))),
            ("eport", "report", Some((Typo::Whole, "report"))),
            ("docment", "documentation", Some((Typo::Start, "document"))),
            ("звтіи", "звіти", Some((Typo::Swapped, "звіти"))),
            ("reprot", "rapport", None),
            ("reprot", "", None),
            ("report", "report", None),
        ] {
            assert_eq!(near(typed, word), expected, "{typed} {word}");
        }
    }

    fn engine(paths: &[&str]) -> QueryEngine {
        let documents = paths.iter().enumerate().map(|(id, path)| {
            let name = path.rsplit('/').next().unwrap();
            let id = ItemId::new(id as u64 + 1);
            SearchDocument::new(id, path, name, ItemKind::File, 1, 20260101)
        });
        QueryEngine::build(SnapshotGeneration::new(1), documents.collect())
    }

    fn search(engine: &QueryEngine, query: &str) -> (Vec<String>, Option<String>) {
        let sort = SortOrder {
            field: SortField::Relevance,
            descending: false,
        };
        let (page, corrected) = evaluate_search(
            engine,
            &parse_query(query).unwrap(),
            PageRequest::new(0, 10).sorted(Some(sort)),
            &[],
            &CancellationToken::new(),
        )
        .unwrap();
        let paths = page.rows().iter().map(|row| row.path().to_owned());
        (paths.collect(), corrected)
    }

    #[test]
    fn a_typo_is_corrected_only_when_nothing_matches() {
        let engine = engine(&[
            "C:/a/Annual Report.pdf",
            "C:/a/report draft.txt",
            "C:/a/repro.txt",
            "C:/b/plan.txt",
        ]);
        let (rows, corrected) = search(&engine, "reprot");
        assert_eq!(rows, ["C:/a/report draft.txt", "C:/a/Annual Report.pdf"]);
        assert_eq!(corrected.as_deref(), Some("report"));
        let (rows, corrected) = search(&engine, "anual reprot ext:pdf");
        assert_eq!(rows, ["C:/a/Annual Report.pdf"]);
        assert_eq!(corrected.as_deref(), Some("annual report"));
        // Known words that never meet, exact text and excluded words stay.
        for query in ["plan report", "\"reprot\"", "reprot plan", "xqzv", "rpt"] {
            assert_eq!(search(&engine, query), (vec![], None), "{query}");
        }
        assert_eq!(search(&engine, "repro").1, None);
    }
}
