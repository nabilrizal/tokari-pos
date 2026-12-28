//! Follows a job in the Windows queue, since accepting it is not printing it.

use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Graphics::Printing::{
    JOB_STATUS_BLOCKED_DEVQ, JOB_STATUS_COMPLETE, JOB_STATUS_ERROR, JOB_STATUS_OFFLINE,
    JOB_STATUS_PAPEROUT, JOB_STATUS_PRINTED, JOB_STATUS_PRINTING, JOB_STATUS_USER_INTERVENTION,
};

pub(crate) struct Patience {
    pub step: Duration,
    /// How long a problem must last, so a passing one is not reported.
    pub blocked: Duration,
    /// For a job the printer has not started on.
    pub idle: Duration,
    /// For a job it is working on. A network printer can take nine seconds to
    /// report that it failed.
    pub total: Duration,
    /// Windows can record a failure just after the job leaves the queue.
    pub settle: Duration,
}

pub(crate) const PATIENCE: Patience = Patience {
    step: Duration::from_millis(200),
    blocked: Duration::from_secs(2),
    idle: Duration::from_secs(10),
    total: Duration::from_secs(30),
    settle: Duration::from_secs(1),
};

fn blocked(status: u32) -> Option<&'static str> {
    [
        (JOB_STATUS_PAPEROUT, "kertas habis"),
        (JOB_STATUS_OFFLINE, "printer mati atau tidak tersambung"),
        (JOB_STATUS_USER_INTERVENTION, "printer perlu diperiksa"),
        (JOB_STATUS_ERROR, "printer bermasalah"),
        (JOB_STATUS_BLOCKED_DEVQ, "printer bermasalah"),
    ]
    .into_iter()
    .find_map(|(flag, reason)| (status & flag != 0).then_some(reason))
}

/// `status` gives the job's flags, or `None` once it has left the queue.
/// `failure` gives what Windows recorded as the reason a job failed.
pub(crate) fn watch(
    patience: &Patience,
    mut status: impl FnMut() -> Option<u32>,
    mut failure: impl FnMut() -> Option<String>,
) -> Result<(), String> {
    let queued = |reason| format!("{reason}, struk masih di antrean Windows dan bisa keluar nanti");
    let start = Instant::now();
    let mut trouble: Option<Instant> = None;
    loop {
        let now = status();
        let done = |s: u32| s & (JOB_STATUS_COMPLETE | JOB_STATUS_PRINTED) != 0;
        let Some(flags) = now.filter(|s| !done(*s)) else {
            break;
        };
        match blocked(flags) {
            Some(reason) => {
                let since = *trouble.get_or_insert_with(Instant::now);
                if since.elapsed() >= patience.blocked {
                    return Err(failure().unwrap_or_else(|| queued(reason)));
                }
            }
            None => trouble = None,
        }
        let printing = flags & JOB_STATUS_PRINTING != 0;
        let limit = if printing {
            patience.total
        } else {
            patience.idle
        };
        if start.elapsed() >= limit {
            return match failure() {
                Some(reason) => Err(reason),
                // A slow printer that is at work is not a failure.
                None if printing => Ok(()),
                None => Err(queued("printer belum memproses")),
            };
        }
        sleep(patience.step);
    }
    let end = Instant::now();
    loop {
        if let Some(reason) = failure() {
            return Err(reason);
        }
        if end.elapsed() >= patience.settle {
            return Ok(());
        }
        sleep(patience.step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUICK: Patience = Patience {
        step: Duration::from_millis(1),
        blocked: Duration::from_millis(20),
        idle: Duration::from_millis(40),
        total: Duration::from_millis(160),
        settle: Duration::from_millis(10),
    };

    #[test]
    fn a_job_that_leaves_the_queue_is_printed() {
        let mut left = 3;
        let status = || {
            left -= 1;
            (left > 0).then_some(JOB_STATUS_PRINTING)
        };
        assert_eq!(watch(&QUICK, status, || None), Ok(()));
    }

    #[test]
    fn a_complete_job_that_windows_recorded_as_failed_is_a_failure() {
        // The record arrives a moment after the status.
        let mut looks = 0;
        let failure = || {
            looks += 1;
            (looks > 3).then(|| "gagal".to_string())
        };
        let result = watch(&QUICK, || Some(JOB_STATUS_COMPLETE), failure);
        assert_eq!(result, Err("gagal".into()));
    }

    #[test]
    fn lasting_trouble_is_reported_and_passing_trouble_is_not() {
        let error = watch(&QUICK, || Some(JOB_STATUS_PAPEROUT), || None).unwrap_err();
        assert!(error.starts_with("kertas habis"), "{error}");

        let mut looks = 0;
        let status = || {
            looks += 1;
            match looks {
                1 => Some(JOB_STATUS_OFFLINE),
                _ => None,
            }
        };
        assert_eq!(watch(&QUICK, status, || None), Ok(()));
    }

    #[test]
    fn a_failure_that_comes_late_is_still_seen() {
        let start = Instant::now();
        let late = || start.elapsed() > QUICK.idle * 2;
        let status = || {
            Some(if late() {
                JOB_STATUS_COMPLETE
            } else {
                JOB_STATUS_PRINTING
            })
        };
        let result = watch(&QUICK, status, || late().then(|| "gagal".into()));
        assert_eq!(result, Err("gagal".into()));
    }

    #[test]
    fn only_an_idle_job_is_reported_when_time_runs_out() {
        assert_eq!(watch(&QUICK, || Some(JOB_STATUS_PRINTING), || None), Ok(()));
        let error = watch(&QUICK, || Some(0), || None).unwrap_err();
        assert!(error.contains("antrean"), "{error}");
    }
}
