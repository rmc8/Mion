use std::hint::black_box;

use app::http::handlers::media::parse_byte_range;
use app::http::handlers::opml::extract_opml_xml_urls;
use app::services::rss::parse_feed_bytes;
use app::services::transcript::parse_transcript;
use app::services::youtube::{is_youtube_url, video_id_from_youtube_url};
use app::support::storage::sanitize_filename_component;
use app::support::totp::verify_code;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, upper: usize) -> usize {
        if upper == 0 {
            return 0;
        }
        (self.next() as usize) % upper
    }
}

fn random_text(rng: &mut Rng, max_len: usize) -> String {
    let len = rng.below(max_len + 1);
    let alphabet: Vec<char> =
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 :/?#&=.-_<>\"'{}[]\\\n\t日本語é🙂"
            .chars()
            .collect();
    (0..len).map(|_| alphabet[rng.below(alphabet.len())]).collect()
}

fn random_bytes(rng: &mut Rng, max_len: usize) -> Vec<u8> {
    let len = rng.below(max_len + 1);
    (0..len).map(|_| (rng.next() & 0xff) as u8).collect()
}

const VALID_FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0" xmlns:media="http://search.yahoo.com/mrss/">
  <channel>
    <title>Fuzz Show</title>
    <item>
      <guid>ep-1</guid>
      <title>Episode One</title>
      <enclosure url="https://example.com/ep1.mp3" length="123" type="audio/mpeg" />
      <media:content url="https://example.com/ep1.mp4" type="video/mp4" />
      <podcast:chapters url="https://example.com/chapters.json" type="application/json+chapters" />
      <podcast:transcript url="https://example.com/ep1.vtt" type="text/vtt" language="en" />
    </item>
  </channel>
</rss>"#;

#[test]
fn parsers_should_not_panic_on_fuzzed_inputs() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);

    // Random bytes to the RSS/Atom parser.
    for _ in 0..600 {
        let bytes = random_bytes(&mut rng, 512);
        let _ = black_box(parse_feed_bytes(&bytes));
    }

    // Mutations of a valid feed: byte flips, truncation, and insertion of random text.
    let base = VALID_FEED.as_bytes();
    for _ in 0..600 {
        let mut bytes = base.to_vec();
        match rng.below(3) {
            0 => {
                let flips = 1 + rng.below(8);
                for _ in 0..flips {
                    if bytes.is_empty() {
                        break;
                    }
                    let index = rng.below(bytes.len());
                    bytes[index] ^= 1 << rng.below(8);
                }
            }
            1 => {
                let cut = rng.below(bytes.len() + 1);
                bytes.truncate(cut);
            }
            _ => {
                let index = rng.below(bytes.len() + 1);
                let text = random_text(&mut rng, 24);
                bytes.splice(index..index, text.into_bytes());
            }
        }
        let _ = black_box(parse_feed_bytes(&bytes));
    }

    // Range header parser and TOTP verifier.
    for _ in 0..800 {
        let header = random_text(&mut rng, 32);
        let length = rng.next() % 1_000_000;
        let _ = black_box(parse_byte_range(&header, length));
        let code = random_text(&mut rng, 12);
        let secret = random_text(&mut rng, 24);
        let _ = black_box(verify_code(&secret, &code, rng.next()));
    }

    // Transcript parsers over random bodies and hints.
    let hints = [
        None,
        Some("application/json"),
        Some("text/vtt"),
        Some("application/srt"),
        Some("text/plain"),
    ];
    for _ in 0..600 {
        let body = random_text(&mut rng, 400);
        let hint = hints[rng.below(hints.len())];
        let _ = black_box(parse_transcript(hint, &body));
    }

    // OPML extraction and filename sanitization.
    for _ in 0..600 {
        let xml = random_text(&mut rng, 300);
        let _ = black_box(extract_opml_xml_urls(&xml));
        let name = random_text(&mut rng, 48);
        let _ = black_box(sanitize_filename_component(&name));
    }

    // YouTube URL helpers.
    for _ in 0..800 {
        let input = random_text(&mut rng, 64);
        let _ = black_box(is_youtube_url(&input));
        let _ = black_box(video_id_from_youtube_url(&input));
    }
}
