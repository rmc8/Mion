use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;

use crate::models::{PodcastTag, Subscription, Tag, User};
use crate::support::api_error::ApiError;

#[laravel::input]
#[validate(authenticated)]
pub struct CreateTagRequest {
    #[validate(required, max_length(64))]
    pub name: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AttachTagRequest {
    #[validate(required, max_length(64))]
    pub name: String,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<Tag>>> {
    let tags = Tag::query()
        .filter(Tag::user_id.eq(user.id))
        .order_by(Tag::name.asc())
        .get()
        .await?;

    Ok(Json(tags))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CreateTagRequest>,
) -> laravel::Result<Response> {
    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("Tag name must not be empty.").into_response());
    }

    if let Some(existing) = Tag::first_where(Tag::user_id.eq(user.id) & Tag::name.eq(name)).await? {
        return Ok(Json(existing).into_response());
    }

    let tag = create!(Tag { user_id: user.id, name }).await?;

    Ok((StatusCode::CREATED, Json(tag)).into_response())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(tag) = Tag::first_where(Tag::id.eq(id) & Tag::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Tag not found.").into_response());
    };

    tag.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn attach(
    Authenticated(user): Authenticated<User>,
    Params(podcast_id): Params<u64>,
    Valid(input): Valid<AttachTagRequest>,
) -> laravel::Result<Response> {
    let subscribed = Subscription::first_where(
        Subscription::user_id.eq(user.id)
            & Subscription::podcast_id.eq(podcast_id)
            & Subscription::deleted_at.is_null(),
    )
    .await?
    .is_some();

    if !subscribed {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }

    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("Tag name must not be empty.").into_response());
    }

    let tag = if let Some(existing) = Tag::first_where(Tag::user_id.eq(user.id) & Tag::name.eq(name)).await? {
        existing
    } else {
        create!(Tag { user_id: user.id, name }).await?
    };

    let already_attached =
        PodcastTag::first_where(PodcastTag::tag_id.eq(tag.id) & PodcastTag::podcast_id.eq(podcast_id))
            .await?
            .is_some();

    if !already_attached {
        create!(PodcastTag {
            tag_id: tag.id,
            podcast_id,
        })
        .await?;
    }

    Ok((StatusCode::CREATED, Json(tag)).into_response())
}

pub async fn detach(
    Authenticated(user): Authenticated<User>,
    Params((podcast_id, tag_id)): Params<(u64, u64)>,
) -> laravel::Result<Response> {
    let Some(tag) = Tag::first_where(Tag::id.eq(tag_id) & Tag::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Tag not found.").into_response());
    };

    let Some(link) =
        PodcastTag::first_where(PodcastTag::tag_id.eq(tag.id) & PodcastTag::podcast_id.eq(podcast_id)).await?
    else {
        return Ok(ApiError::not_found("Tag link not found.").into_response());
    };

    link.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
