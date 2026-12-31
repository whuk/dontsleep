//! 맥을 깨워 둘지 정하는 규칙. OS 코드는 넣지 않는다.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thermal {
    Ok,
    Serious,
    Critical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Ac,
    /// 배터리로 동작 중이며 남은 양(%).
    Battery(u8),
}

#[derive(Clone, Copy, Debug)]
pub struct Inputs {
    pub wanted: bool,
    /// 배터리가 이 값(%)에 닿으면 잠자기를 허용한다.
    pub min_battery: u8,
    pub lid_closed: bool,
    pub power: Power,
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
    hot: bool,
    slept: bool,
}

impl Policy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn step(&mut self, input: Inputs) -> Decision {
        self.hot = match input.thermal {
            Thermal::Critical => true,
            Thermal::Serious => self.hot,
            Thermal::Ok => false,
        };
        if !input.wanted {
            self.slept = false;
            return Decision::Release;
        }
        let low = matches!(input.power, Power::Battery(left) if left <= input.min_battery);
        if !self.hot && !low {
            self.slept = false;
            return Decision::Hold;
        }
        if input.lid_closed && !self.slept {
            self.slept = true;
            return Decision::ReleaseAndSleep;
        }
        Decision::Release
    }

    /// 과열로 해제된 상태인지.
    pub fn is_hot(&self) -> bool {
        self.hot
    }
}

#[cfg(test)]
mod tests {
    use super::Decision::*;
    use super::Power::*;
    use super::*;

    const CLOSED: bool = true;
    const OPEN: bool = false;

    fn on(lid_closed: bool, power: Power) -> Inputs {
        Inputs {
            wanted: true,
            min_battery: 20,
            lid_closed,
            power,
            thermal: Thermal::Ok,
        }
    }

    fn hot(lid_closed: bool, thermal: Thermal) -> Inputs {
        Inputs {
            thermal,
            ..on(lid_closed, Ac)
        }
    }

    /// (입력, 기대값)을 순서대로 확인한다.
    fn run(steps: &[(Inputs, Decision)]) {
        let mut policy = Policy::new();
        for (i, (input, want)) in steps.iter().enumerate() {
            assert_eq!(policy.step(*input), *want, "step {i}");
        }
    }

    #[test]
    fn off_releases() {
        let off = Inputs {
            wanted: false,
            ..on(CLOSED, Ac)
        };
        run(&[(off, Release)]);
    }

    #[test]
    fn on_ac_holds() {
        run(&[(on(CLOSED, Ac), Hold), (on(OPEN, Ac), Hold)]);
    }

    #[test]
    fn battery_holds_until_limit_then_sleeps_once() {
        run(&[
            (on(CLOSED, Battery(80)), Hold),
            (on(CLOSED, Battery(21)), Hold),
            (on(CLOSED, Battery(20)), ReleaseAndSleep),
            (on(CLOSED, Battery(20)), Release),
            (on(CLOSED, Battery(19)), Release),
        ]);
    }

    #[test]
    fn limit_follows_setting() {
        for limit in [5, 10, 15, 20] {
            let at = |percent| Inputs {
                min_battery: limit,
                ..on(CLOSED, Battery(percent))
            };
            run(&[(at(limit + 1), Hold), (at(limit), ReleaseAndSleep)]);
        }
    }

    #[test]
    fn low_battery_with_lid_open_only_releases() {
        run(&[(on(OPEN, Battery(20)), Release)]);
    }

    #[test]
    fn closing_lid_on_low_battery_sleeps() {
        run(&[
            (on(OPEN, Battery(15)), Release),
            (on(CLOSED, Battery(15)), ReleaseAndSleep),
        ]);
    }

    #[test]
    fn plugging_in_holds_again() {
        run(&[
            (on(CLOSED, Battery(20)), ReleaseAndSleep),
            (on(CLOSED, Ac), Hold),
            (on(CLOSED, Battery(20)), ReleaseAndSleep),
        ]);
    }

    #[test]
    fn lowering_limit_holds_again() {
        let lowered = Inputs {
            min_battery: 10,
            ..on(OPEN, Battery(18))
        };
        run(&[(on(OPEN, Battery(18)), Release), (lowered, Hold)]);
    }

    #[test]
    fn critical_heat_releases_now() {
        run(&[
            (hot(CLOSED, Thermal::Critical), ReleaseAndSleep),
            (hot(CLOSED, Thermal::Critical), Release),
        ]);
        run(&[(hot(OPEN, Thermal::Critical), Release)]);
    }

    #[test]
    fn heat_latches_until_ok() {
        run(&[
            (hot(OPEN, Thermal::Critical), Release),
            (hot(OPEN, Thermal::Serious), Release),
            (hot(OPEN, Thermal::Ok), Hold),
        ]);
    }

    #[test]
    fn serious_heat_alone_holds() {
        run(&[(hot(CLOSED, Thermal::Serious), Hold)]);
    }
}
