//! `pmset`으로 시스템의 잠자기 방지를 바꾼다. 바꾸려면 root 권한이 필요하다.

use std::io;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::sensors;
use crate::lease::SleepSwitch;

/// 이보다 오래 걸리면 멈춘 것으로 본다.
const LIMIT: Duration = Duration::from_secs(5);

pub struct Pmset;

impl SleepSwitch for Pmset {
    fn sleep_disabled(&self) -> io::Result<bool> {
        sensors::sleep_disabled()
    }

    fn set_sleep_disabled(&mut self, on: bool) -> io::Result<()> {
        run(&["-a", "disablesleep", if on { "1" } else { "0" }])?;
        // 값이 조금 늦게 바뀔 수 있으니 잠시 기다린다. 끝내 안 바뀌면 부른 쪽이 알아챈다.
        let deadline = Instant::now() + Duration::from_secs(1);
        while self.sleep_disabled()? != on && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    fn sleep_now(&mut self) -> io::Result<()> {
        run(&["sleepnow"])
    }
}

/// 고정된 인자만 넘긴다. 받은 문자열을 넣지 않는다.
fn run(args: &[&'static str]) -> io::Result<()> {
    run_limited(Command::new("/usr/bin/pmset").args(args), LIMIT)
}

fn run_limited(command: &mut Command, limit: Duration) -> io::Result<()> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).spawn()?;
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "pmset이 응답하지 않음",
            ));
        }
        thread::sleep(Duration::from_millis(5));
    };
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("pmset 실패({status})")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hung_command_is_stopped() {
        let start = Instant::now();
        let result = run_limited(
            Command::new("/bin/sleep").arg("3"),
            Duration::from_millis(200),
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn exit_status_is_reported() {
        assert!(run_limited(&mut Command::new("/usr/bin/true"), LIMIT).is_ok());
        assert!(run_limited(&mut Command::new("/usr/bin/false"), LIMIT).is_err());
    }
}
