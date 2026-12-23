use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Episode, PersonFollow, Podcast, User};
use crate::services::rss;
use crate::support::api_error::ApiError;

const MAX_EPISODES: u64 = 100;
const MAX_SUGGESTIONS: usize = 200;
const MAX_NAME_CHARS: usize = 200;
const MAX_LABEL_CHARS: usize = 100;
const MAX_URL_CHARS: usize = 2048;

#[laravel::input]
#[validate(authenticated)]
pub struct CreatePersonFollowRequest {
    pub name: String,
    pub role: Option<String>,
    pub group_name: Option<String>,
    pub href: Option<String>,
    pub img: Option<String>,
}

/// Builds a stable identity key for a Podcasting 2.0 person.
///
/// Uses the `href` when present (normalized), otherwise the lowercase name, so the
/// same host can be recognised across shows.
#[must_use]
pub fn person_key(name: &str, href: Option<&str>) -> String {
    if let Some(href) = href.map(str::trim).filter(|value| !value.is_empty()) {
        let normalized = href.trim_end_matches('/').to_ascii_lowercase();
        return format!("href:{normalized}");
    }
    format!("name:{}", name.trim().to_lowercase())
}

fn parse_persons(raw: Option<&str>) -> Vec<rss::Person> {
    raw.and_then(|text| serde_json::from_str::<Vec<rss::Person>>(text).ok())
        .unwrap_or_default()
}

fn person_matches(persons: &[rss::Person], key: &str) -> bool {
    persons
        .iter()
        .any(|person| person_key(&person.name, person.href.as_deref()) == key)
}

/// Returns the person keys the user follows.
///
/// # Errors
///
/// Returns a database error when follows cannot be loaded.
pub(crate) async fn followed_keys(user_id: u64) -> laravel::Result<HashSet<String>> {
    Ok(PersonFollow::query()
        .filter(PersonFollow::user_id.eq(user_id))
        .get()
        .await?
        .into_iter()
        .map(|follow| follow.person_key)
        .collect())
}

pub(crate) fn persons_match_keys(raw: Option<&str>, keys: &HashSet<String>) -> bool {
    parse_persons(raw)
        .iter()
        .any(|person| keys.contains(&person_key(&person.name, person.href.as_deref())))
}

pub(crate) fn podcast_matches_keys(podcast: &Podcast, keys: &HashSet<String>) -> bool {
    persons_match_keys(podcast.persons.as_deref(), keys)
}

pub(crate) fn podcast_person_keys(podcast: &Podcast) -> HashSet<String> {
    parse_persons(podcast.persons.as_deref())
        .iter()
        .map(|person| person_key(&person.name, person.href.as_deref()))
        .collect()
}

pub(crate) fn episode_matches_keys(episode: &Episode, keys: &HashSet<String>) -> bool {
    persons_match_keys(episode.persons.as_deref(), keys)
}

fn follow_json(follow: &PersonFollow) -> serde_json::Value {
    json!({
        "id": follow.id,
        "key": follow.person_key,
        "name": follow.name,
        "role": follow.role,
        "group": follow.group_name,
        "href": follow.href,
        "img": follow.img,
    })
}

fn clean_optional(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn clean_label(value: Option<String>) -> Option<String> {
    clean_optional(value).map(|value| {
        if value.chars().count() <= MAX_LABEL_CHARS {
            value
        } else {
            value.chars().take(MAX_LABEL_CHARS).collect()
        }
    })
}

fn clean_url(value: Option<String>, field: &str) -> Result<Option<String>, ApiError> {
    let Some(raw) = clean_optional(value) else {
        return Ok(None);
    };
    if raw.chars().count() > MAX_URL_CHARS {
        return Err(ApiError::bad_request(format!(
            "{field} must be {MAX_URL_CHARS} characters or fewer."
        )));
    }
    if !matches!(url::Url::parse(&raw), Ok(url) if matches!(url.scheme(), "http" | "https")) {
        return Err(ApiError::bad_request(format!("{field} must be an http or https URL.")));
    }
    Ok(Some(raw))
}

/// Lists the current user's followed Podcasting 2.0 persons.
///
/// # Errors
///
/// Returns a database error when the follows cannot be loaded.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<serde_json::Value>>> {
    let follows = PersonFollow::query()
        .filter(PersonFollow::user_id.eq(user.id))
        .order_by(PersonFollow::name.asc())
        .order_by(PersonFollow::id.asc())
        .get()
        .await?;
    Ok(Json(follows.iter().map(follow_json).collect()))
}

