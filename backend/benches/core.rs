use std::hint::black_box;
use std::time::Instant;

use app::http::handlers::media::parse_byte_range;
use app::services::rss::{parse_duration_seconds, parse_feed_bytes, strip_html_tags};
use app::services::transcript::parse_transcript;
use app::support::totp::{code_at, verify_code};

fn report(name: &str, iterations: u32, elapsed: std::time::Duration) {
    let total_ms = elapsed.as_secs_f64() * 1000.0;
    let per_iter_us = elapsed.as_secs_f64() * 1_000_000.0 / f64::from(iterations);
    println!("{name}: {iterations} iters in {total_ms:.1} ms ({per_iter_us:.2} µs/iter)");
}

type BenchCase<'a> = (&'static str, u32, Box<dyn FnMut() + 'a>);

fn main() {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
<channel><title>Benchmark Show</title><description>Benchmark feed description</description>"#,
    );
    for i in 0..50 {
        let duration = format!("{:02}:{:02}:00", i / 60, i % 60);
        let minute = i % 60;
        xml.push_str(&format!(
            r#"<item>
  <guid>ep-{i}</guid>
  <title>Episode {i}</title>
  <description><![CDATA[<p>Episode <b>{i}</b> description with <a href="https://example.com/{i}">link</a>.</p>]]></description>
  <enclosure url="https://cdn.example.com/ep-{i}.mp3" length="{size}" type="audio/mpeg" />
  <itunes:duration>{duration}</itunes:duration>
  <pubDate>Mon, 01 Jan 2024 00:{minute:02}:00 GMT</pubDate>
  <podcast:transcript url="https://cdn.example.com/ep-{i}.vtt" type="text/vtt" language="en" />
</item>"#,
            size = 1_000_000 + i * 1024,
        ));
    }
    xml.push_str("</channel></rss>");
    let feed_bytes = xml.as_bytes();

    let vtt = "WEBVTT\n\n00:00:00.000 --> 00:00:05.000\nHello world.\n\n00:00:05.000 --> 00:00:10.000\nSecond cue with more text.\n";
    let srt = "1\n00:00:01,000 --> 00:00:04,000\nFirst line\n\n2\n00:00:05,000 --> 00:00:09,000\nSecond line\n";
    let transcript_json =
        r#"{"version":"1.0.0","segments":[{"startTime":0.0,"endTime":2.5,"speaker":"A","text":"Hello there."}]}"#;

    let secret = "JBSWY3DPEHPK3PXP";
    let code = code_at(secret, 1_700_000_000).expect("code");
    let html = "<p>Hello <b>world</b> &amp; friends<br>line two <a href=\"https://example.com\">link</a></p>";

    let cases: [BenchCase<'_>; 9] = [
        (
            "rss::parse_feed_bytes (50 items)",
            200,
            Box::new(|| {
                black_box(parse_feed_bytes(black_box(feed_bytes)).is_ok());
            }),
        ),
        (
            "rss::parse_duration_seconds",
            200_000,
            Box::new(|| {
                black_box(parse_duration_seconds(black_box("01:02:03")));
            }),
        ),
        (
            "rss::strip_html_tags",
            50_000,
            Box::new(|| {
                black_box(strip_html_tags(black_box(html)));
            }),
        ),
        (
            "support::totp::code_at",
            50_000,
            Box::new(|| {
                black_box(code_at(black_box(secret), black_box(1_700_000_000)));
            }),
        ),
        (
            "support::totp::verify_code",
            50_000,
            Box::new(|| {
                black_box(verify_code(
                    black_box(secret),
                    black_box(&code),
                    black_box(1_700_000_000),
                ));
            }),
        ),
        (
            "media::parse_byte_range",
            500_000,
            Box::new(|| {
                black_box(parse_byte_range(black_box("bytes=100-999"), black_box(10_000)).is_ok());
            }),
        ),
        (
            "transcript::parse_transcript (vtt)",
            50_000,
            Box::new(|| {
                black_box(parse_transcript(black_box(Some("text/vtt")), black_box(vtt)).is_ok());
            }),
        ),
        (
            "transcript::parse_transcript (srt)",
            50_000,
            Box::new(|| {
                black_box(parse_transcript(black_box(Some("application/srt")), black_box(srt)).is_ok());
            }),
        ),
        (
            "transcript::parse_transcript (json)",
            50_000,
            Box::new(|| {
                black_box(parse_transcript(black_box(Some("application/json")), black_box(transcript_json)).is_ok());
            }),
        ),
    ];

    // Warm up once, then report each benchmark.
    for (name, iterations, mut run) in cases {
        run();
        let started = Instant::now();
        for _ in 0..iterations {
            run();
        }
        report(name, iterations, started.elapsed());
    }
}
