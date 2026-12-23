//! Shaping the replies of the profile routes. Pure functions; the routes do the I/O.

use serde_json::{json, Value};

use super::recommend::{Excluded, ModelState, Prefer, Ranked};
use super::types::{Profiles, QualityEntry};

/// The word a client sees for a model's state.
pub fn state_name(state: &ModelState) -> &'static str {
    match state {
        ModelState::Current => "current",
        ModelState::Stale(_) => "stale",
        ModelState::Untested => "untested",
        ModelState::NotInConfig => "not_in_config",
        ModelState::Unavailable(_) => "unavailable",
    }
}

/// Put each model's computed state, and whether it is loaded, into the raw profile
/// file. `states` is in the same order as the file's models. With `only`, keep just
/// that model.
pub fn annotate(
    raw: &mut Value,
    states: &[(ModelState, bool)],
    only: Option<&str>,
) -> Result<(), String> {
    let models = raw
        .get_mut("models")
        .and_then(Value::as_array_mut)
        .ok_or("the profile file has no models")?;
    for (model, (state, loaded)) in models.iter_mut().zip(states) {
        model["status"] = json!(state_name(state));
        model["loaded"] = json!(loaded);
        if let ModelState::Stale(why) | ModelState::Unavailable(why) = state {
            model["status_detail"] = json!(why);
        }
    }
    if let Some(name) = only {
        models.retain(|m| m["name"] == name);
        if models.is_empty() {
            return Err(format!("no profile for {name}"));
        }
    }
    Ok(())
}

/// A reading of the `recommend` query: the role the task needs and how to order.
pub fn read_query(
    profiles: &Profiles,
    task: Option<&str>,
    prefer: Option<&str>,
) -> Result<(String, Prefer), String> {
    let known = || {
        profiles
            .tasks
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    };
    let task = task.ok_or_else(|| format!("task is required; known tasks: {}", known()))?;
    let role = profiles
        .tasks
        .get(task)
        .ok_or_else(|| format!("unknown task {task:?}; known tasks: {}", known()))?;
    let curated = !profiles.order_for(role).is_empty();
    let prefer = match prefer {
        // The owner's order is the default whenever the file has one for the task.
        None => {
            if curated {
                Prefer::Quality
            } else {
                Prefer::Time
            }
        }
        Some("quality") if curated => Prefer::Quality,
        Some("quality") => {
            return Err("prefer=quality needs a quality order in the profile file; \
                        export it with `jobs export` and the quality notes"
                .to_string())
        }
        Some("time") => Prefer::Time,
        Some("speed") => Prefer::Speed,
        Some(other) => {
            return Err(format!(
                "prefer must be quality, time or speed, not {other:?}"
            ))
        }
    };
    Ok((role.clone(), prefer))
}

/// The word a client sees for how the models were ordered.
pub fn prefer_name(prefer: Prefer) -> &'static str {
    match prefer {
        Prefer::Quality => "quality",
        Prefer::Time => "time",
        Prefer::Speed => "speed",
    }
}

/// When the models were ordered by time or speed, the curated first choice among those
/// that qualify, if it is not the one ranked first. Lets a client see the disagreement.
fn curated_first(order: &[QualityEntry], ranked: &[Ranked]) -> Option<Value> {
    let best = order
        .iter()
        .find(|e| ranked.iter().any(|r| r.model == e.model))?;
    (ranked.first()?.model != best.model).then(|| {
        json!({
            "model": best.model,
            "basis": best.basis,
            "note": "the curated quality order puts this model first; ask with prefer=quality for it",
        })
    })
}