/// Follows a person, or refreshes the stored metadata when already followed.
///
/// # Errors
///
/// Returns a database error when the follow cannot be stored.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CreatePersonFollowRequest>,
) -> laravel::Result<Response> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Ok(ApiError::bad_request("name must not be empty.").into_response());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Ok(
            ApiError::bad_request(format!("name must be {MAX_NAME_CHARS} characters or fewer.")).into_response(),
        );
    }
    let href = match clean_url(input.href, "href") {
        Ok(value) => value,
        Err(err) => return Ok(err.into_response()),
    };
    let img = match clean_url(input.img, "img") {
        Ok(value) => value,
        Err(err) => return Ok(err.into_response()),
    };
    let key = person_key(&name, href.as_deref());
    let role = clean_label(input.role);
    let group_name = clean_label(input.group_name);

    let result = db::transaction(async |_| {
        if let Some(mut existing) =
            PersonFollow::first_where(PersonFollow::user_id.eq(user.id) & PersonFollow::person_key.eq(&key)).await?
        {
            update!(existing {
                name: &name,
                role: role.as_deref(),
                group_name: group_name.as_deref(),
                href: href.as_deref(),
                img: img.as_deref(),
            })
            .await?;
            return Ok((existing, false));
        }

        let follow = create!(PersonFollow {
            user_id: user.id,
            person_key: &key,
            name: &name,
            role: role.as_deref(),
            group_name: group_name.as_deref(),
            href: href.as_deref(),
            img: img.as_deref(),
        })
        .await?;
        Ok((follow, true))
    })
    .await;

    let (follow, created) = match result {
        Ok(value) => value,
        Err(err) => {
            // A concurrent request may have inserted the same key; update it instead of failing.
            if let Some(mut existing) =
                PersonFollow::first_where(PersonFollow::user_id.eq(user.id) & PersonFollow::person_key.eq(&key)).await?
            {
                update!(existing {
                    name: &name,
                    role: role.as_deref(),
                    group_name: group_name.as_deref(),
                    href: href.as_deref(),
                    img: img.as_deref(),
                })
                .await?;
                return Ok(Json(follow_json(&existing)).into_response());
            }
            return Err(err);
        }
    };
    if created {
        Ok((StatusCode::CREATED, Json(follow_json(&follow))).into_response())
    } else {
        Ok(Json(follow_json(&follow)).into_response())
    }
}

/// Removes a followed person owned by the current user.
///
/// # Errors
///
/// Returns a database error when the follow cannot be deleted.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(follow) = PersonFollow::first_where(PersonFollow::id.eq(id) & PersonFollow::user_id.eq(user.id)).await?
    else {
        return Ok(ApiError::not_found("Followed person not found.").into_response());
    };
    follow.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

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

fn collect_suggestion(candidates: &mut HashMap<String, rss::Person>, followed: &HashSet<String>, person: rss::Person) {
    let name = person.name.trim().to_string();
    if name.is_empty() {
        return;
    }
    let key = person_key(&name, person.href.as_deref());
    if followed.contains(&key) {
        return;
    }
    match candidates.entry(key) {
        std::collections::hash_map::Entry::Occupied(mut entry) => {
            let existing = entry.get_mut();
            if existing.role.is_none() {
                existing.role = person.role;
            }
            if existing.group.is_none() {
                existing.group = person.group;
            }
            if existing.img.is_none() {
                existing.img = person.img;
            }
            if existing.href.is_none() {
                existing.href = person.href;
            }
        }
        std::collections::hash_map::Entry::Vacant(entry) => {
            let mut person = person;
            person.name = name;
            entry.insert(person);
        }
    }
}

/// Lists podcasts and episodes featuring a followed person across the accessible library.
///
/// # Errors
///
/// Returns a database error when the podcasts or episodes cannot be loaded.
pub async fn episodes(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(follow) = PersonFollow::first_where(PersonFollow::id.eq(id) & PersonFollow::user_id.eq(user.id)).await?
    else {
        return Ok(ApiError::not_found("Followed person not found.").into_response());
    };

    let allowed_podcast_ids = crate::services::access::accessible_podcast_ids(user.id).await?;
    if allowed_podcast_ids.is_empty() {
        return Ok(Json(json!({
            "follow": follow_json(&follow),
            "podcasts": [],
            "episodes": [],
        }))
        .into_response());
    }

    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(allowed_podcast_ids.clone()))
        .order_by(Podcast::title.asc())
        .get()
        .await?;
    let matched_podcasts = matched_podcast_ids(&podcasts, &follow.person_key);
    let matched_episode_ids = matched_episode_ids(&allowed_podcast_ids, &follow.person_key).await?;
    let matched_episodes = load_matched_episodes(&matched_podcasts, &matched_episode_ids).await?;

    Ok(Json(build_follow_response(
        &follow,
        &podcasts,
        &matched_podcasts,
        matched_episodes,
    ))
    .into_response())
}

fn matched_podcast_ids(podcasts: &[Podcast], key: &str) -> HashSet<u64> {
    podcasts
        .iter()
        .filter(|podcast| person_matches(&parse_persons(podcast.persons.as_deref()), key))
        .map(|podcast| podcast.id)
        .collect()
}

#[derive(db::FromRow)]
struct EpisodePersonsRow {
    id: u64,
    podcast_id: u64,
    persons: Option<String>,
}

async fn matched_episode_ids(allowed_podcast_ids: &[u64], key: &str) -> laravel::Result<HashSet<u64>> {
    let allowed: HashSet<u64> = allowed_podcast_ids.iter().copied().collect();
    let rows: Vec<EpisodePersonsRow> =
        db::query!("SELECT id, podcast_id, persons FROM episodes WHERE persons IS NOT NULL")
            .select_as()
            .await?;
    Ok(rows
        .into_iter()
        .filter(|row| allowed.contains(&row.podcast_id) && person_matches(&parse_persons(row.persons.as_deref()), key))
        .map(|row| row.id)
        .collect())
}

