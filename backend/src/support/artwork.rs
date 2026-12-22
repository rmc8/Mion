use serde_json::{Value, json};

use crate::models::{Episode, Podcast};

/// Returns the episode artwork, falling back to the owning podcast image.
#[must_use]
pub fn episode_artwork<'a>(episode: &'a Episode, podcast: Option<&'a Podcast>) -> Option<&'a str> {
    episode
        .image_url
        .as_deref()
        .or_else(|| podcast.and_then(|show| show.image_url.as_deref()))
}

/// Serializes an episode with the podcast image fallback and podcast title applied.
#[must_use]
pub fn episode_value(episode: &Episode, podcast: Option<&Podcast>) -> Value {
    let artwork = episode_artwork(episode, podcast);
    let mut value = serde_json::to_value(episode).unwrap_or_else(|_| json!({}));
    if let Some(object) = value.as_object_mut() {
        object.insert("image_url".to_string(), json!(artwork));
        object.insert(
            "podcast_title".to_string(),
            json!(podcast.map(|show| show.title.as_str())),
        );
    }
    value
}
