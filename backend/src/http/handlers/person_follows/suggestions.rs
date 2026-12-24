use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::prelude::*;
use serde_json::json;

use crate::models::{PersonFollow, Podcast, User};
use crate::services::rss;

use super::keys::{collect_suggestion, parse_persons};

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

    let mut candidates: HashMap<String, rss::Person> = HashMap::new();
    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(allowed_podcast_ids.clone()))
        .get()
        .await?;
    for podcast in &podcasts {
        for person in parse_persons(podcast.persons.as_deref()) {
            collect_suggestion(&mut candidates, &followed, person);
        }
    }

    let allowed: HashSet<u64> = allowed_podcast_ids.into_iter().collect();
    let rows: Vec<EpisodePersonsRow> =
        db::query!("SELECT id, podcast_id, persons FROM episodes WHERE persons IS NOT NULL")
            .select_as()
            .await?;
    for row in rows.into_iter().filter(|row| allowed.contains(&row.podcast_id)) {
        for person in parse_persons(row.persons.as_deref()) {
            collect_suggestion(&mut candidates, &followed, person);
        }
    }

    let mut entries: Vec<(String, rss::Person)> = candidates.into_iter().collect();
    entries.sort_by(|(left_key, left), (right_key, right)| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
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

#[derive(db::FromRow)]
struct EpisodePersonsRow {
    #[allow(dead_code)]
    id: u64,
    podcast_id: u64,
    persons: Option<String>,
}
