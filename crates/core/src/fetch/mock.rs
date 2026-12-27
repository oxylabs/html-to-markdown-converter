//! A scripted HTTP server for tests: each connection gets the next reply, and every request is
//! recorded.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// One scripted answer.
pub(crate) struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
    delay: Duration,
}

impl Reply {
    pub(crate) fn json(status: u16, body: &str) -> Reply {
        Reply::text(status, body).header("Content-Type", "application/json")
    }

    pub(crate) fn text(status: u16, body: &str) -> Reply {
        Reply {
            status,
            headers: Vec::new(),
            body: body.to_owned(),
            delay: Duration::ZERO,
        }
    }

    pub(crate) fn header(mut self, name: &str, value: &str) -> Reply {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Waits this long before answering.
    pub(crate) fn delay(mut self, delay: Duration) -> Reply {
        self.delay = delay;
        self
    }
}

/// A request the server received.
#[derive(Clone, Debug)]
pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
}

impl Request {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub(crate) struct Server {
    pub(crate) base_url: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    /// Serves `replies` to the first connections, one each, then stops listening: a later
    /// connection is refused.
    pub(crate) fn start(replies: Vec<Reply>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        Server::serve(listener, replies, Then::Close)
    }

    /// Serves `replies` as [`Server::start`] does, then keeps listening but accepts no more,
    /// its queue full: a later connection is never answered, as when a firewall drops it.
    /// Where a full queue refuses connections instead (Windows), a later one is refused.
    pub(crate) fn start_then_unanswered(replies: Vec<Reply>) -> Server {
        Server::serve(unanswering_listener(), replies, Then::Unanswered)
    }

    fn serve(listener: TcpListener, replies: Vec<Reply>, then: Then) -> Server {
        let address = listener.local_addr().unwrap();
        let base_url = format!("http://{address}");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&requests);
        let last = replies.len();
        // With no replies, the queue is full before the server is handed out.
        let mut queued = if last == 0 && matches!(then, Then::Unanswered) {
            fill(address)
        } else {
            Vec::new()
        };
        thread::spawn(move || {
            let mut listener = Some(listener);
            for (index, reply) in replies.into_iter().enumerate() {
                let Some(Ok((stream, _))) = listener.as_ref().map(TcpListener::accept) else {
                    return;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let Some(request) = read_request(&mut reader) else {
                    continue;
                };
                log.lock().unwrap().push(request);
                thread::sleep(reply.delay);
                // Before the last answer goes out, so that no connection the client makes
                // after it can still reach the queue.
                if index + 1 == last {
                    match then {
                        Then::Close => listener = None,
                        Then::Unanswered => queued = fill(address),
                    }
                }
                let mut head = format!(
                    "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    reply.status,
                    reason(reply.status),
                    reply.body.len()
                );
                for (name, value) in &reply.headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                head.push_str("\r\n");
                let mut stream = stream;
                // The client may have given up already.
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(reply.body.as_bytes());
            }
            if matches!(then, Then::Unanswered) {
                // When the last request could not be read.
                if queued.is_empty() {
                    queued = fill(address);
                }
                // The listener and its queued connections stay open until the tests end.
                let _kept = (listener, queued);
                loop {
                    thread::park();
                }
            }
        });
        Server { base_url, requests }
    }

    pub(crate) fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

fn read_request(reader: &mut impl BufRead) -> Option<Request> {
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        headers.push((name.trim().to_owned(), value.trim().to_owned()));
    }
    let length = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request {
        method,
        path,
        headers,
        body: String::from_utf8(body).ok()?,
    })
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        301 => "Moved Permanently",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

/// What a [`Server`] does after its replies.
#[derive(Clone, Copy)]
enum Then {
    /// Stops listening.
    Close,
    /// Keeps listening, its queue full.
    Unanswered,
}

/// A listener with the shortest queue the system allows.
fn unanswering_listener() -> TcpListener {
    use socket2::{Domain, Socket, Type};
    let socket = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    socket
        .bind(&SocketAddr::from(([127, 0, 0, 1], 0)).into())
        .unwrap();
    socket.listen(0).unwrap();
    socket.into()
}

/// Connections to the listener at `address`, which accepts none, until its queue is full and
/// one is not taken within a quarter of a second, or is refused.
fn fill(address: SocketAddr) -> Vec<TcpStream> {
    let mut queued = Vec::new();
    while let Ok(stream) = TcpStream::connect_timeout(&address, Duration::from_millis(250)) {
        queued.push(stream);
        assert!(
            queued.len() < 1000,
            "the queue of {address} never filled up"
        );
    }
    queued
}
