use std::collections::HashMap;

use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::{server_settings, transcripts};
use crate::models::{Episode, Podcast, User};
use crate::services::embeddings;

use super::store::{VectorHit, vector_store_for};
use super::{MAX_CANDIDATE_POOL, RRF_K, backend_name, embedding_model_label};

fn approx_snippet(content: &str, needle: &str, max_chars: usize) -> String {
    let trimmed = content.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if let Some((match_start, match_chars)) = crate::support::text::char_match_window(trimmed, needle) {
        let start = match_start.saturating_sub(max_chars / 3);
        let end = (match_start + match_chars + max_chars / 2).min(chars.len()).max(start);
        return chars[start..end].iter().collect();
    }
    trimmed.chars().take(max_chars).collect()
}

fn semantic_result_item(
    hit: &VectorHit,
    episode: &Episode,
    podcast: Option<&Podcast>,
    query: &str,
    source: &str,
) -> Value {
    json!({
        "episode_id": episode.id,
        "podcast_id": episode.podcast_id,
        "podcast_title": podcast.map(|podcast| podcast.title.clone()),
        "episode_title": episode.title,
        "image_url": crate::support::artwork::episode_artwork(episode, podcast),
        "published_at": episode.published_at,
        "snippet": approx_snippet(&hit.content, query, 260),
        "start_time": hit.start_time,
        "end_time": hit.end_time,
        "score": hit.score,
        "source": source,
    })
}

