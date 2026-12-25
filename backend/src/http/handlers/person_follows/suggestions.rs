use std::collections::{HashMap, HashSet};

use laravel::prelude::*;
use serde_json::json;

use crate::models::{PersonFollow, Podcast, User};

use super::keys::{PersonSummary, episode_persons_for_podcasts, merge_person, parse_persons};

const MAX_SUGGESTIONS: usize = 200;

/// Lists persons found in the accessible library that the current user does not follow yet.
///
/// # Errors
///
/// Returns a database error when the library or follows cannot be loaded.
pub async fn suggestions(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<serde_json::Value>>> {
    let allowed_podcast_ids = crate::services::access::accessible_podcast_ids(user.id).await?;
    if allowed_podcast_ids.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let followed: HashSet<String> = PersonFollow::query()
        .filter(PersonFollow::user_id.eq(user.id))
        .get()
        .await?
        .into_iter()
        .map(|follow| follow.person_key)
        .collect();

    let mut candidates: HashMap<String, PersonSummary> = HashMap::new();
    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(allowed_podcast_ids.clone()))
        .order_by(Podcast::id.asc())
        .get()
        .await?;
    for podcast in &podcasts {
        for person in parse_persons(podcast.persons.as_deref()) {
            merge_person(&mut candidates, person, Some(podcast.id));
        }
    }

    for row in episode_persons_for_podcasts(&allowed_podcast_ids).await? {
        for person in parse_persons(Some(&row.persons)) {
            merge_person(&mut candidates, person, Some(row.podcast_id));
        }
    }

    let mut entries: Vec<(String, PersonSummary)> = candidates
        .into_iter()
        .filter(|(key, _)| !followed.contains(key))
        .collect();
    entries.sort_by(|(left_key, left), (right_key, right)| {
        left.name_lower
            .cmp(&right.name_lower)
            .then_with(|| left_key.cmp(right_key))
    });
    entries.truncate(MAX_SUGGESTIONS);

    Ok(Json(
        entries
            .into_iter()
            .map(|(key, person)| {
                json!({
                    "key": key,
                    "name": person.name,
                    "role": person.role,
                    "group": person.group,
                    "href": person.href,
                    "img": person.img,
                })
            })
            .collect(),
    ))
}
