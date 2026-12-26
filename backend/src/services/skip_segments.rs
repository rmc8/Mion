use std::collections::{HashMap, HashSet};

use laravel::model::create;
use serde::Deserialize;

use crate::config::mion::Mion;
use crate::http::handlers::server_settings;
use crate::models::{Episode, EpisodeSkipSegment, EpisodeTranscript, Podcast};
use crate::services::semantic;
use crate::services::transcript::TranscriptSegment;

const MIN_REPEAT_CHARS: usize = 16;
const MIN_KEYWORD_CHARS: usize = 12;
const MAX_LLM_SEGMENTS: usize = 20;
const MAX_LLM_PROMPT_CHARS: usize = 60_000;

const AD_KEYWORDS: &[&str] = &[
    "sponsor",
    "sponsored",
    "promo code",
    "promotion",
    "discount",
    "coupon",
    "use code",
    "brought to you by",
    "this episode is brought",
    "ad-free",
    "ad free",
    "affiliate",
    "広告",
    "スポンサー",
    "提供",
    "クーポン",
    "プロモーション",
    "割引",
    "番組を応援",
];

#[derive(Debug, Default)]
pub struct DetectionReport {
    pub chapters: usize,
    pub repeats: usize,
    pub keywords: usize,
    pub llm: usize,
    pub inserted: usize,
}

struct Candidate {
    start_time: f64,
    end_time: f64,
    title: String,
    source: &'static str,
    confidence: Option<f64>,
}

impl Candidate {
    fn new(start_time: f64, end_time: f64, title: String, source: &'static str, confidence: f64) -> Option<Self> {
        if !start_time.is_finite() || !end_time.is_finite() || end_time <= start_time || start_time < 0.0 {
            return None;
        }
        Some(Self {
            start_time,
            end_time,
            title,
            source,
            confidence: Some(confidence),
        })
    }
}

/// Detects ad/sponsor chapter titles using word tokens and Japanese keywords.
#[must_use]
pub fn is_ad_chapter_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    for token in lower.split(|c: char| !c.is_alphanumeric()) {
        if matches!(
            token,
            "ad" | "ads" | "sponsor" | "sponsored" | "promo" | "promotion" | "pr" | "cm"
        ) {
            return true;
        }
    }
    lower.contains("広告") || lower.contains("スポンサー") || lower.contains("提供")
}

/// Returns `true` when two time spans overlap enough to be considered the same segment.
#[must_use]
pub fn segments_overlap(a_start: f64, a_end: f64, b_start: f64, b_end: f64) -> bool {
    let overlap = a_end.min(b_end) - a_start.max(b_start);
    overlap > 0.5 || ((a_start - b_start).abs() < 1.0 && (a_end - b_end).abs() < 1.0)
}

fn normalize_text(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn clean_title(text: &str, fallback: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    trimmed.chars().take(80).collect()
}

fn transcript_segments(row: &EpisodeTranscript) -> Vec<TranscriptSegment> {
    if let Some(raw) = row.segments.as_deref()
        && let Ok(segments) = serde_json::from_str::<Vec<TranscriptSegment>>(raw)
        && !segments.is_empty()
    {
        return segments;
    }
    vec![TranscriptSegment {
        start_time: 0.0,
        end_time: None,
        text: row.content.clone(),
    }]
}

fn segment_end(segments: &[TranscriptSegment], index: usize, duration: Option<f64>) -> f64 {
    let segment = &segments[index];
    if let Some(end) = segment.end_time
        && end > segment.start_time
    {
        return end;
    }
    if let Some(next) = segments.get(index + 1)
        && next.start_time > segment.start_time
    {
        return next.start_time;
    }
    duration
        .filter(|seconds| *seconds > segment.start_time)
        .unwrap_or(segment.start_time + 15.0)
}

fn contains_ad_keyword(text: &str) -> bool {
    let lower = text.to_lowercase();
    AD_KEYWORDS.iter().any(|keyword| lower.contains(keyword))
}

fn chapter_candidates(chapters: &[(f64, String)], duration: Option<f64>) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for (index, (start, title)) in chapters.iter().enumerate() {
        if !is_ad_chapter_title(title) {
            continue;
        }
        let end = chapters
            .get(index + 1)
            .map_or_else(|| duration.unwrap_or(start + 60.0), |(next, _)| *next);
        let end = if end > *start { end } else { start + 60.0 };
        if let Some(candidate) = Candidate::new(*start, end, title.clone(), "chapters", 0.9) {
            candidates.push(candidate);
        }
    }
    candidates
}

