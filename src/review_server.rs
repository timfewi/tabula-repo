use crate::{json, operations, view, Error, Result, V};
use serde::Deserialize;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    time::{Duration, Instant},
};

const HEADER_LIMIT: usize = 8 * 1024;
const BODY_LIMIT: usize = 256 * 1024;
const IO_BUDGET: Duration = Duration::from_secs(3);
const JSON: &str = "application/json";
const SECURITY_HEADERS: &str = concat!(
    "Cache-Control: no-store\r\n",
    "Referrer-Policy: no-referrer\r\n",
    "X-Content-Type-Options: nosniff\r\n",
    "Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; ",
    "style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; ",
    "form-action 'none'; frame-ancestors 'none'\r\n",
);

pub(crate) struct ReviewServer {
    listener: TcpListener,
    host: String,
    origin: String,
    board_path: String,
    review_path: String,
}

impl ReviewServer {
    pub(crate) fn bind() -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| Error::new(format!("Cannot bind the local review server: {e}")))?;
        let mut secret = [0; 24];
        getrandom::fill(&mut secret)
            .map_err(|e| Error::new(format!("Cannot generate the review session token: {e}")))?;
        let token: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        let host = listener
            .local_addr()
            .map_err(|e| Error::new(format!("Cannot read the local review address: {e}")))?
            .to_string();
        Ok(Self {
            listener,
            origin: format!("http://{host}"),
            host,
            board_path: format!("/{token}/"),
            review_path: format!("/{token}/review"),
        })
    }

    pub(crate) fn url(&self) -> String {
        format!("{}{}", self.origin, self.board_path)
    }

    pub(crate) fn serve(self, root: &Path) -> Result<()> {
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => self.handle(root, stream),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(Error::new(format!("Local review server stopped: {e}"))),
            }
        }
    }

    fn handle(&self, root: &Path, mut stream: TcpStream) {
        let response = match self.read_request(&mut stream) {
            Ok(Request::Board) => match view::render_review(root) {
                Ok(html) => Response {
                    status: "200 OK",
                    content_type: "text/html; charset=utf-8",
                    body: html,
                },
                Err(error) => Response::error("422 Unprocessable Content", &error.message),
            },
            Ok(Request::Review(selection)) => {
                match operations::review_update(root, &selection.snapshot, &selection.ids) {
                    Ok(result) => Response::json("200 OK", result),
                    Err(error) => {
                        let status = if error.kind == "conflict" {
                            "409 Conflict"
                        } else {
                            "422 Unprocessable Content"
                        };
                        Response::error(status, &error.message)
                    }
                }
            }
            Err(refusal) => Response::error(refusal.status, refusal.message),
        };
        let _connection_write = response.send(&mut stream);
    }

    fn read_request(&self, stream: &mut TcpStream) -> RequestResult<Request> {
        let deadline = Instant::now() + IO_BUDGET;
        let mut buffer = [0; HEADER_LIMIT];
        let mut end = 0;
        let (header_end, length) = loop {
            if end == buffer.len() {
                return Err(HEADERS_TOO_LARGE);
            }
            end += read(stream, deadline, &mut buffer[end..])?;
            let mut headers = [httparse::EMPTY_HEADER; 32];
            let mut request = httparse::Request::new(&mut headers);
            let header_end = match request.parse(&buffer[..end]) {
                Ok(httparse::Status::Partial) => continue,
                Ok(httparse::Status::Complete(n)) => n,
                Err(httparse::Error::TooManyHeaders) => return Err(HEADERS_TOO_LARGE),
                Err(_) => return Err(BAD_REQUEST),
            };
            let length = self.authorize(&request)?;
            match length {
                None if end == header_end => return Ok(Request::Board),
                None => return Err(BAD_REQUEST),
                Some(n) => break (header_end, n),
            }
        };
        let received = &buffer[header_end..end];
        if received.len() > length {
            return Err(BAD_REQUEST);
        }
        let mut body = vec![0; length];
        body[..received.len()].copy_from_slice(received);
        let mut end = received.len();
        while end < body.len() {
            end += read(stream, deadline, &mut body[end..])?;
        }
        let invalid_selection = Rejection {
            status: "400 Bad Request",
            message: "Expected a JSON object with snapshot and ids.",
        };
        let first = body.iter().find(|byte| !byte.is_ascii_whitespace());
        if first != Some(&b'{') {
            return Err(invalid_selection);
        }
        let selection = serde_json::from_slice(&body).map_err(|_| invalid_selection)?;
        Ok(Request::Review(selection))
    }

    fn authorize(&self, request: &httparse::Request<'_, '_>) -> RequestResult<Option<usize>> {
        let headers: &[httparse::Header<'_>] = request.headers;
        if request.version != Some(1)
            || header(headers, "transfer-encoding")?.is_some()
            || header(headers, "expect")?.is_some()
        {
            return Err(BAD_REQUEST);
        }
        if header(headers, "host")? != Some(self.host.as_bytes()) {
            return Err(FORBIDDEN);
        }
        let length = header(headers, "content-length")?;
        let method = request.method.unwrap_or_default();
        let path = request.path.unwrap_or_default();
        if method == "GET" && path == self.board_path {
            return if matches!(length, None | Some(b"0")) {
                Ok(None)
            } else {
                Err(BAD_REQUEST)
            };
        }
        if method != "POST" || path != self.review_path {
            return Err(Rejection {
                status: "404 Not Found",
                message: "No such review route.",
            });
        }
        if header(headers, "origin")? != Some(self.origin.as_bytes()) {
            return Err(FORBIDDEN);
        }
        if !header(headers, "content-type")?
            .is_some_and(|value| value.eq_ignore_ascii_case(JSON.as_bytes()))
        {
            return Err(Rejection {
                status: "415 Unsupported Media Type",
                message: "Review requests require application/json.",
            });
        }
        let length = length.ok_or(Rejection {
            status: "411 Length Required",
            message: "Review requests require Content-Length.",
        })?;
        if length.is_empty() || !length.iter().all(u8::is_ascii_digit) {
            return Err(BAD_REQUEST);
        }
        let length = length.iter().fold(0usize, |n, digit| {
            n.saturating_mul(10).saturating_add((digit - b'0') as usize)
        });
        if length > BODY_LIMIT {
            return Err(Rejection {
                status: "413 Content Too Large",
                message: "Review request body is too large.",
            });
        }
        Ok(Some(length))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    snapshot: String,
    ids: Vec<String>,
}

enum Request {
    Board,
    Review(Selection),
}

#[derive(Clone, Copy)]
struct Rejection {
    status: &'static str,
    message: &'static str,
}

type RequestResult<T> = std::result::Result<T, Rejection>;

const BAD_REQUEST: Rejection = Rejection {
    status: "400 Bad Request",
    message: "Malformed review HTTP request.",
};
const FORBIDDEN: Rejection = Rejection {
    status: "403 Forbidden",
    message: "Review request is not from this local session.",
};
const HEADERS_TOO_LARGE: Rejection = Rejection {
    status: "431 Request Header Fields Too Large",
    message: "Review request headers are too large.",
};

fn header<'a>(headers: &[httparse::Header<'a>], name: &str) -> RequestResult<Option<&'a [u8]>> {
    let mut matching = headers.iter().filter(|h| h.name.eq_ignore_ascii_case(name));
    let first = matching.next().map(|h| h.value);
    if matching.next().is_some() {
        return Err(BAD_REQUEST);
    }
    Ok(first)
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))
}

