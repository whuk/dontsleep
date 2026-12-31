//! 앱과 도우미가 주고받는 말. 한 연결에 한 줄 요청, 한 줄 응답.

pub const SOCKET: &str = "/var/run/dontsleep.sock";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Hold,
    Release,
    Sleep,
    Status,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Response {
    Held,
    Released,
    Err(String),
}

impl Request {
    pub fn parse(line: &str) -> Option<Self> {
        match line.strip_suffix('\n').unwrap_or(line) {
            "HOLD" => Some(Self::Hold),
            "RELEASE" => Some(Self::Release),
            "SLEEP" => Some(Self::Sleep),
            "STATUS" => Some(Self::Status),
            _ => None,
        }
    }

    pub fn to_line(&self) -> String {
        match self {
            Self::Hold => "HOLD\n",
            Self::Release => "RELEASE\n",
            Self::Sleep => "SLEEP\n",
            Self::Status => "STATUS\n",
        }
        .into()
    }
}

impl Response {
    pub fn parse(line: &str) -> Option<Self> {
        match line.strip_suffix('\n').unwrap_or(line) {
            "OK held" => Some(Self::Held),
            "OK released" => Some(Self::Released),
            other => other.strip_prefix("ERR ").map(|why| Self::Err(why.into())),
        }
    }

    pub fn to_line(&self) -> String {
        match self {
            Self::Held => "OK held\n".into(),
            Self::Released => "OK released\n".into(),
            Self::Err(why) => format!("ERR {}\n", why.replace('\n', " ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_have_fixed_lines() {
        for (req, line) in [
            (Request::Hold, "HOLD\n"),
            (Request::Release, "RELEASE\n"),
            (Request::Sleep, "SLEEP\n"),
            (Request::Status, "STATUS\n"),
        ] {
            assert_eq!(req.to_line(), line);
            assert_eq!(Request::parse(line), Some(req));
        }
    }

    #[test]
    fn parse_rejects_unknown() {
        for line in ["HOLD; rm", "hold", "", "HOLD\nRELEASE\n"] {
            assert_eq!(Request::parse(line), None, "{line:?}");
        }
    }

    #[test]
    fn responses_have_fixed_lines() {
        for (res, line) in [
            (Response::Held, "OK held\n"),
            (Response::Released, "OK released\n"),
            (Response::Err("권한 없음".into()), "ERR 권한 없음\n"),
        ] {
            assert_eq!(res.to_line(), line);
            assert_eq!(Response::parse(line), Some(res));
        }
        assert_eq!(Response::parse("nonsense\n"), None);
    }

    #[test]
    fn error_text_stays_on_one_line() {
        assert_eq!(Response::Err("a\nb".into()).to_line(), "ERR a b\n");
    }
}