async fn transcript_candidates(episode: &Episode, duration: Option<f64>) -> Vec<Candidate> {
    let Some(row) = EpisodeTranscript::first_where(EpisodeTranscript::episode_id.eq(episode.id))
        .await
        .ok()
        .flatten()
    else {
        return Vec::new();
    };
    let segments = transcript_segments(&row);

    let other_texts = other_episode_texts(episode).await;
    let mut counts: HashMap<String, usize> = HashMap::new();
    for segment in &segments {
        let normalized = normalize_text(&segment.text);
        if normalized.chars().count() >= MIN_REPEAT_CHARS {
            *counts.entry(normalized).or_insert(0) += 1;
        }
    }

    let mut candidates = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        let normalized = normalize_text(&segment.text);
        let length = normalized.chars().count();
        if length < MIN_KEYWORD_CHARS {
            continue;
        }
        let end = segment_end(&segments, index, duration);
        let text_title = clean_title(&segment.text, "Detected segment");

        let repeated_across = length >= MIN_REPEAT_CHARS && other_texts.contains(&normalized);
        let repeated_inside = length >= MIN_REPEAT_CHARS && counts.get(&normalized).copied().unwrap_or(0) >= 2;
        if repeated_across || repeated_inside {
            let confidence = if repeated_across { 0.75 } else { 0.6 };
            if let Some(candidate) = Candidate::new(
                segment.start_time,
                end,
                text_title.clone(),
                "transcript_repeat",
                confidence,
            ) {
                candidates.push(candidate);
            }
        } else if contains_ad_keyword(&segment.text)
            && let Some(candidate) =
                Candidate::new(segment.start_time, end, text_title.clone(), "transcript_keywords", 0.55)
        {
            candidates.push(candidate);
        }
    }
    candidates
}

async fn other_episode_texts(episode: &Episode) -> HashSet<String> {
    let Ok(episodes) = Episode::query()
        .filter(Episode::podcast_id.eq(episode.podcast_id) & Episode::id.ne(episode.id))
        .get()
        .await
    else {
        return HashSet::new();
    };
    let episode_ids: Vec<u64> = episodes.into_iter().map(|item| item.id).collect();
    if episode_ids.is_empty() {
        return HashSet::new();
    }
    let Ok(rows) = EpisodeTranscript::query()
        .filter(EpisodeTranscript::episode_id.is_in(episode_ids))
        .get()
        .await
    else {
        return HashSet::new();
    };
    let mut texts = HashSet::new();
    for row in rows {
        for segment in transcript_segments(&row) {
            let normalized = normalize_text(&segment.text);
            if normalized.chars().count() >= MIN_REPEAT_CHARS {
                texts.insert(normalized);
            }
        }
    }
    texts
}

#[derive(Debug, Deserialize)]
struct LlmSegment {
    start_time: f64,
    end_time: f64,
    #[serde(default)]
    title: String,
}

fn parse_llm_segments(raw: &str) -> Vec<(f64, f64, String)> {
    let trimmed = raw.trim();
    let start = trimmed.find('[');
    let end = trimmed.rfind(']');
    let Some(json_slice) = start
        .zip(end)
        .and_then(|(start, end)| (end > start).then(|| &trimmed[start..=end]))
    else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<Vec<LlmSegment>>(json_slice) else {
        return Vec::new();
    };
    parsed
        .into_iter()
        .map(|item| (item.start_time, item.end_time, item.title))
        .collect()
}

