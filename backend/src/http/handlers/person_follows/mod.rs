use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::models::{PersonFollow, User};
use crate::support::api_error::ApiError;

mod episodes;
mod keys;
mod suggestions;

use keys::follow_json;

pub use episodes::{episodes, feed};
pub use keys::person_key;
pub(crate) use keys::{
    PersonSummary, episode_matches_keys, episode_persons_for_podcasts, followed_keys, merge_person, parse_persons,
    podcast_matches_keys, podcast_person_keys,
};
pub use suggestions::suggestions;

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

#[cfg(test)]
mod tests {
    use super::*;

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
