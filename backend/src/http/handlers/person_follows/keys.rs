use std::collections::{HashMap, HashSet};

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

pub(super) fn parse_persons(raw: Option<&str>) -> Vec<rss::Person> {
    raw.and_then(|text| serde_json::from_str::<Vec<rss::Person>>(text).ok())
        .unwrap_or_default()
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

pub(super) fn collect_suggestion(
    candidates: &mut HashMap<String, rss::Person>,
    followed: &HashSet<String>,
    person: rss::Person,
) {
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
