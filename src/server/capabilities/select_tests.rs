use super::select::{choose, Prefer, Query, TOP};
use super::types::{parse, Entry};

const EXAMPLE: &str = include_str!("../../../docs/capability-profiles.example.json");

fn generate() -> Entry {
    parse(EXAMPLE).unwrap().capabilities["image.generate"].clone()
}

fn all(_: &str) -> bool {
    true
}

fn query(prefer: Prefer) -> Query<'static> {
    Query {
        licences: None,
        prefer,
        limit: TOP,
    }
}

fn names(ranked: &[super::select::Ranked]) -> Vec<&str> {
    ranked.iter().map(|r| r.model.as_str()).collect()
}

#[test]
fn quality_keeps_the_order_of_the_file_and_stops_at_three() {
    let (ranked, excluded) = choose(&generate(), &all, &query(Prefer::Quality));

    assert_eq!(
        names(&ranked),
        ["example-fast", "example-slow", "example-missing"]
    );
    assert_eq!(
        ranked.iter().map(|r| r.position).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!(excluded.is_empty());
}

#[test]
fn a_model_that_is_not_set_up_is_left_out_with_the_reason() {
    let set_up = |name: &str| name != "example-missing";

    let (ranked, excluded) = choose(&generate(), &set_up, &query(Prefer::Quality));

    assert_eq!(
        names(&ranked),
        ["example-fast", "example-slow", "example-fourth"]
    );
    assert_eq!(excluded.len(), 1);
    assert_eq!(excluded[0].model, "example-missing");
    assert_eq!(excluded[0].reason, "not set up on this server");
}

#[test]
fn a_licence_filter_keeps_only_the_listed_categories() {
    let wanted = ["commercial".to_string(), "conditional".to_string()];
    let ask = Query {
        licences: Some(&wanted),
        prefer: Prefer::Quality,
        limit: TOP,
    };

    let (ranked, excluded) = choose(&generate(), &all, &ask);

    assert_eq!(names(&ranked), ["example-fast", "example-missing"]);
    let reasons: Vec<_> = excluded.iter().map(|e| e.reason.as_str()).collect();
    assert_eq!(
        reasons,
        [
            "licence research-personal is not in commercial, conditional",
            "licence unknown is not in commercial, conditional"
        ]
    );
}

#[test]
fn speed_puts_the_quickest_first_and_unmeasured_models_last() {
    let (ranked, _) = choose(&generate(), &all, &query(Prefer::Speed));

    assert_eq!(
        names(&ranked),
        ["example-fast", "example-missing", "example-slow"]
    );
    // The file's own rank is kept beside the new position.
    assert_eq!(ranked[1].rank, 3);
    assert_eq!(ranked[1].position, 2);
}

#[test]
fn the_limit_can_be_lower_than_three() {
    let ask = Query {
        licences: None,
        prefer: Prefer::Quality,
        limit: 1,
    };

    let (ranked, _) = choose(&generate(), &all, &ask);

    assert_eq!(names(&ranked), ["example-fast"]);
}

#[test]
fn what_the_tests_found_is_carried_into_the_answer() {
    let (ranked, _) = choose(&generate(), &all, &query(Prefer::Quality));

    assert_eq!(ranked[0].seconds, Some(4.0));
    assert_eq!(ranked[0].strengths, ["fast"]);
    assert_eq!(ranked[0].settings.as_ref().unwrap()["steps"], 4);
    assert_eq!(ranked[1].caveats, ["not for commercial use"]);
}
