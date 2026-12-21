#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const TRANSCRIPT_RUST: &str = "WEBVTT\n\n00:00:00.000 --> 00:00:05.000\nWelcome to the Rust show.\n\n00:00:05.000 --> 00:00:10.000\nWe discuss ownership and borrowing in Rust.\n";
const TRANSCRIPT_COFFEE: &str = "WEBVTT\n\n00:00:10.000 --> 00:00:15.000\nToday we brew coffee with a pour over dripper.\n\n00:00:15.000 --> 00:00:22.000\nCoffee beans and brewing temperature matter.\n";

#[derive(Debug, Clone)]
struct QdrantPoint {
    id: u64,
    vector: Vec<f32>,
    payload: Value,
}

#[derive(Debug, Default)]
struct QdrantState {
    dimension: usize,
    points: Vec<QdrantPoint>,
}

pub struct MockState {
    pub fail_embeddings: AtomicBool,
    pub embedding_calls: AtomicUsize,
    pub chat_calls: AtomicUsize,
    qdrant: Mutex<Option<QdrantState>>,
}

pub struct MockServices {
    pub origin: String,
    pub state: Arc<MockState>,
}

impl MockState {
    #[must_use]
    pub fn qdrant_points(&self) -> usize {
        self.qdrant
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|state| state.points.len()))
            .unwrap_or(0)
    }
}

fn embed_text(text: &str) -> Vec<f32> {
    let lower = text.to_lowercase();
    let rust = if lower.contains("rust") || lower.contains("ownership") || lower.contains("borrow") {
        1.0
    } else {
        0.0
    };
    let coffee = if lower.contains("coffee") || lower.contains("brew") || lower.contains("pour") {
        1.0
    } else {
        0.0
    };
    let len = (lower.len() % 7) as f32 * 0.01;
    vec![rust, coffee, 0.1, len]
}

fn response_bytes(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut out = header.into_bytes();
    out.extend_from_slice(body);
    out
}

async fn read_request(socket: &mut tokio::net::TcpStream) -> (String, String, Vec<u8>) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = socket.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
            let content_len = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|value| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if buf.len() >= pos + 4 + content_len {
                break;
            }
        }
        if buf.len() > 4 * 1024 * 1024 {
            break;
        }
    }
    let header_end = buf
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap_or(buf.len());
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let body = if header_end + 4 <= buf.len() {
        buf[header_end + 4..].to_vec()
    } else {
        Vec::new()
    };
    (method, path, body)
}

fn qdrant_handle(state: &Arc<MockState>, method: &str, path: &str, body: &[u8]) -> Option<(String, Vec<u8>)> {
    let path_only = path.split('?').next().unwrap_or(path);
    let rest = path_only.strip_prefix("/qdrant/collections/")?;
    let mut segments = rest.split('/');
    let _collection = segments.next().unwrap_or("");
    let tail = segments.collect::<Vec<_>>().join("/");
    let mut guard = state.qdrant.lock().ok()?;
    match (method, tail.as_str()) {
        ("GET", "") => match guard.as_ref() {
            Some(current) => Some((
                "200 OK".to_string(),
                serde_json::to_vec(&json!({
                    "result": { "config": { "params": { "vectors": { "size": current.dimension } } } }
                }))
                .ok()?,
            )),
            None => Some(("404 Not Found".to_string(), b"{}".to_vec())),
        },
        ("PUT", "") => {
            let value: Value = serde_json::from_slice(body).ok()?;
            let dimension = value
                .get("vectors")
                .and_then(|vectors| vectors.get("size"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            *guard = Some(QdrantState {
                dimension,
                points: Vec::new(),
            });
            Some(("200 OK".to_string(), b"{\"result\":true}".to_vec()))
        }
        ("DELETE", "") => {
            *guard = None;
            Some(("200 OK".to_string(), b"{\"result\":true}".to_vec()))
        }
        ("PUT", "points") => {
            let current = guard.as_mut()?;
            let value: Value = serde_json::from_slice(body).ok()?;
            for point in value.get("points").and_then(Value::as_array)? {
                let id = point.get("id").and_then(Value::as_u64)?;
                let vector: Vec<f32> = point
                    .get("vector")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_f64).map(|v| v as f32).collect())
                    .unwrap_or_default();
                let payload = point.get("payload").cloned().unwrap_or(Value::Null);
                current.points.retain(|item| item.id != id);
                current.points.push(QdrantPoint { id, vector, payload });
            }
            Some(("200 OK".to_string(), b"{\"result\":true}".to_vec()))
        }
        ("POST", "points/delete") => {
            let current = guard.as_mut()?;
            let value: Value = serde_json::from_slice(body).ok()?;
            let episode_id = value
                .get("filter")
                .and_then(|filter| filter.get("must"))
                .and_then(Value::as_array)
                .and_then(|items| items.first())
                .and_then(|item| item.get("match"))
                .and_then(|matcher| matcher.get("value"))
                .and_then(Value::as_u64);
            if let Some(episode_id) = episode_id {
                current
                    .points
                    .retain(|point| point.payload.get("episode_id").and_then(Value::as_u64) != Some(episode_id));
            }
            Some(("200 OK".to_string(), b"{\"result\":true}".to_vec()))
        }
        ("POST", "points/search") => {
            let current = guard.as_ref()?;
            let value: Value = serde_json::from_slice(body).ok()?;
            let query: Vec<f32> = value
                .get("vector")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_f64).map(|v| v as f32).collect())
                .unwrap_or_default();
            let limit = value.get("limit").and_then(Value::as_u64).unwrap_or(10) as usize;
            let must = value
                .get("filter")
                .and_then(|filter| filter.get("must"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let query_norm = query.iter().map(|v| v * v).sum::<f32>().sqrt();
            let mut scored: Vec<(f32, &QdrantPoint)> = current
                .points
                .iter()
                .filter(|point| {
                    must.iter().all(|condition| {
                        let Some(key) = condition.get("key").and_then(Value::as_str) else {
                            return true;
                        };
                        let Some(matcher) = condition.get("match") else {
                            return true;
                        };
                        let Some(actual) = point.payload.get(key) else {
                            return false;
                        };
                        if let Some(expected) = matcher.get("value") {
                            return actual == expected;
                        }
                        if let Some(any) = matcher.get("any").and_then(Value::as_array) {
                            return any.contains(actual);
                        }
                        true
                    })
                })
                .map(|point| {
                    let norm = point.vector.iter().map(|v| v * v).sum::<f32>().sqrt();
                    let dot: f32 = point.vector.iter().zip(query.iter()).map(|(a, b)| a * b).sum();
                    let score = if norm > 0.0 && query_norm > 0.0 {
                        dot / (norm * query_norm)
                    } else {
                        0.0
                    };
                    (score, point)
                })
                .collect();
            scored.sort_by(|left, right| right.0.total_cmp(&left.0));
            let results: Vec<Value> = scored
                .into_iter()
                .take(limit)
                .map(|(score, point)| json!({ "id": point.id, "score": score, "payload": point.payload }))
                .collect();
            Some((
                "200 OK".to_string(),
                serde_json::to_vec(&json!({ "result": results })).ok()?,
            ))
        }
        _ => None,
    }
}

