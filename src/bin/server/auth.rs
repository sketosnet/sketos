//! A bounded rolling window. Unrecognized usernames get the same behavior
//! as real names. No identifiers, credentials or network detail go to logs.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
const WINDOW: Duration = Duration::from_secs(60);
const PER_ACCOUNT: usize = 10;
const TOTAL: usize = 100;

#[derive(Default)]
pub(super) struct Throttle {
    failures: VecDeque<(Instant, String)>,
    last_notice: Option<Instant>,
}

impl Throttle {
    pub fn permit(&mut self, user: &str, now: Instant) -> bool {
        while self
            .failures
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) >= WINDOW)
        {
            self.failures.pop_front();
        }
        if self.failures.len() < TOTAL
            && self.failures.iter().filter(|(_, id)| id == user).count() < PER_ACCOUNT
        {
            return true;
        }
        if self
            .last_notice
            .is_none_or(|then| now.duration_since(then) >= WINDOW)
        {
            self.last_notice = Some(now);
            hearth::diagnostics::write(
                "server",
                "WARN",
                format_args!("Sketos sign-in rate limit reached"),
            );
        }
        false
    }
    pub fn failed(&mut self, user: &str, now: Instant) {
        if self.failures.len() < TOTAL {
            self.failures.push_back((now, user.into()));
        }
    }
    pub fn clear(&mut self, user: &str) {
        self.failures.retain(|(_, id)| id != user);
    }
}

#[test]
fn windows_are_independent_bounded_and_expire() {
    let mut gate = Throttle::default();
    let now = Instant::now();
    for _ in 0..PER_ACCOUNT {
        assert!(gate.permit("alex", now));
        gate.failed("alex", now);
    }
    assert!(!gate.permit("alex", now));
    assert!(gate.permit("bea", now));
    for n in PER_ACCOUNT..TOTAL {
        gate.failed(&n.to_string(), now);
    }
    assert!(!gate.permit("bea", now));
    assert!(gate.permit("alex", now + WINDOW));
    assert_eq!(gate.failures.len(), 0);
}
