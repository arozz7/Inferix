//! Shaping the replies of the profile routes. Pure functions; the routes do the I/O.

use serde_json::{json, Value};

use super::recommend::{Excluded, ModelState, Prefer, Ranked};
use super::types::Profiles;

/// The word a client sees for a model's state.
pub fn state_name(state: &ModelState) -> &'static str {
    match state {
        ModelState::Current => "current",
        ModelState::Stale(_) => "stale",
        ModelState::Untested => "untested",
        ModelState::NotInConfig => "not_in_config",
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
        if let ModelState::Stale(why) = state {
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
    let prefer = match prefer.unwrap_or("time") {
        "time" => Prefer::Time,
        "speed" => Prefer::Speed,
        other => return Err(format!("prefer must be time or speed, not {other:?}")),
    };
    Ok((role.clone(), prefer))
}

/// The body of a `recommend` reply.
pub fn recommend_body(
    task: &str,
    role: &str,
    generated: &Value,
    loaded: Option<&str>,
    ranked: &[Ranked],
    excluded: &[Excluded],
) -> Value {
    json!({
        "configured": true,
        "task": task,
        "role": role,
        "profiles_generated": generated,
        "loaded": loaded,
        "ranked": ranked,
        "excluded": excluded,
    })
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
        assert_eq!((role.as_str(), prefer), ("code reviewer", Prefer::Time));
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
            &[],
            &[],
        );

        assert_eq!(body["role"], "story writer");
        assert_eq!(body["loaded"], Value::Null);
        assert_eq!(body["ranked"], json!([]));
        assert_eq!(body["configured"], true);
    }
}
