use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::genome::Rng;

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct BlindPair {
    pub pair_id: String,
    pub file_a: String,
    pub file_b: String,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct BlindKeyEntry {
    pub pair_id: String,
    pub genome_a: String,
    pub genome_b: String,
}

#[derive(Deserialize, Serialize)]
pub(super) struct PanelVerdict {
    pub pair_id: String,
    pub listener: String,
    pub winner: String,
    pub score_a: f64,
    pub score_b: f64,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct VariantScore {
    pub genome_id: String,
    pub mean_score: f64,
    pub per_listener_mean: BTreeMap<String, f64>,
    pub wins: usize,
    pub losses: usize,
    pub ties: usize,
    pub elo: f64,
    pub rating_count: usize,
}

pub(super) fn build_pairs(
    genome_ids: &[String],
    rng: &mut Rng,
    max_pairs: Option<usize>,
) -> (Vec<BlindPair>, Vec<BlindKeyEntry>) {
    let mut combinations = Vec::new();
    for a in 0..genome_ids.len() {
        for b in a + 1..genome_ids.len() {
            combinations.push((a, b));
        }
    }
    let count = max_pairs
        .unwrap_or(combinations.len())
        .min(combinations.len());
    (0..count)
        .map(|i| {
            let j = i + rng.index(combinations.len() - i);
            combinations.swap(i, j);
            let (mut a, mut b) = combinations[i];
            if rng.index(2) == 0 {
                std::mem::swap(&mut a, &mut b);
            }
            let pair_id = format!("p{:04}", i + 1);
            (
                BlindPair {
                    file_a: format!("{pair_id}_A.wav"),
                    file_b: format!("{pair_id}_B.wav"),
                    pair_id: pair_id.clone(),
                },
                BlindKeyEntry {
                    pair_id,
                    genome_a: genome_ids[a].clone(),
                    genome_b: genome_ids[b].clone(),
                },
            )
        })
        .unzip()
}

fn pair_lookup(key: &[BlindKeyEntry]) -> BTreeMap<&str, &BlindKeyEntry> {
    key.iter()
        .map(|pair| (pair.pair_id.as_str(), pair))
        .collect()
}

pub(super) fn validate_verdicts(
    key: &[BlindKeyEntry],
    verdicts: &[PanelVerdict],
) -> Result<(), String> {
    if verdicts.is_empty() {
        return Err("no panel verdicts supplied".into());
    }
    let pairs = pair_lookup(key);
    let mut seen = BTreeSet::new();
    for v in verdicts {
        if !pairs.contains_key(v.pair_id.as_str()) {
            return Err(format!("unknown pair '{}'", v.pair_id));
        }
        if v.listener.trim().is_empty() || v.listener.trim() != v.listener {
            return Err(format!(
                "pair '{}': expected a nonempty listener name without surrounding whitespace",
                v.pair_id
            ));
        }
        if !matches!(v.winner.as_str(), "A" | "B" | "tie") {
            return Err(format!("pair '{}': winner must be A, B, or tie", v.pair_id));
        }
        if ![v.score_a, v.score_b]
            .iter()
            .all(|n| (0.0..=10.0).contains(n))
        {
            return Err(format!(
                "pair '{}': scores must be between 0 and 10",
                v.pair_id
            ));
        }
        if !seen.insert((v.pair_id.as_str(), v.listener.to_lowercase())) {
            return Err(format!(
                "pair '{}': duplicate verdict from '{}'",
                v.pair_id, v.listener
            ));
        }
    }
    Ok(())
}

struct Tally {
    score: VariantScore,
    sum: f64,
    listeners: BTreeMap<String, (f64, usize)>,
}

impl Tally {
    fn new(id: &str) -> Self {
        Self {
            score: VariantScore {
                genome_id: id.into(),
                mean_score: 0.0,
                per_listener_mean: BTreeMap::new(),
                wins: 0,
                losses: 0,
                ties: 0,
                elo: 1000.0,
                rating_count: 0,
            },
            sum: 0.0,
            listeners: BTreeMap::new(),
        }
    }

    fn add(&mut self, listener: &str, rating: f64, result: f64, elo_delta: f64) {
        match result {
            1.0 => self.score.wins += 1,
            0.0 => self.score.losses += 1,
            _ => self.score.ties += 1,
        }
        self.score.rating_count += 1;
        self.score.elo += elo_delta;
        self.sum += rating;
        let (sum, count) = self.listeners.entry(listener.into()).or_default();
        *sum += rating;
        *count += 1;
    }

    fn finish(mut self) -> VariantScore {
        if self.score.rating_count > 0 {
            self.score.mean_score = self.sum / self.score.rating_count as f64;
        }
        self.score.per_listener_mean = self
            .listeners
            .into_iter()
            .map(|(name, (sum, count))| (name, sum / count as f64))
            .collect();
        self.score
    }
}

pub(super) fn score_generation(
    genome_ids: &[String],
    key: &[BlindKeyEntry],
    verdicts: &[PanelVerdict],
) -> Vec<VariantScore> {
    let pairs = pair_lookup(key);
    let mut tallies: BTreeMap<&str, Tally> = genome_ids
        .iter()
        .map(|id| (id.as_str(), Tally::new(id)))
        .collect();
    let mut ordered: Vec<_> = verdicts.iter().collect();
    ordered.sort_by_key(|v| (&v.pair_id, &v.listener));
    for v in ordered {
        let Some(pair) = pairs.get(v.pair_id.as_str()) else {
            continue;
        };
        let a = pair.genome_a.as_str();
        let b = pair.genome_b.as_str();
        let (Some(ta), Some(tb)) = (tallies.get(a), tallies.get(b)) else {
            continue;
        };
        let result = match v.winner.as_str() {
            "A" => 1.0,
            "B" => 0.0,
            "tie" => 0.5,
            _ => continue,
        };
        let expected = 1.0 / (1.0 + 10_f64.powf((tb.score.elo - ta.score.elo) / 400.0));
        let delta = 32.0 * (result - expected);
        tallies
            .get_mut(a)
            .unwrap()
            .add(&v.listener, v.score_a, result, delta);
        tallies
            .get_mut(b)
            .unwrap()
            .add(&v.listener, v.score_b, 1.0 - result, -delta);
    }
    let mut scores: Vec<_> = tallies.into_values().map(Tally::finish).collect();
    scores.sort_by(|a, b| {
        b.mean_score
            .total_cmp(&a.mean_score)
            .then_with(|| b.elo.total_cmp(&a.elo))
    });
    scores
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(pair: &str, listener: &str, winner: &str, a: f64, b: f64) -> PanelVerdict {
        PanelVerdict {
            pair_id: pair.into(),
            listener: listener.into(),
            winner: winner.into(),
            score_a: a,
            score_b: b,
            notes: None,
        }
    }

    #[test]
    fn pairs_are_blind_unique_and_deterministic() {
        let ids = ["original", "mutant", "crossed"].map(String::from);
        let (pairs, key) = build_pairs(&ids, &mut Rng::new(42), None);
        assert_eq!(key.len(), 3);
        let combinations = key
            .iter()
            .map(|p| {
                assert_ne!(p.genome_a, p.genome_b);
                let mut pair = [&p.genome_a, &p.genome_b];
                pair.sort();
                pair
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(combinations.len(), 3);
        let published = serde_json::to_string(&pairs).unwrap();
        assert!(ids.iter().all(|id| !published.contains(id)));
        let (limited, limited_key) = build_pairs(&ids, &mut Rng::new(42), Some(2));
        assert_eq!(limited, pairs[..2]);
        assert_eq!(limited_key, key[..2]);
        assert!(build_pairs(&ids[..1], &mut Rng::new(42), None).0.is_empty());
    }

    #[test]
    fn unblinds_scores_ties_and_orders_by_elo_on_equal_means() {
        let ids = ["a", "b", "c"].map(String::from);
        let key = [BlindKeyEntry {
            pair_id: "p".into(),
            genome_a: "b".into(),
            genome_b: "a".into(),
        }];
        let verdicts = [
            verdict("p", "one", "B", 6.0, 8.0),
            verdict("p", "two", "tie", 8.0, 6.0),
        ];
        validate_verdicts(&key, &verdicts).unwrap();
        let scores = score_generation(&ids, &key, &verdicts);
        let (a, b, c) = (&scores[0], &scores[1], &scores[2]);
        assert_eq!(a.genome_id, "a");
        assert_eq!(a.mean_score, 7.0);
        assert_eq!(
            a.per_listener_mean,
            BTreeMap::from([("one".into(), 8.0), ("two".into(), 6.0)])
        );
        assert_eq!((a.wins, a.losses, a.ties, a.rating_count), (1, 0, 1, 2));
        assert_eq!((b.wins, b.losses, b.ties, b.rating_count), (0, 1, 1, 2));
        assert_eq!(b.mean_score, 7.0);
        assert!(a.elo > b.elo);
        assert_eq!(a.elo + b.elo, 2000.0);
        assert_eq!(
            (c.genome_id.as_str(), c.elo, c.rating_count),
            ("c", 1000.0, 0)
        );
        let no_ratings = score_generation(&ids, &key, &[]);
        assert!(no_ratings
            .iter()
            .all(|s| s.rating_count == 0 && s.mean_score == 0.0));
    }

    #[test]
    fn rejects_missing_duplicate_or_invalid_verdicts() {
        let key = [BlindKeyEntry {
            pair_id: "p".into(),
            genome_a: "a".into(),
            genome_b: "b".into(),
        }];
        assert!(validate_verdicts(&key, &[]).is_err());
        assert!(validate_verdicts(&key, &[verdict("other", "one", "A", 6.0, 8.0)]).is_err());
        assert!(validate_verdicts(&key, &[verdict("p", "one", "abstain", 6.0, 8.0)]).is_err());
        assert!(validate_verdicts(&key, &[verdict("p", "one", "A", 6.0, 10.1)]).is_err());
        assert!(validate_verdicts(
            &key,
            &[
                verdict("p", "one", "A", 6.0, 8.0),
                verdict("p", "One", "A", 6.0, 8.0)
            ]
        )
        .is_err());
    }
}
