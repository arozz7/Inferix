use super::*;
use crate::server::profiles::types::parse;

const EXAMPLE: &str = include_str!("../../../docs/model-profiles.example.json");

fn profiles() -> Profiles {
    parse(EXAMPLE).unwrap().1
}

fn query(role: &str) -> Query<'_> {
    Query {
        role,
        context: None,
        max_load_s: None,
        prefer: Prefer::Time,
        order: &[],
    }
}

fn all<'a>(profiles: &'a Profiles, loaded: Option<&str>) -> Vec<Candidate<'a>> {
    profiles
        .models
        .iter()
        .map(|profile| Candidate {
            profile,
            state: ModelState::Current,
            loaded: loaded == Some(profile.name.as_str()),
        })
        .collect()
}

fn names(ranked: &[Ranked]) -> Vec<&str> {
    ranked.iter().map(|r| r.model.as_str()).collect()
}

#[test]
fn only_models_fit_for_the_role_qualify_and_the_rest_say_why() {
    let p = profiles();

    let (ranked, excluded) = recommend(&query("code reviewer"), &p, &all(&p, None));

    assert_eq!(names(&ranked), ["Example-Big-30B"]);
    assert_eq!(ranked[0].rank, 1);
    assert_eq!(excluded.len(), 1);
    assert_eq!(excluded[0].model, "Example-Small-2B");
    assert!(
        excluded[0].reason.contains("not fully tested"),
        "{excluded:?}"
    );
}

#[test]
fn a_role_with_a_weak_job_is_excluded_as_not_fit() {
    let mut p = profiles();
    p.models[1].roles.fit.retain(|r| r != "coding agent");
    p.models[1].roles.not_fit.push("coding agent".into());

    let (ranked, excluded) = recommend(&query("coding agent"), &p, &all(&p, None));

    assert_eq!(names(&ranked), ["Example-Big-30B"]);
    assert!(
        excluded[0].reason.contains("weak or unsettled"),
        "{excluded:?}"
    );
}

#[test]
fn time_prefers_the_quicker_models_and_speed_the_faster_replier() {
    let p = profiles();

    let (by_time, _) = recommend(&query("fast sub-agent"), &p, &all(&p, None));
    let by_speed = Query {
        prefer: Prefer::Speed,
        ..query("fast sub-agent")
    };
    let (fastest, _) = recommend(&by_speed, &p, &all(&p, None));

    assert_eq!(names(&by_time), ["Example-Small-2B", "Example-Big-30B"]);
    assert_eq!(names(&fastest), ["Example-Small-2B", "Example-Big-30B"]);
    assert!(by_time[0].typical_seconds.unwrap() < by_time[1].typical_seconds.unwrap());
}

#[test]
fn typical_seconds_averages_only_the_jobs_of_the_role() {
    let p = profiles();

    let (ranked, _) = recommend(&query("fast sub-agent"), &p, &all(&p, None));

    // Big: format 6.0 and triage 2.2 seconds.
    let big = ranked
        .iter()
        .find(|r| r.model == "Example-Big-30B")
        .unwrap();
    assert!((big.typical_seconds.unwrap() - 4.1).abs() < 1e-9);
}

#[test]
fn stale_untested_and_unconfigured_models_never_qualify() {
    let p = profiles();
    let mut candidates = all(&p, None);
    candidates[0].state = ModelState::Stale("m.gguf is 5 bytes, tested at 9".into());
    candidates[1].state = ModelState::NotInConfig;

    let (ranked, excluded) = recommend(&query("coding agent"), &p, &candidates);

    assert!(ranked.is_empty());
    assert!(
        excluded[0].reason.starts_with("profile is stale"),
        "{excluded:?}"
    );
    assert!(excluded[1].reason.contains("config"), "{excluded:?}");
}

#[test]
fn the_context_asked_for_must_have_been_tested() {
    let p = profiles();
    let long = Query {
        context: Some(300_000),
        ..query("coding agent")
    };

    let (ranked, excluded) = recommend(&long, &p, &all(&p, None));

    assert!(ranked.is_empty());
    assert!(
        excluded[0].reason.contains("196608 tokens of context"),
        "{excluded:?}"
    );
}

