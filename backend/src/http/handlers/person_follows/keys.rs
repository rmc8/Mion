use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::json;

use crate::models::{Episode, PersonFollow, Podcast};
use crate::services::rss;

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

pub(crate) fn parse_persons(raw: Option<&str>) -> Vec<rss::Person> {
    raw.and_then(|text| serde_json::from_str::<Vec<rss::Person>>(text).ok())
        .unwrap_or_default()
}

/// Episode rows that carry Podcasting 2.0 person metadata for the given podcasts.
pub(crate) struct EpisodePersonRow {
    pub id: u64,
    pub podcast_id: u64,
    pub persons: String,
}

/// Loads episode person metadata for the given podcasts in a stable order.
///
/// # Errors
///
/// Returns a database error when the episodes cannot be loaded.
pub(crate) async fn episode_persons_for_podcasts(podcast_ids: &[u64]) -> laravel::Result<Vec<EpisodePersonRow>> {
    if podcast_ids.is_empty() {
        return Ok(Vec::new());
    }
    let episodes = Episode::query()
        .filter(Episode::podcast_id.is_in(podcast_ids.to_vec()))
        .filter(Episode::persons.is_not_null())
        .order_by(Episode::id.asc())
        .get()
        .await?;
    Ok(episodes
        .into_iter()
        .filter_map(|episode| {
            episode.persons.map(|persons| EpisodePersonRow {
                id: episode.id,
                podcast_id: episode.podcast_id,
                persons,
            })
        })
        .collect())
}

pub(super) fn person_matches(persons: &[rss::Person], key: &str) -> bool {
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

/// Aggregated Podcasting 2.0 person metadata across shows.
#[derive(Default)]
pub(crate) struct PersonSummary {
    pub name: String,
    pub name_lower: String,
    pub role: Option<String>,
    pub roles: BTreeSet<String>,
    pub group: Option<String>,
    pub href: Option<String>,
    pub img: Option<String>,
    pub podcast_ids: BTreeSet<u64>,
}

fn clean_optional(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn set_first(target: &mut Option<String>, candidate: Option<String>) {
    if target.is_none() {
        *target = clean_optional(candidate);
    }
}

/// Merges one person entry into the aggregated map, preserving every role seen.
pub(crate) fn merge_person(
    summaries: &mut HashMap<String, PersonSummary>,
    person: rss::Person,
    podcast_id: Option<u64>,
) {
    let name = person.name.trim().to_string();
    if name.is_empty() {
        return;
    }
    let key = person_key(&name, person.href.as_deref());
    let entry = summaries.entry(key).or_insert_with(|| PersonSummary {
        name_lower: name.to_lowercase(),
        name,
        ..PersonSummary::default()
    });
    if let Some(podcast_id) = podcast_id {
        entry.podcast_ids.insert(podcast_id);
    }
    if let Some(role) = clean_optional(person.role) {
        if entry.role.is_none() {
            entry.role = Some(role.clone());
        }
        entry.roles.insert(role);
    }
    set_first(&mut entry.group, person.group);
    set_first(&mut entry.href, person.href);
    set_first(&mut entry.img, person.img);
}

pub(super) fn follow_json(follow: &PersonFollow) -> serde_json::Value {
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
}
