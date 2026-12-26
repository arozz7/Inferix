use std::time::Duration;

use super::hold::Hold;
use super::media::slot::Wait;

#[test]
fn running_jobs_say_how_many_and_ask_for_a_slow_retry() {
    let hold = Hold::from(Wait::Jobs(3));

    assert_eq!(hold.code(), "media_jobs_running");
    assert!(hold.message().contains("3 media jobs"));
    assert_eq!(hold.retry_after_secs(), 30);
    assert!(Hold::MediaJobs { jobs: 1 }
        .message()
        .contains("1 media job;"));
}

#[test]
fn the_quiet_period_counts_down_and_rounds_up() {
    let hold = Hold::from(Wait::Quiet(Duration::from_millis(41_200)));

    assert_eq!(hold, Hold::QuietPeriod { remaining_secs: 42 });
    assert_eq!(hold.code(), "waiting_for_quiet_period");
    assert!(hold.message().contains("about 42 s"));
    assert_eq!(hold.retry_after_secs(), 42);
}

#[test]
fn a_retry_never_asks_for_less_than_five_or_more_than_sixty_seconds() {
    assert_eq!(
        Hold::QuietPeriod { remaining_secs: 1 }.retry_after_secs(),
        5
    );
    assert_eq!(
        Hold::QuietPeriod {
            remaining_secs: 900
        }
        .retry_after_secs(),
        60
    );
}

#[test]
fn a_loading_model_is_named() {
    assert_eq!(Hold::ModelLoading.code(), "model_loading");
    assert_eq!(Hold::ModelLoading.retry_after_secs(), 15);
    assert!(Hold::ModelLoading.message().contains("loading"));
}