#[test]
fn loading_cost_is_zero_for_the_loaded_model_and_can_exclude_others() {
    let p = profiles();
    let quick = Query {
        max_load_s: Some(20.0),
        ..query("coding agent")
    };

    let (ranked, excluded) = recommend(&quick, &p, &all(&p, Some("Example-Big-30B")));

    // Big loads in 41 s but is loaded now; Small loads in 8 s.
    assert_eq!(names(&ranked), ["Example-Small-2B", "Example-Big-30B"]);
    let big = ranked.iter().find(|r| r.loaded).unwrap();
    assert_eq!(big.switch_cost_s, Some(0.0));
    assert!(excluded.is_empty());

    let (ranked, excluded) = recommend(&quick, &p, &all(&p, None));
    assert_eq!(names(&ranked), ["Example-Small-2B"]);
    assert!(excluded[0].reason.contains("41 s to load"), "{excluded:?}");
}

#[test]
fn a_rules_only_role_carries_a_note() {
    let p = profiles();

    let (ranked, _) = recommend(&query("story writer"), &p, &all(&p, None));

    assert_eq!(names(&ranked), ["Example-Big-30B"]);
    assert!(
        ranked[0].notes[0].contains("automatic rule checks"),
        "{ranked:?}"
    );
}

#[test]
fn missing_figures_sort_last_and_ties_go_by_name() {
    let mut p = profiles();
    p.models[0].jobs.clear();
    p.models[1].roles.fit.push("agent safety".into());
    p.models[0].roles.fit.push("agent safety".into());

    let (ranked, _) = recommend(&query("agent safety"), &p, &all(&p, None));

    // Small has no injection job, Big has none either now: both None, so by name.
    assert_eq!(names(&ranked), ["Example-Big-30B", "Example-Small-2B"]);
}

#[test]
fn file_state_compares_sizes_with_the_files_on_disk() {
    let p = profiles();
    let mut profile = p.models[1].clone();
    let name = profile.files[0].name.clone();
    let wanted = profile.files[0].size_bytes;

    let missing = file_state(&profile, |_| None);
    let wrong = file_state(&profile, |_| Some(5));
    let same = file_state(&profile, |n| (n == name).then_some(wanted));
    profile.status = "untested".into();
    let untested = file_state(&profile, |_| Some(wanted));

    assert!(matches!(missing, ModelState::Stale(why) if why.contains("missing")));
    assert!(matches!(wrong, ModelState::Stale(why) if why.contains("5 bytes")));
    assert_eq!(same, ModelState::Current);
    assert_eq!(untested, ModelState::Untested);
}

#[test]
fn quality_follows_the_curated_order_not_the_time() {
    let p = profiles();
    let order = p.order_for("coding agent");
    let ask = Query {
        prefer: Prefer::Quality,
        order,
        ..query("coding agent")
    };

    let (ranked, _) = recommend(&ask, &p, &all(&p, None));
    let (by_time, _) = recommend(&query("coding agent"), &p, &all(&p, None));

    assert_eq!(names(&ranked), ["Example-Big-30B", "Example-Small-2B"]);
    assert_eq!(names(&by_time), ["Example-Small-2B", "Example-Big-30B"]);
    assert_eq!(ranked[0].quality_rank, Some(1));
    assert!(ranked[0].basis.as_deref().unwrap().contains("larger model"));
    assert!(ranked[1].notes.contains(&"Fast but weak".to_string()));
}

#[test]
fn a_model_missing_from_the_curated_order_comes_last_and_says_so() {
    let p = profiles();
    let order = &p.order_for("coding agent")[..1];
    let ask = Query {
        prefer: Prefer::Quality,
        order,
        ..query("coding agent")
    };

    let (ranked, _) = recommend(&ask, &p, &all(&p, None));

    assert_eq!(names(&ranked), ["Example-Big-30B", "Example-Small-2B"]);
    assert_eq!(ranked[1].quality_rank, None);
    assert!(ranked[1]
        .notes
        .contains(&"not in the curated quality order".to_string()));
}

#[test]
fn a_model_that_cannot_start_is_excluded_with_the_reason() {
    let p = profiles();
    let mut candidates = all(&p, None);
    candidates[0].state = ModelState::Unavailable("drafter file d.gguf not found".into());

    let (ranked, excluded) = recommend(&query("coding agent"), &p, &candidates);

    assert_eq!(names(&ranked), ["Example-Small-2B"]);
    assert_eq!(
        excluded[0].reason,
        "unavailable: drafter file d.gguf not found"
    );
}
