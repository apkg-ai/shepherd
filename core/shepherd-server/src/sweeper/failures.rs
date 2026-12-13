use std::time::Duration;

use tokio::time::Instant;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Report {
    Failed {
        code: &'static str,
        cause: Option<String>,
    },
    StillFailing {
        code: &'static str,
        cause: Option<String>,
        /// Failed sweeps since the previous line.
        failures: u64,
    },
    Recovered {
        failed_sweeps: u64,
    },
}

/// A failure logs at once; while the same code and cause repeat, one summary
/// per `summary_every` carries their count; recovery logs once (plan/13).
pub(super) struct SweepFailures {
    summary_every: Duration,
    streak: Option<Streak>,
}

struct Streak {
    code: &'static str,
    cause: Option<String>,
    last_line: Instant,
    unreported: u64,
    total: u64,
}

impl SweepFailures {
    pub(super) fn new(summary_every: Duration) -> Self {
        Self {
            summary_every,
            streak: None,
        }
    }

    pub(super) fn failed(
        &mut self,
        code: &'static str,
        cause: Option<String>,
        now: Instant,
    ) -> Option<Report> {
        match &mut self.streak {
            Some(streak) if streak.code == code && streak.cause == cause => {
                streak.total += 1;
                streak.unreported += 1;
                if now.duration_since(streak.last_line) < self.summary_every {
                    return None;
                }
                streak.last_line = now;
                Some(Report::StillFailing {
                    code,
                    cause,
                    failures: std::mem::take(&mut streak.unreported),
                })
            }
            streak => {
                let total = streak.as_ref().map_or(0, |previous| previous.total) + 1;
                *streak = Some(Streak {
                    code,
                    cause: cause.clone(),
                    last_line: now,
                    unreported: 0,
                    total,
                });
                Some(Report::Failed { code, cause })
            }
        }
    }

    pub(super) fn succeeded(&mut self) -> Option<Report> {
        let streak = self.streak.take()?;
        Some(Report::Recovered {
            failed_sweeps: streak.total,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Duration = Duration::from_secs(60);
    const TICK: Duration = Duration::from_secs(5);
    const CORRUPT: (&str, &str) = ("integrity_failure", "corrupt stored value");
    const LOCKED: (&str, &str) = ("storage_busy", "sqlite 5: database is locked");
    const POOL: (&str, &str) = ("storage_busy", "connection pool timed out");

    fn fail(
        log: &mut SweepFailures,
        (code, cause): (&'static str, &str),
        at: Instant,
    ) -> Option<Report> {
        log.failed(code, Some(cause.to_string()), at)
    }

    fn failed((code, cause): (&'static str, &str)) -> Option<Report> {
        Some(Report::Failed {
            code,
            cause: Some(cause.to_string()),
        })
    }

    fn still_failing((code, cause): (&'static str, &str), failures: u64) -> Option<Report> {
        Some(Report::StillFailing {
            code,
            cause: Some(cause.to_string()),
            failures,
        })
    }

    #[test]
    fn the_first_failure_logs_and_its_repeats_inside_the_window_do_not() {
        let start = Instant::now();
        let mut log = SweepFailures::new(WINDOW);
        assert_eq!(fail(&mut log, CORRUPT, start), failed(CORRUPT));
        for tick in 1..12 {
            assert_eq!(fail(&mut log, CORRUPT, start + TICK * tick), None);
        }
    }

    #[test]
    fn a_repeat_once_the_window_passes_logs_the_count_and_restarts_the_window() {
        let start = Instant::now();
        let mut log = SweepFailures::new(WINDOW);
        for tick in 0..12 {
            fail(&mut log, CORRUPT, start + TICK * tick);
        }
        assert_eq!(
            fail(&mut log, CORRUPT, start + WINDOW),
            still_failing(CORRUPT, 12)
        );
        assert_eq!(fail(&mut log, CORRUPT, start + WINDOW + TICK), None);
        assert_eq!(
            fail(&mut log, CORRUPT, start + WINDOW * 2),
            still_failing(CORRUPT, 2)
        );
    }

    #[test]
    fn a_changed_code_or_cause_logs_at_once_and_starts_its_own_window() {
        let start = Instant::now();
        let mut log = SweepFailures::new(WINDOW);
        fail(&mut log, CORRUPT, start);
        assert_eq!(fail(&mut log, LOCKED, start + TICK), failed(LOCKED));
        assert_eq!(fail(&mut log, POOL, start + TICK * 2), failed(POOL));
        assert_eq!(fail(&mut log, POOL, start + TICK * 3), None);
        assert_eq!(
            fail(&mut log, POOL, start + TICK * 2 + WINDOW),
            still_failing(POOL, 2)
        );
    }

    #[test]
    fn recovery_logs_the_outage_total_once() {
        let start = Instant::now();
        let mut log = SweepFailures::new(WINDOW);
        assert_eq!(log.succeeded(), None);
        fail(&mut log, CORRUPT, start);
        fail(&mut log, CORRUPT, start + TICK);
        fail(&mut log, LOCKED, start + TICK * 2);
        assert_eq!(
            log.succeeded(),
            Some(Report::Recovered { failed_sweeps: 3 })
        );
        assert_eq!(log.succeeded(), None);
        assert_eq!(fail(&mut log, CORRUPT, start + TICK * 3), failed(CORRUPT));
        assert_eq!(
            log.succeeded(),
            Some(Report::Recovered { failed_sweeps: 1 })
        );
    }
}