async fn accessible_episode_maps(
    user_id: u64,
    episode_ids: &[u64],
) -> laravel::Result<(HashMap<u64, Episode>, HashMap<u64, Podcast>)> {
    if episode_ids.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let podcast_ids = crate::services::access::accessible_podcast_ids(user_id).await?;
    if podcast_ids.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let episodes: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::id.is_in(episode_ids.to_vec()) & Episode::podcast_id.is_in(podcast_ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|episode| (episode.id, episode))
        .collect();
    let needed_podcast_ids: Vec<u64> = {
        let mut ids: Vec<u64> = episodes.values().map(|episode| episode.podcast_id).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    let podcasts: HashMap<u64, Podcast> = if needed_podcast_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(needed_podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };
    Ok((episodes, podcasts))
}

struct SemanticCandidates {
    items: Vec<Value>,
    semantic_available: bool,
    total_is_exact: bool,
    warning: Option<String>,
}

fn unavailable_candidates(warning: Option<String>) -> SemanticCandidates {
    SemanticCandidates {
        items: Vec::new(),
        semantic_available: false,
        total_is_exact: true,
        warning,
    }
}

async fn semantic_candidates(user: &User, mion: &Mion, query: &str, limit: usize) -> SemanticCandidates {
    let settings = server_settings::load_settings(mion).await;
    let config = server_settings::embedding_config(&settings);
    let (provider, model) = match embeddings::validate_config(&config) {
        Ok(value) => value,
        Err(err) => return unavailable_candidates(Some(err)),
    };
    let store = match vector_store_for(mion).await {
        Ok(store) => store,
        Err(err) => return unavailable_candidates(Some(err)),
    };
    let podcast_ids = match crate::services::access::accessible_podcast_ids(user.id).await {
        Ok(ids) => ids,
        Err(err) => return unavailable_candidates(Some(err.to_string())),
    };
    if podcast_ids.is_empty() {
        return SemanticCandidates {
            items: Vec::new(),
            semantic_available: true,
            total_is_exact: true,
            warning: None,
        };
    }
    let vector = match embeddings::embed_texts(&config, &[query.to_string()], mion.allow_private_urls).await {
        Ok(mut vectors) => match vectors.pop() {
            Some(vector) => vector,
            None => return unavailable_candidates(Some("Embedding provider returned no vector.".to_string())),
        },
        Err(err) => return unavailable_candidates(Some(format!("Embedding request failed: {err}"))),
    };
    let model_label = embedding_model_label(provider.as_str(), &model);
    let candidate_limit = limit.clamp(1, MAX_CANDIDATE_POOL);
    let hits = match store.search(vector, &model_label, candidate_limit, podcast_ids).await {
        Ok(hits) => hits,
        Err(err) => return unavailable_candidates(Some(format!("Vector search failed: {err}"))),
    };
    let total_is_exact = hits.len() < candidate_limit;
    let episode_ids: Vec<u64> = {
        let mut ids: Vec<u64> = hits.iter().map(|hit| hit.episode_id).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    let (episodes, podcasts) = match accessible_episode_maps(user.id, &episode_ids).await {
        Ok(maps) => maps,
        Err(err) => return unavailable_candidates(Some(err.to_string())),
    };
    let mut items = Vec::new();
    let mut seen_episodes = std::collections::HashSet::new();
    for hit in &hits {
        let Some(episode) = episodes.get(&hit.episode_id) else {
            continue;
        };
        if !seen_episodes.insert(episode.id) {
            continue;
        }
        items.push(semantic_result_item(
            hit,
            episode,
            podcasts.get(&episode.podcast_id),
            query,
            "semantic",
        ));
    }
    SemanticCandidates {
        items,
        semantic_available: true,
        total_is_exact,
        warning: None,
    }
}

/// Runs keyword, semantic, or hybrid (RRF) transcript search for a user.
///
/// # Errors
///
/// Returns a database error if keyword search fails.
pub async fn search_for_user(
    user: &User,
    mion: &Mion,
    query: &str,
    mode: &str,
    limit: u64,
    offset: u64,
) -> laravel::Result<Value> {
    let normalized_mode = match mode.trim().to_ascii_lowercase().as_str() {
        "keyword" => "keyword",
        "semantic" => "semantic",
        _ => "hybrid",
    };
    let limit_usize = usize::try_from(limit.max(1)).unwrap_or(20);
    let offset_usize = usize::try_from(offset).unwrap_or(0);
    let backend = backend_name(mion);

    if normalized_mode == "keyword" {
        let (items, total) = transcripts::run_search(user.id, query, limit, offset).await?;
        return Ok(json!({
            "results": items,
            "total": total,
            "total_is_exact": true,
            "mode_used": "keyword",
            "semantic_available": false,
            "warning": Value::Null,
            "vector_backend": backend,
        }));
    }

    let pool_size = offset_usize
        .saturating_add(limit_usize)
        .clamp(50, MAX_CANDIDATE_POOL);
    let keyword_limit = u64::try_from(pool_size).unwrap_or(1000);
    let (keyword_items, _) = transcripts::run_search(user.id, query, keyword_limit, 0).await?;
    let candidates = semantic_candidates(user, mion, query, pool_size).await;

    if normalized_mode == "semantic" {
        if !candidates.semantic_available {
            let (items, total) = transcripts::run_search(user.id, query, limit, offset).await?;
            return Ok(json!({
                "results": items,
                "total": total,
                "total_is_exact": true,
                "mode_used": "keyword",
                "semantic_available": false,
                "warning": candidates.warning,
                "vector_backend": backend,
            }));
        }
        let total = u64::try_from(candidates.items.len()).unwrap_or(u64::MAX);
        let total_is_exact = candidates.total_is_exact;
        let items: Vec<Value> = candidates
            .items
            .into_iter()
            .skip(offset_usize)
            .take(limit_usize)
            .collect();
        return Ok(json!({
            "results": items,
            "total": total,
            "total_is_exact": total_is_exact,
            "mode_used": "semantic",
            "semantic_available": true,
            "warning": candidates.warning,
            "vector_backend": backend,
        }));
    }

    // Hybrid: keyword and semantic candidates fused by Reciprocal Rank Fusion.
    let mut fused: HashMap<String, (Value, f64)> = HashMap::new();
    for (rank, item) in keyword_items.into_iter().enumerate() {
        let Some(episode_id) = item.get("episode_id").and_then(Value::as_u64) else {
            continue;
        };
        let key = format!("ep:{episode_id}");
        let contribution = 1.0 / (RRF_K + (rank + 1) as f64);
        let entry = fused.entry(key).or_insert_with(|| {
            let mut value = item.clone();
            if let Some(obj) = value.as_object_mut() {
                obj.insert("source".to_string(), json!("keyword"));
            }
            (value, 0.0)
        });
        entry.1 += contribution;
    }
    let semantic_available = candidates.semantic_available;
    let semantic_warning = candidates.warning;
    let semantic_total_is_exact = candidates.total_is_exact;
    for (rank, item) in candidates.items.into_iter().enumerate() {
        let Some(episode_id) = item.get("episode_id").and_then(Value::as_u64) else {
            continue;
        };
        let key = format!("ep:{episode_id}");
        let contribution = 1.0 / (RRF_K + (rank + 1) as f64);
        match fused.get_mut(&key) {
            Some(entry) => {
                entry.1 += contribution;
                if let Some(obj) = entry.0.as_object_mut() {
                    obj.insert("source".to_string(), json!("hybrid"));
                }
            }
            None => {
                let mut value = item;
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("source".to_string(), json!("hybrid"));
                }
                fused.insert(key, (value, contribution));
            }
        }
    }
    let mut combined: Vec<(Value, f64)> = fused.into_values().collect();
    combined.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let left_title = left.0.get("episode_title").and_then(Value::as_str).unwrap_or("");
                let right_title = right.0.get("episode_title").and_then(Value::as_str).unwrap_or("");
                right_title.cmp(left_title)
            })
    });
    let total = u64::try_from(combined.len()).unwrap_or(u64::MAX);
    let total_is_exact = if semantic_available {
        semantic_total_is_exact
    } else {
        true
    };
    let items: Vec<Value> = combined
        .into_iter()
        .skip(offset_usize)
        .take(limit_usize)
        .map(|(mut value, score)| {
            if let Some(obj) = value.as_object_mut() {
                obj.insert("score".to_string(), json!(score));
            }
            value
        })
        .collect();
    Ok(json!({
        "results": items,
        "total": total,
        "total_is_exact": total_is_exact,
        "mode_used": if semantic_available { "hybrid" } else { "keyword" },
        "semantic_available": semantic_available,
        "warning": semantic_warning,
        "vector_backend": backend,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approx_snippet_handles_expanding_lowercase_without_panicking() {
        let content = format!("{}x", "İ".repeat(100));
        let snippet = approx_snippet(&content, "x", 260);
        assert!(snippet.contains('x'));
    }
}
