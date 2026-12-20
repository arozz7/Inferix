//! Choosing among a capability's candidates. Pure functions: the route says which models
//! this server has set up.

use serde::Serialize;
use serde_json::Value;

use super::types::Entry;

/// How many candidates an answer carries when the caller does not ask for fewer.
pub const TOP: usize = 3;

/// What the caller wants first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefer {
    /// The order of the file: the best result first.
    Quality,
    /// The shortest measured time first; models with no time come last.
    Speed,
}

/// What the caller asked for.
#[derive(Debug, Clone)]
pub struct Query<'a> {
    /// Keep only these licence categories (`None` keeps all).
    pub licences: Option<&'a [String]>,
    /// How to order the candidates.
    pub prefer: Prefer,
    /// The most candidates to return.
    pub limit: usize,
}

/// A candidate that can run here, in the order the caller asked for.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Ranked {
    /// 1 is the first choice of this answer.
    pub position: usize,
    /// The rank in the file (best result first), whatever the order asked for.
    pub rank: u32,
    /// The model's name in the config.
    pub model: String,
    /// The licence category.
    pub licence: String,
    /// What the ranking rests on.
    pub basis: String,
    /// Seconds for one standard job after loading, when measured.
    pub seconds: Option<f64>,
    /// Settings the model was tested with.
    pub settings: Option<Value>,
    /// What it is good at.
    pub strengths: Vec<String>,
    /// What to watch for.
    pub caveats: Vec<String>,
}

/// A candidate that was left out, and why.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Excluded {
    /// The model's name.
    pub model: String,
    /// The reason in words.
    pub reason: String,
}

/// The candidates of `entry` that can run here and match the query, plus the ones left out
/// for a reason. `is_set_up` says whether a model name is configured on this server.
pub fn choose(
    entry: &Entry,
    is_set_up: &dyn Fn(&str) -> bool,
    query: &Query<'_>,
) -> (Vec<Ranked>, Vec<Excluded>) {
    let mut kept = Vec::new();
    let mut excluded = Vec::new();
    for candidate in &entry.candidates {
        let left_out = |reason: String| Excluded {
            model: candidate.model.clone(),
            reason,
        };
        if !is_set_up(&candidate.model) {
            excluded.push(left_out("not set up on this server".into()));
        } else if let Some(wanted) = query
            .licences
            .filter(|wanted| !wanted.contains(&candidate.licence))
        {
            excluded.push(left_out(format!(
                "licence {} is not in {}",
                candidate.licence,
                wanted.join(", ")
            )));
        } else {
            kept.push(candidate);
        }
    }
    if query.prefer == Prefer::Speed {
        kept.sort_by(|a, b| {
            let time = |s: Option<f64>| s.unwrap_or(f64::INFINITY);
            time(a.seconds)
                .total_cmp(&time(b.seconds))
                .then(a.rank.cmp(&b.rank))
        });
    }
    let ranked = kept
        .into_iter()
        .take(query.limit)
        .enumerate()
        .map(|(i, c)| Ranked {
            position: i + 1,
            rank: c.rank,
            model: c.model.clone(),
            licence: c.licence.clone(),
            basis: c.basis.clone(),
            seconds: c.seconds,
            settings: c.settings.clone(),
            strengths: c.strengths.clone(),
            caveats: c.caveats.clone(),
        })
        .collect();
    (ranked, excluded)
}
