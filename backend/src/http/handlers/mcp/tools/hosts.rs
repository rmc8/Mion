use std::collections::HashMap;

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::person_follows::{self, CreatePersonFollowRequest, PersonSummary};
use crate::models::{PersonFollow, Podcast, User};

use super::super::tool_text;
use super::util::response_payload;

fn optional_string(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(in crate::http::handlers::mcp) async fn tool_list_hosts(user: &User, args: &Value) -> Result<Value, String> {
    let podcast_ids = crate::services::access::accessible_podcast_ids(user.id)
        .await
        .map_err(|e| e.to_string())?;
    if podcast_ids.is_empty() {
        return Ok(tool_text(&json!([]), false));
    }

    let target_ids: Vec<u64> = match args.get("podcast_id").and_then(Value::as_u64) {
        Some(podcast_id) if podcast_ids.contains(&podcast_id) => vec![podcast_id],
        Some(_) => return Ok(tool_text(&json!([]), false)),
        None => podcast_ids,
    };
    let q = optional_string(args, "q").map(|value| value.to_lowercase());
    let role_filter = optional_string(args, "role").map(|value| value.to_lowercase());
    let followed_filter = args.get("followed").and_then(Value::as_bool);
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map_or(200, |value| usize::try_from(value.clamp(1, 500)).unwrap_or(200));

    let mut entries: HashMap<String, PersonSummary> = HashMap::new();
    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(target_ids.clone()))
        .order_by(Podcast::id.asc())
        .get()
        .await
        .map_err(|e| e.to_string())?;
    for podcast in &podcasts {
        for person in person_follows::parse_persons(podcast.persons.as_deref()) {
            person_follows::merge_person(&mut entries, person, Some(podcast.id));
        }
    }
    for row in person_follows::episode_persons_for_podcasts(&target_ids)
        .await
        .map_err(|e| e.to_string())?
    {
        for person in person_follows::parse_persons(Some(&row.persons)) {
            person_follows::merge_person(&mut entries, person, Some(row.podcast_id));
        }
    }

    let follows: HashMap<String, u64> = PersonFollow::query()
        .filter(PersonFollow::user_id.eq(user.id))
        .get()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|follow| (follow.person_key, follow.id))
        .collect();

    let mut sorted: Vec<(String, PersonSummary)> = entries.into_iter().collect();
    sorted.sort_by(|left, right| {
        left.1
            .name_lower
            .cmp(&right.1.name_lower)
            .then_with(|| left.0.cmp(&right.0))
    });

    let mut hosts = Vec::new();
    for (key, entry) in sorted {
        let follow_id = follows.get(&key).copied();
        if followed_filter.is_some_and(|followed| followed != follow_id.is_some()) {
            continue;
        }
        if q.as_deref().is_some_and(|q| !entry.name_lower.contains(q)) {
            continue;
        }
        if role_filter
            .as_deref()
            .is_some_and(|role| !entry.roles.iter().any(|value| value.to_lowercase() == *role))
        {
            continue;
        }
        let PersonSummary {
            name,
            role,
            roles,
            group,
            href,
            img,
            podcast_ids,
            ..
        } = entry;
        hosts.push(json!({
            "key": key,
            "name": name,
            "role": role,
            "roles": roles.into_iter().collect::<Vec<_>>(),
            "group": group,
            "href": href,
            "img": img,
            "followed": follow_id.is_some(),
            "follow_id": follow_id,
            "podcast_ids": podcast_ids.into_iter().collect::<Vec<_>>(),
        }));
        if hosts.len() >= limit {
            break;
        }
    }

    Ok(tool_text(&json!(hosts), false))
}

pub(in crate::http::handlers::mcp) async fn tool_list_host_suggestions(user: &User) -> Result<Value, String> {
    let Json(payload) = person_follows::suggestions(Authenticated(user.clone()))
        .await
        .map_err(|e| e.to_string())?;
    Ok(tool_text(&json!(payload), false))
}

pub(in crate::http::handlers::mcp) async fn tool_follow_host(user: User, args: &Value) -> Result<Value, String> {
    let name = optional_string(args, "name").ok_or_else(|| "Missing required string parameter: name".to_string())?;
    let role = optional_string(args, "role");
    let group_name = optional_string(args, "group").or_else(|| optional_string(args, "group_name"));
    let href = optional_string(args, "href");
    let img = optional_string(args, "img");

    let response = person_follows::store(
        Authenticated(user),
        Valid(CreatePersonFollowRequest {
            name,
            role,
            group_name,
            href,
            img,
        }),
    )
    .await
    .map_err(|e| e.to_string())?;
    let mut payload = response_payload(response).await?;
    let Some(object) = payload.as_object_mut() else {
        return Err("Failed to load the followed person after saving.".to_string());
    };
    object.insert("followed".to_string(), Value::Bool(true));

    Ok(tool_text(&payload, false))
}

pub(in crate::http::handlers::mcp) async fn tool_unfollow_host(user: User, args: &Value) -> Result<Value, String> {
    let follow = if let Some(id) = args.get("id").and_then(Value::as_u64) {
        PersonFollow::first_where(PersonFollow::id.eq(id) & PersonFollow::user_id.eq(user.id))
            .await
            .map_err(|e| e.to_string())?
    } else if let Some(key) = optional_string(args, "key") {
        PersonFollow::first_where(PersonFollow::user_id.eq(user.id) & PersonFollow::person_key.eq(&key))
            .await
            .map_err(|e| e.to_string())?
    } else if let Some(name) = optional_string(args, "name") {
        let name_lower = name.to_lowercase();
        let matches: Vec<PersonFollow> = PersonFollow::query()
            .filter(PersonFollow::user_id.eq(user.id))
            .get()
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|follow| follow.name.trim().to_lowercase() == name_lower)
            .collect();
        if matches.len() > 1 {
            return Err(format!(
                "Multiple followed persons match '{name}'; use id or key instead."
            ));
        }
        matches.into_iter().next()
    } else {
        return Err("Provide one of id, key, or name.".to_string());
    };

    let Some(follow) = follow else {
        return Err("Followed person not found.".to_string());
    };
    let id = follow.id;
    let key = follow.person_key.clone();
    follow.delete().await.map_err(|e| e.to_string())?;

    Ok(tool_text(&json!({ "unfollowed": true, "id": id, "key": key }), false))
}
