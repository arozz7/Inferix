//! Choosing a model for a role. Pure functions: the route gathers the inputs.

use serde::Serialize;

use super::types::{ModelProfile, Profiles, QualityEntry};

/// What the caller wants first among the models that qualify.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefer {
    /// The owner's curated order for the task (see `quality_order` in the profile file).
    Quality,
    /// The least time per attempt at the role's jobs, thinking included.
    Time,
    /// The highest reply speed in tokens per second.
    Speed,
}

/// What the caller asked for.
#[derive(Debug, Clone)]
pub struct Query<'a> {
    /// The role the task needs, from the profile file's task table.
    pub role: &'a str,
    /// The context window the task needs, in tokens.
    pub context: Option<u32>,
    /// The longest acceptable wait to load the model, in seconds.
    pub max_load_s: Option<f64>,
    /// How to order the models that qualify.
    pub prefer: Prefer,
    /// The curated order for the task, best first; empty when the file has none.
    pub order: &'a [QualityEntry],
}

/// Whether a profile can be trusted for the model on disk now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelState {
    /// Tested, and the files still have the tested sizes.
    Current,
    /// A file differs in size from the tested one, or is missing.
    Stale(String),
    /// The profile has no results.
    Untested,
    /// The model is not in this server's config.
    NotInConfig,
    /// A file the model needs is missing, so it cannot start.
    Unavailable(String),
}

/// A profile together with what the server knows about the model now.
#[derive(Debug, Clone)]
pub struct Candidate<'a> {
    /// The profile.
    pub profile: &'a ModelProfile,
    /// Whether the profile matches the files.
    pub state: ModelState,
    /// Whether this model is loaded right now.
    pub loaded: bool,
}

/// A model that qualifies, in order.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Ranked {
    /// The model's name.
    pub model: String,
    /// 1 is the first choice.
    pub rank: usize,
    /// Mean median seconds per attempt over the role's jobs.
    pub typical_seconds: Option<f64>,
    /// Reply tokens per second on a short prompt.
    pub reply_tps: Option<f64>,
    /// Seconds to wait before it can answer: 0 when loaded, else its load time.
    pub switch_cost_s: Option<f64>,
    /// Whether it is loaded now.
    pub loaded: bool,
    /// Place in the curated order (1 is best); `None` when the model is not in it.
    pub quality_rank: Option<usize>,
    /// What the curated place rests on.
    pub basis: Option<String>,
    /// Things to know before relying on it.
    pub notes: Vec<String>,
}

/// A model that does not qualify, and why.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Excluded {
    /// The model's name.
    pub model: String,
    /// The reason, in words.
    pub reason: String,
}

/// Models that qualify for the query (best first) and those that do not.
pub fn recommend(
    query: &Query<'_>,
    profiles: &Profiles,
    candidates: &[Candidate<'_>],
) -> (Vec<Ranked>, Vec<Excluded>) {
    let mut ranked = Vec::new();
    let mut excluded = Vec::new();
    for candidate in candidates {
        match qualify(query, profiles, candidate) {
            Ok(model) => ranked.push(model),
            Err(reason) => excluded.push(Excluded {
                model: candidate.profile.name.clone(),
                reason,
            }),
        }
    }
    ranked.sort_by(|a, b| order(query.prefer, a, b));
    for (index, model) in ranked.iter_mut().enumerate() {
        model.rank = index + 1;
    }
    (ranked, excluded)
}

fn order(prefer: Prefer, a: &Ranked, b: &Ranked) -> std::cmp::Ordering {
    // Missing figures sort last.
    let (left, right) = match prefer {
        Prefer::Quality => {
            // Models in the curated order come first, in that order; the rest follow by time.
            let place = |m: &Ranked| m.quality_rank.unwrap_or(usize::MAX);
            let by_place = place(a).cmp(&place(b));
            if by_place != std::cmp::Ordering::Equal {
                return by_place;
            }
            (a.typical_seconds, b.typical_seconds)
        }
        Prefer::Time => (a.typical_seconds, b.typical_seconds),
        Prefer::Speed => (b.reply_tps, a.reply_tps),
    };
    let by_figure = match (left, right) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    };
    by_figure.then_with(|| a.model.cmp(&b.model))
}

