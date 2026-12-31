//! 맥을 깨워 둘지 정하는 규칙. OS 코드는 넣지 않는다.

use std::time::{Duration, Instant};

/// 덮개가 닫힌 채 전원이 빠진 뒤 잠자기를 허용하기까지의 시간.
pub const GRACE: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thermal {
    Ok,
    Serious,
    Critical,
}

#[derive(Clone, Copy, Debug)]
pub struct Inputs {
    pub wanted: bool,
    pub lid_closed: bool,
    pub on_ac: bool,
    pub thermal: Thermal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Hold,
    Release,
    ReleaseAndSleep,
}

#[derive(Debug, Default)]
pub struct Policy {
    battery_since: Option<Instant>,
    hot: bool,
    slept: bool,
}

impl Policy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn step(&mut self, input: Inputs, now: Instant) -> Decision {
        self.hot = match input.thermal {
            Thermal::Critical => true,
            Thermal::Serious => self.hot,
            Thermal::Ok => false,
        };
        if !input.wanted {
            *self = Self {
                hot: self.hot,
                ..Self::default()
            };
            return Decision::Release;
        }
        if input.lid_closed && !input.on_ac {
            self.battery_since.get_or_insert(now);
        } else {
            self.battery_since = None;
        }

        let expired = self
            .battery_since
            .is_some_and(|since| now.duration_since(since) >= GRACE);
        if !self.hot && !expired {
            self.slept = false;
            return Decision::Hold;
        }
        if input.lid_closed && !self.slept {
            self.slept = true;
            return Decision::ReleaseAndSleep;
        }
        Decision::Release
    }

    /// 잠자기를 허용하기까지 남은 시간. 유예 중이 아니면 `None`.
    pub fn grace_left(&self, now: Instant) -> Option<Duration> {
        self.battery_since
            .map(|since| GRACE.saturating_sub(now.duration_since(since)))
    }

    /// 과열로 해제된 상태인지.
    pub fn is_hot(&self) -> bool {
        self.hot
    }
}

#[cfg(test)]
mod tests {
    use super::Decision::*;
    use super::*;

    fn inp(wanted: bool, lid_closed: bool, on_ac: bool) -> Inputs {
        Inputs {
            wanted,
            lid_closed,
            on_ac,
            thermal: Thermal::Ok,
        }
    }

    fn hot(lid_closed: bool, thermal: Thermal) -> Inputs {
        Inputs {
            thermal,
            ..inp(true, lid_closed, true)
        }
    }

    /// (초, 입력, 기대값) 순서대로 확인한다.
    fn run(steps: &[(u64, Inputs, Decision)]) {
        let start = Instant::now();
        let mut policy = Policy::new();
        for (i, (secs, input, want)) in steps.iter().enumerate() {
            let got = policy.step(*input, start + Duration::from_secs(*secs));
            assert_eq!(got, *want, "step {i} at {secs}s");
        }
    }

    fn bc() -> Inputs {
        inp(true, true, false)
    }

    #[test]
    fn off_releases() {
        run(&[(0, inp(false, true, true), Release)]);
    }

    #[test]
    fn on_ac_lid_closed_holds() {
        run(&[
            (0, inp(true, true, true), Hold),
            (100_000, inp(true, true, true), Hold),
        ]);
    }

    #[test]
    fn battery_lid_open_holds() {
        run(&[
            (0, inp(true, false, false), Hold),
            (100_000, inp(true, false, false), Hold),
        ]);
    }

    #[test]
    fn battery_lid_closed_sleeps_after_grace() {
        run(&[
            (0, bc(), Hold),
            (599, bc(), Hold),
            (600, bc(), ReleaseAndSleep),
            (605, bc(), Release),
        ]);
    }

    #[test]
    fn grace_restarts_after_ac_returns() {
        run(&[
            (0, bc(), Hold),
            (500, inp(true, true, true), Hold),
            (505, bc(), Hold),
            (1104, bc(), Hold),
            (1105, bc(), ReleaseAndSleep),
        ]);
    }

    #[test]
    fn opening_lid_cancels_grace() {
        run(&[
            (0, bc(), Hold),
            (500, inp(true, false, false), Hold),
            (505, bc(), Hold),
            (1104, bc(), Hold),
        ]);
    }

    #[test]
    fn ac_return_after_expiry_holds_again() {
        run(&[
            (0, bc(), Hold),
            (600, bc(), ReleaseAndSleep),
            (900, inp(true, true, true), Hold),
        ]);
    }

    #[test]
    fn critical_heat_releases_now() {
        run(&[
            (0, hot(true, Thermal::Critical), ReleaseAndSleep),
            (5, hot(true, Thermal::Critical), Release),
        ]);
        run(&[(0, hot(false, Thermal::Critical), Release)]);
    }

    #[test]
    fn heat_latches_until_ok() {
        run(&[
            (0, hot(false, Thermal::Critical), Release),
            (5, hot(false, Thermal::Serious), Release),
            (10, hot(false, Thermal::Ok), Hold),
        ]);
    }

    #[test]
    fn serious_heat_alone_holds() {
        run(&[(0, hot(true, Thermal::Serious), Hold)]);
    }

    #[test]
    fn switching_off_forgets_grace() {
        run(&[
            (0, bc(), Hold),
            (300, inp(false, true, false), Release),
            (400, bc(), Hold),
            (999, bc(), Hold),
            (1000, bc(), ReleaseAndSleep),
        ]);
    }

    #[test]
    fn grace_left_counts_down() {
        let start = Instant::now();
        let mut policy = Policy::new();
        policy.step(inp(true, true, true), start);
        assert_eq!(policy.grace_left(start), None);
        policy.step(bc(), start);
        assert_eq!(
            policy.grace_left(start + Duration::from_secs(60)),
            Some(Duration::from_secs(540))
        );
        assert_eq!(
            policy.grace_left(start + Duration::from_secs(700)),
            Some(Duration::ZERO)
        );
    }
}