async fn load_matched_episodes(
    matched_podcast_ids: &HashSet<u64>,
    matched_episode_ids: &HashSet<u64>,
) -> laravel::Result<Vec<Episode>> {
    let mut matched_episodes: Vec<Episode> = Vec::new();
    if !matched_podcast_ids.is_empty() {
        let ids: Vec<u64> = matched_podcast_ids.iter().copied().collect();
        matched_episodes.extend(
            Episode::query()
                .filter(Episode::podcast_id.is_in(ids))
                .order_by(Episode::published_at.desc())
                .order_by(Episode::id.desc())
                .limit(MAX_EPISODES)
                .get()
                .await?,
        );
    }
    if !matched_episode_ids.is_empty() {
        let seen: HashSet<u64> = matched_episodes.iter().map(|episode| episode.id).collect();
        let episode_ids: Vec<u64> = matched_episode_ids
            .iter()
            .copied()
            .filter(|episode_id| !seen.contains(episode_id))
            .collect();
        if !episode_ids.is_empty() {
            matched_episodes.extend(
                Episode::query()
                    .filter(Episode::id.is_in(episode_ids))
                    .order_by(Episode::published_at.desc())
                    .order_by(Episode::id.desc())
                    .limit(MAX_EPISODES)
                    .get()
                    .await?,
            );
        }
    }
    matched_episodes.sort_by_key(|episode| (Reverse(episode.published_at), Reverse(episode.id)));
    matched_episodes.truncate(usize::try_from(MAX_EPISODES).unwrap_or(usize::MAX));
    Ok(matched_episodes)
}

fn build_follow_response(
    follow: &PersonFollow,
    podcasts: &[Podcast],
    matched_podcast_ids: &HashSet<u64>,
    matched_episodes: Vec<Episode>,
) -> serde_json::Value {
    let podcasts_by_id: HashMap<u64, &Podcast> = podcasts.iter().map(|podcast| (podcast.id, podcast)).collect();
    let mut podcast_ids: HashSet<u64> = matched_podcast_ids.clone();
    for episode in &matched_episodes {
        podcast_ids.insert(episode.podcast_id);
    }

    let mut podcasts_json: Vec<serde_json::Value> = podcast_ids
        .into_iter()
        .filter_map(|podcast_id| podcasts_by_id.get(&podcast_id))
        .map(|podcast| {
            json!({
                "id": podcast.id,
                "title": podcast.title,
                "image_url": podcast.image_url,
            })
        })
        .collect();
    podcasts_json.sort_by(|left, right| left["title"].as_str().cmp(&right["title"].as_str()));

    let episodes_json: Vec<serde_json::Value> = matched_episodes
        .into_iter()
        .map(|episode| {
            let podcast = podcasts_by_id.get(&episode.podcast_id);
            json!({
                "id": episode.id,
                "title": episode.title,
                "podcast_id": episode.podcast_id,
                "podcast_title": podcast.map(|value| value.title.as_str()),
                "image_url": episode
                    .image_url
                    .as_deref()
                    .or_else(|| podcast.and_then(|value| value.image_url.as_deref())),
                "duration_seconds": episode.duration_seconds,
                "published_at": episode.published_at,
            })
        })
        .collect();

    json!({
        "follow": follow_json(follow),
        "podcasts": podcasts_json,
        "episodes": episodes_json,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn person_key_should_prefer_normalized_href() {
        assert_eq!(
            person_key("Alice", Some("https://Example.com/Alice/")),
            "href:https://example.com/alice"
        );
        assert_eq!(person_key(" Alice ", None), "name:alice");
        assert_eq!(person_key("Bob", Some("  ")), "name:bob");
    }

    #[test]
    fn person_matches_should_match_name_or_href() {
        let persons = vec![
            rss::Person {
                name: "Alice".to_string(),
                href: Some("https://example.com/alice".to_string()),
                ..rss::Person::default()
            },
            rss::Person {
                name: "Bob".to_string(),
                ..rss::Person::default()
            },
        ];
        assert!(person_matches(&persons, "href:https://example.com/alice"));
        assert!(person_matches(&persons, "name:bob"));
        assert!(!person_matches(&persons, "name:carol"));
    }

    #[test]
    fn clean_url_should_accept_only_http_and_https() {
        assert_eq!(
            clean_url(Some(" https://example.com/alice ".to_string()), "href").unwrap(),
            Some("https://example.com/alice".to_string())
        );
        assert!(clean_url(Some("javascript:alert(1)".to_string()), "img").is_err());
        assert_eq!(clean_url(Some("   ".to_string()), "img").unwrap(), None);
    }

    #[test]
    fn clean_label_should_truncate_by_characters() {
        let long = "あ".repeat(MAX_LABEL_CHARS + 10);
        let cleaned = clean_label(Some(long)).expect("label");
        assert_eq!(cleaned.chars().count(), MAX_LABEL_CHARS);
    }
}
