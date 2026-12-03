//! A minimal Node API client for process tests: one loopback TCP session speaking newline-delimited JSON, padded
//! Base64, and the `node-api-token` command that provisions client tokens.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    process::Command,
    time::Duration,
};

use super::BIN;

// A Node API connection.
pub struct Api {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
    next: u64,
}

impl Api {
    // Connect to the node's API.
    pub fn connect(port: u16) -> Self {
        // The node prints its ready line a moment before its Node API listener accepts, so retry briefly.
        let mut attempts = 0;
        let stream = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(stream) => break stream,
                Err(error) if attempts < 100 => {
                    attempts += 1;
                    let _ = error;
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => panic!("the Node API never accepted: {error}"),
            }
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .unwrap();
        Self {
            reader: BufReader::new(stream.try_clone().unwrap()),
            writer: stream,
            next: 0,
        }
    }

    // Connect and open a session with `token`.
    pub fn open(port: u16, token: &str) -> Self {
        let mut api = Self::connect(port);
        let opened = api.call(json!({"operation":"session.open","version":1,"token":token}));
        assert_eq!(opened["ok"], true, "{opened}");
        api
    }

    // Send a request (adding an ID) without waiting.
    pub fn send(&mut self, mut request: Value) -> String {
        self.next += 1;
        let id = format!("r{}", self.next);
        request["id"] = id.clone().into();
        self.writer
            .write_all(format!("{request}\n").as_bytes())
            .unwrap();
        id
    }

    // Write `text` exactly as given, for malformed input the JSON encoder would never produce.
    pub fn send_raw(&mut self, text: &str) {
        // A session the node already closed may refuse the write; the following read reports the closure.
        let _ = self.writer.write_all(text.as_bytes());
    }

    // The next line, or `None` at the end of the session.
    pub fn line(&mut self) -> Option<Value> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(serde_json::from_str(&line).unwrap()),
        }
    }

    // The terminal response of the request `id`.
    pub fn response(&mut self, id: &str) -> Value {
        loop {
            let line = self.line().expect("the session closed");
            if line["id"] == id {
                return line;
            }
        }
    }

    // Send a request and return its terminal response.
    pub fn call(&mut self, request: Value) -> Value {
        let id = self.send(request);
        self.response(&id)
    }

    // Upload `data` as a finished blob.
    pub fn put(&mut self, data: &[u8]) -> String {
        let created = self.call(json!({"operation":"blob.create","length":data.len().to_string()}));
        let blob = created["result"]["blob_id"].as_str().unwrap().to_string();
        let written = self
            .call(json!({"operation":"blob.write","blob_id":blob,"offset":"0","data":b64(data)}));
        assert_eq!(written["result"]["written"], data.len());
        assert_eq!(
            self.call(json!({"operation":"blob.finish","blob_id":blob}))["ok"],
            true
        );
        blob
    }
}

// Padded standard Base64, as the Node API requires for bytes.
pub fn b64(data: &[u8]) -> String {
    use std::fmt::Write as _;
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            let _ = if i <= chunk.len() {
                out.write_char(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char)
            } else {
                out.write_char('=')
            };
        }
    }
    out
}

// Run `node-api-token` and return its exit status.
pub fn token(root: &std::path::Path, client: &str, action: &[&str]) -> bool {
    Command::new(BIN)
        .args([
            "node-api-token",
            "--node-root",
            root.to_str().unwrap(),
            "--client",
            client,
        ])
        .args(action)
        .output()
        .unwrap()
        .status
        .success()
}
