//! A minimal Node API client, for walkthroughs and tests; not a product client.
//!
//! Usage: `cargo run --example node_api_client -- ADDRESS TOKEN_FILE < requests`
//!
//! It connects to the node's loopback Node API at ADDRESS, opens a version 1 session with the token in TOKEN_FILE and
//! then reads one line at a time from standard input:
//!
//! - a JSON request object, sent as it is; the client waits for its terminal response and prints every line received,
//!   progress events included, one per line;
//! - `@put PATH`: uploads the file at PATH as a finished blob in 65536-byte chunks and prints `{"blob_id", "length"}`;
//! - `@get BLOB_ID PATH`: reads a finished blob into a new file at PATH and prints `{"blob_id", "length"}`;
//! - `@save NAME PATH`: remembers the value at the dot-separated PATH of the last response (or `@put` result) as NAME;
//!   `{{NAME}}` in any later line is replaced by it, so a request can use a handle returned earlier in the session.
//!
//! Requests without an `id` get one. The client stops at the end of input or when the node closes the session, and
//! exits 1 when the session cannot be opened.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    process::ExitCode,
};

const CHUNK: usize = 65_536;

// One open session.
struct Session {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
    next: u64,
}

impl Session {
    // Send `request` (adding an ID when absent) and return its terminal response, printing every line when `echo`.
    fn call(&mut self, mut request: Value, echo: bool) -> Option<Value> {
        if request.get("id").is_none() {
            self.next += 1;
            request["id"] = format!("c{}", self.next).into();
        }
        let mut line = request.to_string();
        line.push('\n');
        self.writer.write_all(line.as_bytes()).ok()?;
        loop {
            let mut received = String::new();
            if self.reader.read_line(&mut received).ok()? == 0 {
                return None;
            }
            if echo {
                print!("{received}");
            }
            let value: Value = serde_json::from_str(&received).ok()?;
            if value.get("event").is_none() && value["id"] == request["id"] {
                return Some(value);
            }
        }
    }

    // Upload a file as a finished blob.
    fn put(&mut self, path: &str) -> Option<Value> {
        let data = std::fs::read(path).ok()?;
        let created = self.call(
            json!({"operation":"blob.create","length":data.len().to_string()}),
            false,
        )?;
        let blob = created["result"]["blob_id"].as_str()?.to_string();
        for (index, chunk) in data.chunks(CHUNK).enumerate() {
            let write = json!({"operation":"blob.write","blob_id":blob,"offset":(index * CHUNK).to_string(),
                "data":base64(chunk)});
            self.call(write, false).filter(|r| r["ok"] == true)?;
        }
        self.call(json!({"operation":"blob.finish","blob_id":blob}), false)
            .filter(|r| r["ok"] == true)?;
        Some(json!({"blob_id": blob, "length": data.len().to_string()}))
    }

    // Read a finished blob into a new file.
    fn get(&mut self, blob: &str, path: &str) -> Option<Value> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .ok()?;
        let mut offset = 0u64;
        loop {
            let read = json!({"operation":"blob.read","blob_id":blob,"offset":offset.to_string(),"length":CHUNK});
            let response = self.call(read, false).filter(|r| r["ok"] == true)?;
            let data = unbase64(response["result"]["data"].as_str()?)?;
            file.write_all(&data).ok()?;
            offset += data.len() as u64;
            if response["result"]["eof"] == true {
                return Some(json!({"blob_id": blob, "length": offset.to_string()}));
            }
        }
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [address, token_file] = arguments.as_slice() else {
        eprintln!("usage: node_api_client ADDRESS TOKEN_FILE < requests");
        return ExitCode::from(2);
    };
    let Ok(token) = std::fs::read_to_string(token_file) else {
        eprintln!("error: the token file is unreadable");
        return ExitCode::FAILURE;
    };
    let Ok(stream) = TcpStream::connect(address) else {
        eprintln!("error: the node is not reachable at {address}");
        return ExitCode::FAILURE;
    };
    let Ok(reader) = stream.try_clone() else {
        return ExitCode::FAILURE;
    };
    let mut session = Session {
        writer: stream,
        reader: BufReader::new(reader),
        next: 0,
    };
    let opened = session.call(
        json!({"operation":"session.open","version":1,"token":token.trim()}),
        true,
    );
    if opened.is_none_or(|r| r["ok"] != true) {
        eprintln!("error: the session was not opened");
        return ExitCode::FAILURE;
    }
    let mut saved: Vec<(String, String)> = Vec::new();
    let mut last = Value::Null;
    for line in std::io::stdin().lines() {
        let Ok(mut line) = line else {
            return ExitCode::FAILURE;
        };
        for (name, value) in &saved {
            line = line.replace(&format!("{{{{{name}}}}}"), value);
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let result = match words.as_slice() {
            [] => continue,
            ["@save", name, path] => {
                let found = path.split('.').fold(&last, |v, key| &v[key]);
                let text = found
                    .as_str()
                    .map_or_else(|| found.to_string(), str::to_string);
                saved.push((name.to_string(), text));
                continue;
            }
            ["@put", path] => session.put(path).inspect(|r| println!("{r}")),
            ["@get", blob, path] => session.get(blob, path).inspect(|r| println!("{r}")),
            _ => match serde_json::from_str(&line) {
                Ok(request) => session.call(request, true),
                Err(_) => {
                    eprintln!("error: an input line is neither JSON nor an @ command");
                    return ExitCode::from(2);
                }
            },
        };
        match result {
            Some(value) => last = value,
            None => {
                eprintln!("error: the session ended");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

// Padded standard Base64.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// Decode padded standard Base64.
fn unbase64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::new();
    for chunk in text.as_bytes().chunks(4) {
        let pad = chunk.iter().filter(|c| **c == b'=').count();
        let mut n = 0;
        for c in chunk {
            n = (n << 6) | if *c == b'=' { 0 } else { value(*c)? };
        }
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..3 - pad]);
    }
    Some(out)
}
