//! What the tests of the Oxylabs Web API share: a scripted Web API and test pages.
#![cfg(test)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub(crate) const ARTICLE: &str = "<html><head><title>New wing</title></head><body><main><h1>The museum opens its new wing</h1><p>The museum opens its new wing on Saturday. The building doubles the space for the permanent collection, and the first exhibition shows paintings that have been in storage for decades. Entry is free for the first month, and guided tours start every hour from the main hall.</p><p>The architects kept the old facade and added a glass roof over the courtyard, which now holds the café and the shop. Opening hours stay the same: ten to six, and until nine on Thursdays.</p><p>Schools can book free workshops in the new education rooms on the ground floor, which open in the spring. The museum also plans a series of evening talks about the restored paintings, with the conservators who worked on them.</p></main></body></html>";
pub(crate) const CHALLENGE: &[u8] =
    b"<title>Just a moment...</title><p>Checking your browser before accessing the site.</p>";

/// What the scripted Web API answers to one request.
pub(crate) enum Answer {
    /// The page, fetched with status 200.
    Page(&'static str),
    /// An error status with this body.
    Status(u16, &'static str),
    /// Nothing, for this long: the request times out.
    Silence(Duration),
}

/// A server that answers each request with the next of its answers and records the request
/// bodies. Once the answers are used up, connections are refused.
pub(crate) struct Server {
    pub(crate) base_url: String,
    bodies: Arc<Mutex<Vec<serde_json::Value>>>,
}

impl Server {
    /// Answers each request with the next of `pages`.
    pub(crate) fn start(pages: Vec<&'static str>) -> Server {
        Server::script(pages.into_iter().map(Answer::Page).collect())
    }

    pub(crate) fn script(answers: Vec<Answer>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&bodies);
        thread::spawn(move || {
            for answer in answers {
                let Ok((stream, _)) = listener.accept() else {
                    return;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
                let url = request["url"].clone();
                log.lock().unwrap().push(request);
                let (status, body) = match answer {
                    Answer::Page(html) => (
                        200,
                        serde_json::json!({
                            "results": [{"html": html, "status_code": 200, "metadata": {"url": url}}],
                            "metadata": {"request_id": "req-cli"}
                        })
                        .to_string(),
                    ),
                    Answer::Status(status, body) => (status, body.to_owned()),
                    Answer::Silence(time) => {
                        thread::sleep(time);
                        continue;
                    }
                };
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Server { base_url, bodies }
    }

    pub(crate) fn bodies(&self) -> Vec<serde_json::Value> {
        self.bodies.lock().unwrap().clone()
    }
}