pub async fn spawn_mock_services() -> MockServices {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let addr = listener.local_addr().expect("mock addr");
    let origin = format!("http://{addr}");
    let state = Arc::new(MockState {
        fail_embeddings: AtomicBool::new(false),
        embedding_calls: AtomicUsize::new(0),
        chat_calls: AtomicUsize::new(0),
        qdrant: Mutex::new(None),
    });
    let feed = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>Semantic Show</title>
    <item>
      <guid>ep-rust</guid>
      <title>Rust Ownership Episode</title>
      <enclosure url="{origin}/audio.mp3" length="100" type="audio/mpeg" />
      <itunes:duration>00:02:00</itunes:duration>
      <podcast:transcript url="{origin}/transcript-rust.vtt" type="text/vtt" language="en" />
    </item>
    <item>
      <guid>ep-coffee</guid>
      <title>Coffee Brewing Episode</title>
      <enclosure url="{origin}/audio.mp3" length="100" type="audio/mpeg" />
      <itunes:duration>00:03:00</itunes:duration>
      <podcast:transcript url="{origin}/transcript-coffee.vtt" type="text/vtt" language="en" />
    </item>
  </channel>
</rss>"#
    );
    let state_clone = Arc::clone(&state);
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let state = Arc::clone(&state_clone);
            let feed = feed.clone();
            tokio::spawn(async move {
                let (method, path, body) = read_request(&mut socket).await;
                if let Some((qdrant_status, qdrant_body)) = qdrant_handle(&state, &method, &path, &body) {
                    let response = response_bytes(&qdrant_status, "application/json", &qdrant_body);
                    let _ = socket.write_all(&response).await;
                    return;
                }
                let path_only = path.split('?').next().unwrap_or(&path);
                let mut status = "200 OK";
                let mut content_type = "application/json";
                let response_body: Vec<u8> = match (method.as_str(), path_only) {
                    ("GET", "/feed.xml") => {
                        content_type = "application/rss+xml";
                        feed.into_bytes()
                    }
                    ("GET", "/transcript-rust.vtt") => {
                        content_type = "text/vtt";
                        TRANSCRIPT_RUST.as_bytes().to_vec()
                    }
                    ("GET", "/transcript-coffee.vtt") => {
                        content_type = "text/vtt";
                        TRANSCRIPT_COFFEE.as_bytes().to_vec()
                    }
                    ("GET", "/audio.mp3") => {
                        content_type = "audio/mpeg";
                        b"0123456789".to_vec()
                    }
                    ("POST", "/v1/embeddings") => {
                        state.embedding_calls.fetch_add(1, Ordering::SeqCst);
                        if state.fail_embeddings.load(Ordering::SeqCst) {
                            status = "503 Service Unavailable";
                            b"{\"error\":\"embedding down\"}".to_vec()
                        } else {
                            let value: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                            let inputs: Vec<String> = match value.get("input") {
                                Some(Value::String(text)) => vec![text.clone()],
                                Some(Value::Array(items)) => {
                                    items.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect()
                                }
                                _ => Vec::new(),
                            };
                            let data: Vec<Value> = inputs
                                .iter()
                                .map(|text| json!({ "embedding": embed_text(text) }))
                                .collect();
                            serde_json::to_vec(&json!({ "data": data })).unwrap_or_default()
                        }
                    }
                    ("POST", "/v1/chat/completions") => {
                        state.chat_calls.fetch_add(1, Ordering::SeqCst);
                        serde_json::to_vec(&json!({
                            "choices": [{
                                "message": {
                                    "role": "assistant",
                                    "content": "Rust ownership is covered in [1]."
                                }
                            }]
                        }))
                        .unwrap_or_default()
                    }
                    _ => {
                        status = "404 Not Found";
                        content_type = "text/plain";
                        format!("not found: {path_only}").into_bytes()
                    }
                };
                let response = response_bytes(status, content_type, &response_body);
                let _ = socket.write_all(&response).await;
            });
        }
    });
    MockServices { origin, state }
}