fn read(stream: &mut TcpStream, deadline: Instant, buffer: &mut [u8]) -> RequestResult<usize> {
    loop {
        let result = remaining(deadline)
            .and_then(|timeout| stream.set_read_timeout(Some(timeout)))
            .and_then(|()| stream.read(buffer));
        match result {
            Ok(0) => return Err(BAD_REQUEST),
            Ok(n) => return Ok(n),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(Rejection {
                    status: "408 Request Timeout",
                    message: "Review request took too long.",
                });
            }
            Err(_) => return Err(BAD_REQUEST),
        }
    }
}

struct Response {
    status: &'static str,
    content_type: &'static str,
    body: String,
}

impl Response {
    fn error(status: &'static str, message: &str) -> Self {
        Self::json(status, json!({"message": message}))
    }

    fn json(status: &'static str, value: V) -> Self {
        Self {
            status,
            content_type: JSON,
            body: value.to_string(),
        }
    }

    fn send(self, stream: &mut TcpStream) -> io::Result<()> {
        let head = format!(
            "HTTP/1.1 {}\r\nConnection: close\r\nContent-Type: {}\r\nContent-Length: {}\r\n{SECURITY_HEADERS}\r\n",
            self.status,
            self.content_type,
            self.body.len(),
        );
        let deadline = Instant::now() + IO_BUDGET;
        for mut bytes in [head.as_bytes(), self.body.as_bytes()] {
            while !bytes.is_empty() {
                stream.set_write_timeout(Some(remaining(deadline)?))?;
                match stream.write(bytes) {
                    Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                    Ok(n) => bytes = &bytes[n..],
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{ReviewServer, BODY_LIMIT, HEADER_LIMIT};
    use crate::{cards, json, operations, receipts, V};
    use std::{
        fs,
        io::{Read, Write},
        net::{Ipv4Addr, SocketAddr, TcpStream},
        path::Path,
        time::Duration,
    };

    fn fixture() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("README.md"), "# Example\n").unwrap();
        operations::initialize(root.path(), "Explain the example.").unwrap();
        root
    }

    fn exchange(server: &ReviewServer, root: &Path, request: &str) -> (String, String) {
        let addr = server.listener.local_addr().unwrap();
        let mut client = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        client.write_all(request.as_bytes()).unwrap();
        let (stream, _) = server.listener.accept().unwrap();
        server.handle(root, stream);
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        (head.to_string(), body.to_string())
    }

    fn post(server: &ReviewServer, root: &Path, body: &str) -> (String, String) {
        let request = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nOrigin: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            server.review_path, server.host, server.origin, body.len(), body,
        );
        exchange(server, root, &request)
    }

    #[test]
    fn board_is_session_scoped_and_read_only() {
        let root = fixture();
        let receipt = root.path().join(".tabula/state.json");
        let bytes = fs::read(&receipt).unwrap();
        let server = ReviewServer::bind().unwrap();
        let SocketAddr::V4(addr) = server.listener.local_addr().unwrap() else {
            panic!("expected a loopback IPv4 address");
        };
        assert_eq!(*addr.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(addr.port(), 0);
        assert_ne!(server.board_path, ReviewServer::bind().unwrap().board_path);
        let get = |path, host| format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
        let request = get(server.board_path.as_str(), server.host.as_str());
        let (head, body) = exchange(&server, root.path(), &request);
        assert!(head.starts_with("HTTP/1.1 200 "));
        for header in [
            "Cache-Control: no-store",
            "Referrer-Policy: no-referrer",
            "frame-ancestors 'none'",
            "Content-Type: text/html; charset=utf-8",
        ] {
            assert!(head.contains(header), "{head}");
        }
        assert!(body.contains("Explain the example."));
        for (request, code) in [
            (get("/", &server.host), "404"),
            (get("/.tabula/state.json", &server.host), "404"),
            (get(&server.board_path, "localhost"), "403"),
        ] {
            let (head, body) = exchange(&server, root.path(), &request);
            assert!(head.starts_with(&format!("HTTP/1.1 {code} ")));
            assert!(serde_json::from_str::<V>(&body).unwrap()["message"].is_string());
        }
        assert_eq!(fs::read(receipt).unwrap(), bytes);
    }

    #[test]
    fn approved_post_updates_once_and_rejects_stale_snapshot() {
        let root = fixture();
        let server = ReviewServer::bind().unwrap();
        let state = cards::snapshot(root.path(), None).unwrap();
        let saved = receipts::load_receipt(root.path(), true).unwrap();
        let section_map = receipts::state_sections(&state);
        let id = section_map.as_object().unwrap().keys().next().unwrap();
        let selection =
            json!({"snapshot": operations::review_snapshot(&state, &saved), "ids": [id]});
        let (head, body) = post(&server, root.path(), &selection.to_string());
        assert!(head.starts_with("HTTP/1.1 200 "), "{head}\n{body}");
        assert_eq!(
            serde_json::from_str::<V>(&body).unwrap()["status"],
            "updated"
        );
        let updated = receipts::load_receipt(root.path(), true).unwrap();
        assert!(updated["reviews"].get(id).is_some());
        let (head, body) = post(&server, root.path(), &selection.to_string());
        assert!(head.starts_with("HTTP/1.1 409 "), "{head}\n{body}");
        assert!(serde_json::from_str::<V>(&body).unwrap()["message"].is_string());
        assert_eq!(receipts::load_receipt(root.path(), true).unwrap(), updated);
    }

    #[test]
    fn post_rejects_invalid_origin_framing_and_payloads() {
        let root = fixture();
        let saved = receipts::load_receipt(root.path(), true).unwrap();
        let server = ReviewServer::bind().unwrap();
        let request = |origin: &str, headers: &str| {
            format!(
                "POST {} HTTP/1.1\r\nHost: {}\r\nOrigin: {origin}\r\n{headers}\r\n",
                server.review_path, server.host,
            )
        };
        let json = "Content-Type: application/json\r\n";
        for (request, code) in [
            (request("https://example.test", json), "403"),
            (
                request(&server.origin, "Content-Type: text/plain\r\n"),
                "415",
            ),
            (request(&server.origin, json), "411"),
            (
                request(
                    &server.origin,
                    &format!("{json}Content-Length: 0\r\ncontent-length: 0\r\n"),
                ),
                "400",
            ),
            (
                request(
                    &server.origin,
                    &format!("{json}Transfer-Encoding: chunked\r\n"),
                ),
                "400",
            ),
            (
                request(
                    &server.origin,
                    &format!("{json}Content-Length: {}\r\n", BODY_LIMIT + 1),
                ),
                "413",
            ),
            (
                format!(
                    "GET / HTTP/1.1\r\nX-Padding: {}",
                    "x".repeat(HEADER_LIMIT - "GET / HTTP/1.1\r\nX-Padding: ".len())
                ),
                "431",
            ),
        ] {
            let (head, body) = exchange(&server, root.path(), &request);
            assert!(
                head.starts_with(&format!("HTTP/1.1 {code} ")),
                "{head}\n{body}"
            );
            assert!(serde_json::from_str::<V>(&body).unwrap()["message"].is_string());
        }
        for body in [
            "{",
            r#"["old", ["id"]]"#,
            r#"{"snapshot":"old","snapshot":"new","ids":[]}"#,
        ] {
            let (head, body) = post(&server, root.path(), body);
            assert!(head.starts_with("HTTP/1.1 400 "), "{head}\n{body}");
            assert!(serde_json::from_str::<V>(&body).unwrap()["message"].is_string());
        }
        assert_eq!(receipts::load_receipt(root.path(), true).unwrap(), saved);
    }
}
