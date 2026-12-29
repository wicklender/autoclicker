//! Click timing: validation, the jitter table and timer slack.
//! Every value here is in microseconds.

use std::{fmt, io, time::Duration};

use rand::SeedableRng;
use rand_distr::Distribution;

/// Shortest allowed press-to-press cycle (interval + hold), so that a typo
/// cannot flood the system with events.
pub const MIN_CYCLE_US: u64 = 100;
/// Default delay after release, before the next press.
pub const DEFAULT_INTERVAL_US: u64 = 25_000;
pub const JITTER_TABLE_SIZE: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimingError {
    CycleTooShort { interval_us: u64, hold_us: u64 },
    JitterWithZeroInterval,
    JitterOutOfRange,
}

impl fmt::Display for TimingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::CycleTooShort {
                interval_us,
                hold_us,
            } => write!(
                f,
                "interval ({interval_us} µs) + hold ({hold_us} µs) must be at least \
                 {MIN_CYCLE_US} µs (values are microseconds, not milliseconds)"
            ),
            Self::JitterWithZeroInterval => {
                f.write_str("jitter needs a non-zero interval: raise the interval or set jitter to 0")
            }
            Self::JitterOutOfRange => f.write_str("jitter is out of range for this interval"),
        }
    }
}

impl std::error::Error for TimingError {}

pub fn validate(interval_us: u64, hold_us: u64, jitter_us: u64) -> Result<(), TimingError> {
    if jitter_us != 0 && interval_us == 0 {
        return Err(TimingError::JitterWithZeroInterval);
    }
    if interval_us.saturating_add(hold_us) < MIN_CYCLE_US {
        return Err(TimingError::CycleTooShort {
            interval_us,
            hold_us,
        });
    }
    Ok(())
}

/// The delay after each release.
pub enum Cooldown {
    Static(Duration),
    Jitter(Box<[Duration; JITTER_TABLE_SIZE]>),
}

impl Cooldown {
    /// With jitter, samples follow a gamma distribution with mean
    /// `interval_us` and standard deviation `jitter_us`, raised where needed so
    /// that sample + hold is never below [`MIN_CYCLE_US`].
    pub fn new(interval_us: u64, hold_us: u64, jitter_us: u64) -> Result<Self, TimingError> {
        validate(interval_us, hold_us, jitter_us)?;

        if jitter_us == 0 {
            return Ok(Self::Static(Duration::from_micros(interval_us)));
        }

        let mean = interval_us as f64;
        let deviation = jitter_us as f64;
        let ratio = mean / deviation;

        let gamma = rand_distr::Gamma::new(ratio * ratio, deviation / ratio)
            .map_err(|_| TimingError::JitterOutOfRange)?;
        let mut rng = rand::rngs::SmallRng::seed_from_u64(42);
        let shortest = MIN_CYCLE_US.saturating_sub(hold_us);

        let mut table = Box::new([Duration::ZERO; JITTER_TABLE_SIZE]);
        for slot in table.iter_mut() {
            let sample = gamma.sample(&mut rng) as u64;
            *slot = Duration::from_micros(sample.max(shortest));
        }

        Ok(Self::Jitter(table))
    }
}

/// Sets the calling thread's timer slack to 1 ns. The usual default of 50 µs
/// would otherwise be added to short sleeps. No busy-waiting is involved.
pub fn set_min_timer_slack() -> io::Result<()> {
    // The argument is in nanoseconds; 0 would mean "restore the default".
    let slack_ns: nix::libc::c_ulong = 1;
    // SAFETY: PR_SET_TIMERSLACK takes one integer and touches no memory.
    let result = unsafe { nix::libc::prctl(nix::libc::PR_SET_TIMERSLACK, slack_ns) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(interval_us: u64, hold_us: u64, jitter_us: u64) -> Vec<f64> {
        let Ok(Cooldown::Jitter(table)) = Cooldown::new(interval_us, hold_us, jitter_us) else {
            panic!("expected a jitter table");
        };
        table.iter().map(|d| d.as_micros() as f64).collect()
    }

    #[test]
    fn cycle_must_reach_the_minimum() {
        assert_eq!(validate(100, 0, 0), Ok(()));
        assert_eq!(validate(0, 100, 0), Ok(()));
        assert_eq!(validate(50, 50, 0), Ok(()));
        assert_eq!(validate(u64::MAX, u64::MAX, 0), Ok(()));
        assert!(validate(0, 0, 0).is_err());
        assert_eq!(
            validate(99, 0, 0),
            Err(TimingError::CycleTooShort {
                interval_us: 99,
                hold_us: 0
            })
        );
    }

    #[test]
    fn jitter_with_zero_interval_is_an_error() {
        assert_eq!(
            validate(0, 500, 1),
            Err(TimingError::JitterWithZeroInterval)
        );
        assert!(Cooldown::new(0, 500, 1).is_err());
    }

    #[test]
    fn without_jitter_the_interval_is_exact() {
        let Ok(Cooldown::Static(duration)) = Cooldown::new(25_000, 0, 0) else {
            panic!("expected a static cooldown");
        };
        assert_eq!(duration, Duration::from_micros(25_000));
    }

    #[test]
    fn jitter_mean_and_deviation_are_microseconds() {
        let samples = samples(25_000, 0, 2_000);
        let count = samples.len() as f64;
        let mean = samples.iter().sum::<f64>() / count;
        let variance = samples.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / count;
        let deviation = variance.sqrt();

        assert!((mean - 25_000.0).abs() < 500.0, "mean {mean}");
        assert!((deviation - 2_000.0).abs() < 200.0, "deviation {deviation}");
    }

    #[test]
    fn jitter_samples_respect_the_minimum_cycle() {
        assert!(samples(100, 0, 100).iter().all(|&s| s >= 100.0));

        let with_hold = samples(100, 60, 100);
        assert!(with_hold.iter().all(|&s| s >= 40.0));
        assert!(with_hold.iter().any(|&s| s < 100.0));
    }

    #[test]
    fn extreme_jitter_values_do_not_panic() {
        drop(Cooldown::new(100, 0, u64::MAX));
        drop(Cooldown::new(u64::MAX, 0, 1));
    }

    #[test]
    fn timer_slack_is_reduced_for_this_thread() {
        set_min_timer_slack().unwrap();
        // SAFETY: PR_GET_TIMERSLACK only returns a value.
        let slack = unsafe { nix::libc::prctl(nix::libc::PR_GET_TIMERSLACK) };
        assert_eq!(slack, 1);
    }
}