fn qualify(
    query: &Query<'_>,
    profiles: &Profiles,
    candidate: &Candidate<'_>,
) -> Result<Ranked, String> {
    let profile = candidate.profile;
    match &candidate.state {
        ModelState::Current => {}
        ModelState::Stale(why) => return Err(format!("profile is stale: {why}")),
        ModelState::Untested => return Err("no test results".into()),
        ModelState::NotInConfig => return Err("not in this server's config".into()),
        ModelState::Unavailable(why) => return Err(format!("unavailable: {why}")),
    }
    let roles = &profile.roles;
    if roles.not_fit.iter().any(|r| r == query.role) {
        return Err(format!(
            "not fit for {}: a job was weak or unsettled",
            query.role
        ));
    }
    if !roles.fit.iter().any(|r| r == query.role) {
        return Err(format!("{} was not fully tested", query.role));
    }
    if let (Some(need), Some(have)) = (query.context, profile.settings.context_size) {
        if have < need {
            return Err(format!(
                "tested with {have} tokens of context, {need} needed"
            ));
        }
    }
    let switch_cost_s = if candidate.loaded {
        Some(0.0)
    } else {
        profile.speed.load_s
    };
    if let (Some(limit), Some(cost)) = (query.max_load_s, switch_cost_s) {
        if cost > limit {
            return Err(format!("takes {cost:.0} s to load, limit {limit:.0} s"));
        }
    }
    let mut notes = Vec::new();
    if roles.rules_only.iter().any(|r| r == query.role) {
        notes.push("graded by automatic rule checks only; quality not read".to_string());
    }
    if switch_cost_s.is_none() {
        notes.push("load time unknown".to_string());
    }
    let place = query.order.iter().position(|e| e.model == profile.name);
    let entry = place.map(|i| &query.order[i]);
    if let Some(entry) = entry {
        notes.extend(entry.caveats.iter().cloned());
    } else if !query.order.is_empty() {
        notes.push("not in the curated quality order".to_string());
    }
    Ok(Ranked {
        model: profile.name.clone(),
        rank: 0,
        typical_seconds: typical_seconds(profiles, profile, query.role),
        reply_tps: profile.speed.reply_tps_short,
        switch_cost_s,
        loaded: candidate.loaded,
        quality_rank: place.map(|i| i + 1),
        basis: entry.map(|e| e.basis.clone()),
        notes,
    })
}

/// Mean of the median seconds over the profile's jobs that belong to the role.
fn typical_seconds(profiles: &Profiles, profile: &ModelProfile, role: &str) -> Option<f64> {
    let seconds: Vec<f64> = profile
        .jobs
        .iter()
        .filter(|(job, _)| profiles.job_roles.get(*job).map(String::as_str) == Some(role))
        .filter_map(|(_, result)| result.median_s)
        .collect();
    (!seconds.is_empty()).then(|| seconds.iter().sum::<f64>() / seconds.len() as f64)
}

/// Compare the profile's files with the files on disk by size. `size_of` gives the size
/// of a file by name, or `None` when it is not there.
pub fn file_state(profile: &ModelProfile, size_of: impl Fn(&str) -> Option<u64>) -> ModelState {
    if profile.status != "current" {
        return ModelState::Untested;
    }
    for file in &profile.files {
        match size_of(&file.name) {
            Some(size) if size == file.size_bytes => {}
            Some(size) => {
                return ModelState::Stale(format!(
                    "{} is {size} bytes, tested at {}",
                    file.name, file.size_bytes
                ))
            }
            None => return ModelState::Stale(format!("{} is missing", file.name)),
        }
    }
    ModelState::Current
}

#[cfg(test)]
#[path = "recommend_tests.rs"]
mod tests;
