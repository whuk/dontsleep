//! `pmset`으로 시스템의 잠자기 방지를 바꾼다. 바꾸려면 root 권한이 필요하다.

use std::io;
use std::process::{Command, Stdio};

use super::sensors;
use crate::lease::SleepSwitch;

pub struct Pmset;

impl SleepSwitch for Pmset {
    fn sleep_disabled(&self) -> io::Result<bool> {
        sensors::sleep_disabled()
    }

    fn set_sleep_disabled(&mut self, on: bool) -> io::Result<()> {
        run(&["-a", "disablesleep", if on { "1" } else { "0" }])
    }

    fn sleep_now(&mut self) -> io::Result<()> {
        run(&["sleepnow"])
    }
}

/// 고정된 인자만 넘긴다. 받은 문자열을 넣지 않는다.
fn run(args: &[&'static str]) -> io::Result<()> {
    let status = Command::new("/usr/bin/pmset")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("pmset 실패({status})")))
    }
}
