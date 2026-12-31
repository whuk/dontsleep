//! 도우미에게 명령을 보낸다.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use crate::protocol::{Request, Response};

const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_REPLY: u64 = 1024;

pub fn send(socket: &Path, req: Request) -> io::Result<Response> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.write_all(req.to_line().as_bytes())?;

    let mut line = String::new();
    BufReader::new(stream.take(MAX_REPLY)).read_line(&mut line)?;
    Response::parse(&line)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "알 수 없는 도우미 응답"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn send_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s");
        let listener = UnixListener::bind(&path).unwrap();
        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&conn).read_line(&mut line).unwrap();
            conn.write_all(b"OK held\n").unwrap();
            line
        });
        assert_eq!(send(&path, Request::Hold).unwrap(), Response::Held);
        assert_eq!(server.join().unwrap(), "HOLD\n");
    }

    #[test]
    fn send_missing_socket_errors() {
        let dir = tempfile::tempdir().unwrap();
        assert!(send(&dir.path().join("none"), Request::Hold).is_err());
    }

    #[test]
    fn send_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s");
        let _listener = UnixListener::bind(&path).unwrap(); // 받기만 하고 답하지 않는다
        let start = Instant::now();
        assert!(send(&path, Request::Hold).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
