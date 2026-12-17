//! A tiny HTTP server on this computer for tests, standing in for providers.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
    /// The body as sent, for forms.
    pub raw: String,
}

impl Request {
    /// One field of a form.
    pub fn field(&self, name: &str) -> Option<String> {
        form_urlencoded::parse(self.raw.as_bytes())
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

pub struct Answer {
    status: u16,
    headers: String,
    /// Sent one after the other with this pause in between.
    pieces: Vec<String>,
    pause: Duration,
}

impl Answer {
    pub fn json(value: &Value) -> Self {
        Self::text(&[&value.to_string()])
    }

    pub fn text(pieces: &[&str]) -> Self {
        Self {
            status: 200,
            headers: String::new(),
            pieces: pieces.iter().map(|p| (*p).to_owned()).collect(),
            pause: Duration::ZERO,
        }
    }

    /// Each value as one server-sent event.
    pub fn events(values: &[Value]) -> Self {
        let mut a = Self::text(&[]);
        a.pieces = values.iter().map(|v| format!("data: {v}\n\n")).collect();
        a
    }

    pub fn status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }

    pub fn header(mut self, line: &str) -> Self {
        self.headers.push_str(line);
        self.headers.push_str("\r\n");
        self
    }

    pub fn pause(mut self, pause: Duration) -> Self {
        self.pause = pause;
        self
    }
}

pub struct TestServer {
    pub url: String,
    requests: Arc<Mutex<Vec<Request>>>,
    /// Answers the client hung up on before they were complete.
    cut_off: Arc<Mutex<usize>>,
}

impl TestServer {
    pub fn start(answer: impl Fn(&Request) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let cut_off = Arc::new(Mutex::new(0));
        let (seen, cut) = (requests.clone(), cut_off.clone());
        let answer = Arc::new(answer);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (seen, cut, answer) = (seen.clone(), cut.clone(), answer.clone());
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let Some(request) = read(&stream) else { return };
                    seen.lock().unwrap().push(request.clone());
                    let a = answer(&request);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {} X\r\n{}Connection: close\r\n\r\n",
                        a.status, a.headers
                    );
                    for p in &a.pieces {
                        if stream.write_all(p.as_bytes()).is_err() {
                            *cut.lock().unwrap() += 1;
                            return;
                        }
                        std::thread::sleep(a.pause);
                    }
                });
            }
        });
        Self {
            url,
            requests,
            cut_off,
        }
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }

    pub fn cut_off(&self) -> usize {
        *self.cut_off.lock().unwrap()
    }
}

fn read(stream: &std::net::TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut words = first.split_whitespace();
    let (method, path) = (words.next()?.to_owned(), words.next()?.to_owned());
    let mut headers = Vec::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let Some((k, v)) = line.trim_end().split_once(':') else {
            break;
        };
        let (k, v) = (k.to_ascii_lowercase(), v.trim().to_owned());
        if k == "content-length" {
            length = v.parse().ok()?;
        }
        headers.push((k, v));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request {
        method,
        path,
        headers,
        body: serde_json::from_slice(&body).unwrap_or_default(),
        raw: String::from_utf8_lossy(&body).into_owned(),
    })
}
