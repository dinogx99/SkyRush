//! Just enough HTTP to speak with the engine on this computer (127.0.0.1).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How often a wait for the engine looks whether it is to end.
const GLANCE: Duration = Duration::from_millis(40);

pub struct Ask<'a> {
    pub port: u16,
    pub key: &'a str,
    pub path: &'a str,
    pub kind: &'a str,
    pub body: &'a [u8],
}

fn wait(e: &std::io::Error) -> bool {
    matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut)
}

/// Reads that end when `stop` is set.
struct Watched<'a> {
    from: TcpStream,
    stop: &'a AtomicBool,
}

impl Read for Watched<'_> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return Err(std::io::Error::other("stopped"));
            }
            match self.from.read(to) {
                Err(e) if wait(&e) => continue,
                r => return r,
            }
        }
    }
}

/// Send, and give every piece of the answer's body to `got` as it comes;
/// `false` from it ends the talk, and with it the engine's work.
pub fn ask(a: &Ask, stop: &AtomicBool, got: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), String> {
    let err = |e: std::io::Error| format!("the engine did not answer: {e}");
    let to = SocketAddr::from(([127, 0, 0, 1], a.port));
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(2)).map_err(err)?;
    s.set_nodelay(true).ok();
    let method = if a.body.is_empty() { "GET" } else { "POST" };
    let head = format!(
        "{method} {} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        a.path, a.key, a.kind, a.body.len()
    );
    s.write_all(&[head.as_bytes(), a.body].concat()).map_err(err)?;
    s.set_read_timeout(Some(GLANCE)).map_err(err)?;
    let mut r = BufReader::new(Watched { from: s, stop });
    let mut line = String::new();
    r.read_line(&mut line).map_err(err)?;
    let code: u16 = line.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let (mut chunked, mut length) = (false, None);
    loop {
        line.clear();
        r.read_line(&mut line).map_err(err)?;
        let l = line.trim().to_lowercase();
        if l.is_empty() {
            break;
        }
        chunked |= l.starts_with("transfer-encoding:") && l.contains("chunked");
        if let Some(n) = l.strip_prefix("content-length:") {
            length = n.trim().parse::<usize>().ok();
        }
    }
    let mut bad = Vec::new();
    let mut give = |b: &[u8]| {
        if code == 200 {
            return got(b);
        }
        bad.extend_from_slice(b);
        true
    };
    if chunked {
        loop {
            line.clear();
            r.read_line(&mut line).map_err(err)?;
            let n = usize::from_str_radix(line.trim().split(';').next().unwrap_or(""), 16).map_err(|_| "a broken answer")?;
            if n == 0 {
                break;
            }
            let mut b = vec![0; n + 2];
            r.read_exact(&mut b).map_err(err)?;
            if !give(&b[..n]) {
                return Ok(());
            }
        }
    } else {
        let mut b = Vec::new();
        match length {
            Some(n) => {
                b.resize(n, 0);
                r.read_exact(&mut b).map_err(err)?;
            }
            None => {
                r.read_to_end(&mut b).map_err(err)?;
            }
        }
        give(&b);
    }
    if code == 200 { Ok(()) } else { Err(format!("engine {code}: {}", String::from_utf8_lossy(&bad).chars().take(300).collect::<String>())) }
}

/// The whole answer as text.
pub fn whole(a: &Ask, stop: &AtomicBool) -> Result<String, String> {
    let mut out = Vec::new();
    ask(a, stop, &mut |b| {
        out.extend_from_slice(b);
        true
    })?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

pub fn base64(b: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn letters_for_bytes() {
        assert_eq!((base64(b"Man"), base64(b"Ma"), base64(b"M"), base64(b"")), ("TWFu".into(), "TWE=".into(), "TQ==".into(), "".into()));
    }

    fn answers(with: &'static [u8], stay: bool) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0; 4096]);
            s.write_all(with).unwrap();
            if stay {
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        port
    }

    #[test]
    fn pieces_come_as_they_are_written_and_a_stop_ends_it() {
        let go = AtomicBool::new(false);
        let a = |port| Ask { port, key: "k", path: "/", kind: "text/plain", body: b"x" };
        let port = answers(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n", false);
        assert_eq!(whole(&a(port), &go).unwrap(), "abcde");
        let port = answers(b"HTTP/1.1 400 Bad\r\nContent-Length: 4\r\n\r\nroom", false);
        assert_eq!(whole(&a(port), &go).unwrap_err(), "engine 400: room");
        let port = answers(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n", true);
        let t = std::time::Instant::now();
        assert!(ask(&a(port), &go, &mut |_| { go.store(true, Ordering::SeqCst); true }).is_err());
        assert!(t.elapsed() < Duration::from_secs(1));
    }
}