/// The body of a `recommend` reply.
pub fn recommend_body(
    task: &str,
    role: &str,
    generated: &Value,
    loaded: Option<&str>,
    ordered: (Prefer, &[QualityEntry]),
    ranked: &[Ranked],
    excluded: &[Excluded],
) -> Value {
    let (prefer, order) = ordered;
    let mut body = json!({
        "configured": true,
        "task": task,
        "role": role,
        "profiles_generated": generated,
        "loaded": loaded,
        "ordered_by": prefer_name(prefer),
        "ranked": ranked,
        "excluded": excluded,
    });
    if prefer != Prefer::Quality {
        if let Some(first) = curated_first(order, ranked) {
            body["curated_first"] = first;
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::profiles::types::parse;

    const EXAMPLE: &str = include_str!("../../../docs/model-profiles.example.json");

    #[test]
    fn annotate_replaces_status_with_the_computed_one() {
        let (mut raw, _) = parse(EXAMPLE).unwrap();
        let states = [
            (ModelState::Current, true),
            (ModelState::Stale("x.gguf is missing".into()), false),
        ];

        annotate(&mut raw, &states, None).unwrap();

        assert_eq!(raw["models"][0]["status"], "current");
        assert_eq!(raw["models"][0]["loaded"], true);
        assert_eq!(raw["models"][1]["status"], "stale");
        assert_eq!(raw["models"][1]["status_detail"], "x.gguf is missing");
    }

    #[test]
    fn annotate_can_keep_one_model_and_reports_an_unknown_one() {
        let (mut raw, _) = parse(EXAMPLE).unwrap();
        let states = [(ModelState::Current, false), (ModelState::Current, false)];
        annotate(&mut raw, &states, Some("Example-Small-2B")).unwrap();
        assert_eq!(raw["models"].as_array().unwrap().len(), 1);

        let (mut raw, _) = parse(EXAMPLE).unwrap();
        let error = annotate(&mut raw, &states, Some("Nope")).unwrap_err();
        assert_eq!(error, "no profile for Nope");
    }

    #[test]
    fn the_query_maps_a_task_to_its_role_and_checks_the_words() {
        let (_, profiles) = parse(EXAMPLE).unwrap();

        let (role, prefer) = read_query(&profiles, Some("code-review"), None).unwrap();
        assert_eq!((role.as_str(), prefer), ("code reviewer", Prefer::Quality));
        let (_, prefer) = read_query(&profiles, Some("story"), Some("speed")).unwrap();
        assert_eq!(prefer, Prefer::Speed);

        let unknown = read_query(&profiles, Some("dance"), None).unwrap_err();
        assert!(
            unknown.contains("known tasks: agent-coding, classify"),
            "{unknown}"
        );
        assert!(read_query(&profiles, None, None)
            .unwrap_err()
            .contains("task is required"));
        assert!(read_query(&profiles, Some("story"), Some("cheap")).is_err());
    }

    #[test]
    fn the_reply_names_the_role_and_lists_both_groups() {
        let body = recommend_body(
            "story",
            "story writer",
            &json!("2026-12-19"),
            None,
            (Prefer::Time, &[]),
            &[],
            &[],
        );

        assert_eq!(body["role"], "story writer");
        assert_eq!(body["loaded"], Value::Null);
        assert_eq!(body["ranked"], json!([]));
        assert_eq!(body["configured"], true);
    }

    #[test]
    fn quality_is_the_default_when_the_file_has_an_order_and_time_when_not() {
        let (_, profiles) = parse(EXAMPLE).unwrap();
        let (_, prefer) = read_query(&profiles, Some("agent-coding"), None).unwrap();
        assert_eq!(prefer, Prefer::Quality);

        let text = EXAMPLE.replace("\"quality_order\"", "\"other\"");
        let (_, bare) = parse(&text).unwrap();
        let (_, prefer) = read_query(&bare, Some("agent-coding"), None).unwrap();
        assert_eq!(prefer, Prefer::Time);
        let error = read_query(&bare, Some("agent-coding"), Some("quality")).unwrap_err();
        assert!(error.contains("needs a quality order"), "{error}");
    }

    #[test]
    fn time_and_speed_can_still_be_asked_for() {
        let (_, profiles) = parse(EXAMPLE).unwrap();

        let (_, time) = read_query(&profiles, Some("agent-coding"), Some("time")).unwrap();
        let (_, speed) = read_query(&profiles, Some("agent-coding"), Some("speed")).unwrap();

        assert_eq!((time, speed), (Prefer::Time, Prefer::Speed));
    }

    fn ranked(model: &str) -> Ranked {
        Ranked {
            model: model.into(),
            rank: 1,
            typical_seconds: None,
            reply_tps: None,
            switch_cost_s: None,
            loaded: false,
            quality_rank: None,
            basis: None,
            notes: vec![],
        }
    }

    #[test]
    fn a_time_ranking_that_disagrees_with_the_curated_order_says_so() {
        let (_, profiles) = parse(EXAMPLE).unwrap();
        let order = profiles.order_for("coding agent");

        let body = recommend_body(
            "agent-coding",
            "coding agent",
            &json!("2026-12-19"),
            None,
            (Prefer::Time, order),
            &[ranked("Example-Small-2B"), ranked("Example-Big-30B")],
            &[],
        );

        assert_eq!(body["ordered_by"], "time");
        assert_eq!(body["curated_first"]["model"], "Example-Big-30B");
    }

    #[test]
    fn no_disagreement_is_reported_when_quality_or_the_first_choice_agrees() {
        let (_, profiles) = parse(EXAMPLE).unwrap();
        let order = profiles.order_for("coding agent");
        let both = [ranked("Example-Big-30B"), ranked("Example-Small-2B")];

        let by_quality = recommend_body(
            "agent-coding",
            "coding agent",
            &json!("d"),
            None,
            (Prefer::Quality, order),
            &both,
            &[],
        );
        let agreeing = recommend_body(
            "agent-coding",
            "coding agent",
            &json!("d"),
            None,
            (Prefer::Time, order),
            &both,
            &[],
        );

        assert_eq!(by_quality["ordered_by"], "quality");
        assert!(by_quality.get("curated_first").is_none());
        assert!(agreeing.get("curated_first").is_none());
    }
}