async fn llm_candidates(episode: &Episode, duration: Option<f64>, mion: &Mion) -> Vec<Candidate> {
    let Some(row) = EpisodeTranscript::first_where(EpisodeTranscript::episode_id.eq(episode.id))
        .await
        .ok()
        .flatten()
    else {
        return Vec::new();
    };
    let segments = transcript_segments(&row);
    if segments.is_empty() {
        return Vec::new();
    }
    let mut prompt_lines = Vec::new();
    let mut used_chars = 0usize;
    for segment in &segments {
        let end = segment.end_time.unwrap_or(segment.start_time);
        let line = format!(
            "[{:.1}-{:.1}] {}",
            segment.start_time,
            end,
            segment.text.trim().replace('\n', " ")
        );
        if used_chars + line.len() > MAX_LLM_PROMPT_CHARS {
            break;
        }
        used_chars += line.len();
        prompt_lines.push(line);
    }
    let settings = server_settings::load_settings(mion).await;
    let system = "You detect advertisements, sponsorship reads, and repeated jingles in podcast transcripts. Return ONLY a JSON array of objects like {\"start_time\": number, \"end_time\": number, \"title\": string} using seconds from the transcript timestamps. Return [] when there is nothing to skip.";
    let user = format!("Transcript segments:\n{}", prompt_lines.join("\n"));
    let response = match semantic::chat_for_settings(&settings, system, &user, mion.allow_private_urls).await {
        Ok(response) => response,
        Err(err) => {
            tracing::debug!(episode_id = episode.id, error = %err, "LLM skip-segment detection skipped");
            return Vec::new();
        }
    };

    let mut candidates = Vec::new();
    for (start, end, title) in parse_llm_segments(&response).into_iter().take(MAX_LLM_SEGMENTS) {
        let (start, mut end) = (start.max(0.0), end);
        if let Some(duration) = duration {
            end = end.min(duration);
        }
        let title = clean_title(&title, "Sponsored segment");
        if let Some(candidate) = Candidate::new(start, end, title, "llm", 0.7) {
            candidates.push(candidate);
        }
    }
    candidates
}

/// Detects and stores skip segments for an episode from chapters, transcript repetition,
/// keyword heuristics, and the optional configured LLM.
///
/// # Errors
///
/// Returns a database error when loading or storing segments fails.
pub async fn detect_episode(
    episode: &Episode,
    chapters: &[(f64, String)],
    mion: &Mion,
) -> laravel::Result<DetectionReport> {
    if let Some(podcast) = Podcast::find(episode.podcast_id).await?
        && !podcast.skip_segments_enabled
    {
        return Ok(DetectionReport::default());
    }

    let duration = episode
        .duration_seconds
        .filter(|value| *value > 0)
        .map(|value| value as f64);
    let existing = EpisodeSkipSegment::query()
        .filter(EpisodeSkipSegment::episode_id.eq(episode.id))
        .get()
        .await?;

    let mut report = DetectionReport::default();
    let mut candidates = chapter_candidates(chapters, duration);
    report.chapters = candidates.len();
    let transcript = transcript_candidates(episode, duration).await;
    report.repeats = transcript
        .iter()
        .filter(|candidate| candidate.source == "transcript_repeat")
        .count();
    report.keywords = transcript
        .iter()
        .filter(|candidate| candidate.source == "transcript_keywords")
        .count();
    candidates.extend(transcript);
    let llm = llm_candidates(episode, duration, mion).await;
    report.llm = llm.len();
    candidates.extend(llm);

    let mut accepted: Vec<(f64, f64)> = existing.iter().map(|row| (row.start_time, row.end_time)).collect();
    for candidate in candidates {
        if accepted
            .iter()
            .any(|(start, end)| segments_overlap(candidate.start_time, candidate.end_time, *start, *end))
        {
            continue;
        }
        accepted.push((candidate.start_time, candidate.end_time));
        create!(EpisodeSkipSegment {
            episode_id: episode.id,
            start_time: candidate.start_time,
            end_time: candidate.end_time,
            category: "ad",
            title: &candidate.title,
            source: candidate.source,
            confidence: candidate.confidence,
        })
        .await?;
        report.inserted += 1;
    }
    Ok(report)
}
