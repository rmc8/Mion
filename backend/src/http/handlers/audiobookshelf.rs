use std::collections::HashMap;

use laravel::config::Section;
use laravel::hash::{self, PasswordHash};
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::{feeds, media};
use crate::models::{AbsBookmark, Episode, PlaybackPosition, Playlist, PlaylistItem, Podcast, User};
use crate::support::signed_token;

const ABS_PURPOSE: &str = "abs";
const ABS_TOKEN_TTL_SECS: u64 = 30 * 24 * 3600;
const LIBRARY_ID: &str = "mion-podcasts";
const DEFAULT_LIMIT: u64 = 20;
const MAX_LIMIT: u64 = 100;
const COMPLETED_THRESHOLD_SECS: f64 = 15.0;
const DUMMY_BCRYPT_HASH: &str = "$2b$12$C6UzMDM.H6dfI/f/IKcEeO7eW8x7xG0xG0xG0xG0xG0xG0xG0xG0u";

#[derive(Debug, Deserialize)]
struct LoginBody {
    username: Option<String>,
    password: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgressBody {
    current_time: Option<f64>,
    duration: Option<f64>,
    is_finished: Option<bool>,
    progress: Option<f64>,
}

#[laravel::query]
pub struct LibraryQuery {
    pub page: Option<u64>,
    pub limit: Option<u64>,
    pub q: Option<String>,
}

#[laravel::query]
pub struct SearchQuery {
    pub q: Option<String>,
}

fn json_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn unauthorized() -> Response {
    json_error(StatusCode::UNAUTHORIZED, "Unauthorized")
}

fn app_secret() -> Option<String> {
    laravel::config().app.key.clone().filter(|key| !key.is_empty())
}

async fn request_user(request: &Request) -> laravel::Result<Option<User>> {
    let token = request
        .bearer_token()
        .or_else(|| request.header("x-api-key"))
        .map(str::trim)
        .filter(|token| !token.is_empty());
    let Some(token) = token else {
        return Ok(None);
    };
    if let Some(secret) = app_secret()
        && let Some(claims) = signed_token::verify(&secret, ABS_PURPOSE, token, signed_token::now_unix_seconds())
        && let Some(user) = User::find(claims.user_id).await?
        && !user.is_disabled()
    {
        return Ok(Some(user));
    }
    if let Some(user) = feeds::user_for_feed_token(token).await?
        && !user.is_disabled()
    {
        return Ok(Some(user));
    }
    Ok(None)
}

async fn read_json_body(request: Request, limit: usize) -> Option<Vec<u8>> {
    let body = request.into_http().into_body();
    axum::body::to_bytes(body, limit).await.ok().map(|bytes| bytes.to_vec())
}

fn abs_user_json(user: &User) -> Value {
    let user_type = if user.is_admin() { "root" } else { "user" };
    json!({
        "id": user.id.to_string(),
        "username": user.email,
        "email": user.email,
        "name": user.name,
        "type": user_type,
        "token": Value::Null,
        "mediaProgress": [],
        "bookmarks": [],
        "seriesHideFromContinueListening": [],
        "permissions": {
            "update": user.is_admin(),
            "delete": user.is_admin(),
            "upload": false,
            "download": user.can_use_media_tools(),
            "accessAllLibraries": true,
            "accessAllTags": true,
            "accessExplicitContent": true
        },
        "librariesAccessible": [],
        "itemTagsSelected": [],
        "enabled": !user.is_disabled(),
        "createdAt": user.created_at.as_second() * 1000,
        "updatedAt": user.updated_at.as_second() * 1000
    })
}

fn library_json() -> Value {
    let now_ms = chrono::Utc::now().timestamp_millis();
    json!({
        "id": LIBRARY_ID,
        "name": "Podcasts",
        "mediaType": "podcast",
        "icon": "podcast",
        "provider": "mion",
        "folders": [{
            "id": LIBRARY_ID,
            "fullPath": "/podcasts",
            "libraryId": LIBRARY_ID,
            "addedAt": now_ms
        }],
        "settings": {
            "coverAspectRatio": 1,
            "disableWatcher": true,
            "skipMatchingMediaWithAsin": false,
            "skipMatchingMediaWithIsbn": false,
            "autoScanCronExpression": null
        },
        "createdAt": now_ms,
        "updatedAt": now_ms
    })
}

fn item_id(episode_id: u64) -> String {
    format!("ep-{episode_id}")
}

fn parse_episode_id(raw: &str) -> Option<u64> {
    raw.trim().strip_prefix("ep-").unwrap_or(raw.trim()).parse::<u64>().ok()
}

fn progress_json(episode: &Episode, position: Option<&PlaybackPosition>) -> Value {
    let current_time = position.map_or(0, |pos| pos.position_seconds);
    let duration = episode
        .duration_seconds
        .or_else(|| position.and_then(|pos| pos.duration_seconds));
    let finished = position.is_some_and(|pos| pos.completed);
    let progress = match duration.filter(|value| *value > 0) {
        Some(duration) => (current_time as f64 / duration as f64).clamp(0.0, 1.0),
        None => 0.0,
    };
    let updated_ms = position.map_or(0, |pos| pos.updated_at.as_second() * 1000);
    json!({
        "id": item_id(episode.id),
        "libraryItemId": item_id(episode.id),
        "episodeId": Value::Null,
        "duration": duration,
        "progress": progress,
        "currentTime": current_time,
        "isFinished": finished,
        "hideFromContinueListening": false,
        "lastUpdate": updated_ms,
        "startedAt": if current_time > 0 || finished { updated_ms } else { 0 },
        "finishedAt": if finished { updated_ms } else { 0 }
    })
}

fn item_json(episode: &Episode, podcast: Option<&Podcast>, position: Option<&PlaybackPosition>) -> Value {
    let added_ms = episode.created_at.as_second() * 1000;
    let updated_ms = episode.updated_at.as_second() * 1000;
    let author = podcast.and_then(|podcast| podcast.author.clone());
    let publisher = podcast.map(|podcast| podcast.title.clone());
    let language = podcast.and_then(|podcast| podcast.language.clone());
    let mime = episode.media_type.as_deref().unwrap_or("audio/mpeg").to_string();
    let title = episode.title.clone();
    let audio_file = json!({
        "index": 1,
        "ino": episode.id.to_string(),
        "metadata": {
            "filename": format!("ep-{}.{}", episode.id, media_extension(&mime)),
            "ext": media_extension(&mime),
            "path": format!("/podcasts/{}/ep-{}.{}", episode.podcast_id, episode.id, media_extension(&mime)),
            "size": episode.file_size_bytes.unwrap_or(0),
            "mtimeMs": updated_ms,
            "ctimeMs": updated_ms,
            "birthtimeMs": added_ms,
            "title": title,
            "author": author,
            "narrator": Value::Null,
            "series": Value::Null,
            "genre": Value::Null,
            "publishedYear": published_year(episode),
            "publishedDate": episode.published_at.map(|ts| ts.as_second()),
            "track": episode.episode_number,
            "trackTotal": Value::Null,
            "disc": Value::Null,
            "discTotal": Value::Null,
            "genres": [],
            "tags": [],
            "language": language,
            "explicit": false,
            "isbn": Value::Null,
            "asin": Value::Null,
            "subtitle": Value::Null,
            "description": episode.description_plain,
            "publisher": publisher,
        },
        "duration": episode.duration_seconds,
        "bitRate": Value::Null,
        "codec": Value::Null,
        "codecProfile": Value::Null,
        "channels": Value::Null,
        "sampleRate": Value::Null,
        "bitDepth": Value::Null,
        "mimeType": mime,
        "format": Value::Null,
        "tags": [],
        "metadata": {
            "filename": format!("ep-{}.{}", episode.id, media_extension(&mime)),
            "ext": media_extension(&mime),
            "path": format!("/podcasts/{}/ep-{}.{}", episode.podcast_id, episode.id, media_extension(&mime)),
            "size": episode.file_size_bytes.unwrap_or(0),
            "mtimeMs": updated_ms,
            "ctimeMs": updated_ms,
            "birthtimeMs": added_ms,
            "title": title,
            "author": author,
            "publisher": publisher,
            "description": episode.description_plain,
            "language": language,
            "publishedDate": episode.published_at.map(|ts| ts.as_second()),
            "genres": [],
            "tags": [],
            "explicit": false,
        }
    });
    json!({
        "id": item_id(episode.id),
        "ino": format!("{:x}", episode.id),
        "libraryId": LIBRARY_ID,
        "folderId": LIBRARY_ID,
        "path": format!("/podcasts/{}/ep-{}.{}", episode.podcast_id, episode.id, media_extension(&mime)),
        "relPath": format!("{}/ep-{}.{}", episode.podcast_id, episode.id, media_extension(&mime)),
        "isFile": true,
        "mtimeMs": updated_ms,
        "ctimeMs": updated_ms,
        "birthtimeMs": added_ms,
        "addedAt": added_ms,
        "updatedAt": updated_ms,
        "mediaType": "podcast",
        "media": {
            "id": item_id(episode.id),
            "libraryItemId": item_id(episode.id),
            "metadata": {
                "title": episode.title,
                "titleIgnorePrefix": episode.title,
                "subtitle": Value::Null,
                "author": author,
                "authorName": author,
                "authorNameLF": author,
                "narratorName": Value::Null,
                "seriesName": Value::Null,
                "genres": [],
                "publishedYear": published_year(episode),
                "publishedDate": episode.published_at.map(|ts| ts.as_second()),
                "publisher": publisher,
                "description": episode.description_plain,
                "isbn": Value::Null,
                "asin": Value::Null,
                "language": language,
                "explicit": false,
                "tags": [],
                "narrators": []
            },
            "coverPath": Value::Null,
            "tags": [],
            "audioFile": audio_file,
            "audioFiles": [audio_file],
            "chapters": [],
            "episodes": [],
            "duration": episode.duration_seconds,
            "size": episode.file_size_bytes.unwrap_or(0),
            "numAudioFiles": 1,
            "numChapters": 0,
            "numEpisodes": 1,
            "ebookFile": Value::Null
        },
        "userMediaProgress": progress_json(episode, position),
    })
}

fn media_extension(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or(mime).trim().to_ascii_lowercase();
    match base.as_str() {
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => "m4a",
        "audio/aac" => "aac",
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/flac" => "flac",
        "audio/webm" => "webm",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        _ => "mp3",
    }
}

fn published_year(episode: &Episode) -> Option<i32> {
    episode
        .published_at
        .and_then(|ts| chrono::DateTime::from_timestamp(ts.as_second(), 0))
        .and_then(|date| date.format("%Y").to_string().parse().ok())
}

async fn accessible_podcasts(user_id: u64) -> laravel::Result<(Vec<u64>, HashMap<u64, Podcast>)> {
    let ids = crate::services::access::accessible_podcast_ids(user_id).await?;
    if ids.is_empty() {
        return Ok((ids, HashMap::new()));
    }
    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|podcast| (podcast.id, podcast))
        .collect();
    Ok((ids, podcasts))
}

/// `GET /abs/api/status`
pub async fn status() -> Json<Value> {
    Json(json!({
        "serverVersion": "2.0.0-mion",
        "isInit": false,
        "authMethods": ["local"]
    }))
}

/// `POST /abs/api/login`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn login(request: Request) -> laravel::Result<Response> {
    let ip = request.ip().to_string();
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<LoginBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    let username = body
        .username
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("")
        .to_string();
    let password = body.password.unwrap_or_default();
    let limit = Limit::per(10, 5.minutes());
    let key = format!("abs-login:{username}|{ip}");
    rate_limit::check(&key, limit).await??;

    let mut user = User::first_where(User::email.eq(username.to_ascii_lowercase())).await?;
    if user.is_none() {
        user = User::first_where(User::name.eq(&username)).await?;
    }
    let Some(user) = user else {
        let dummy = PasswordHash::from(DUMMY_BCRYPT_HASH.to_string());
        let _ = hash::check(&password, &dummy).await;
        rate_limit::hit(&key, limit).await?;
        return Ok(json_error(StatusCode::UNAUTHORIZED, "Invalid username or password"));
    };
    let matches = hash::check(&password, &user.password).await;
    if user.is_disabled() || !matches {
        rate_limit::hit(&key, limit).await?;
        return Ok(json_error(StatusCode::UNAUTHORIZED, "Invalid username or password"));
    }
    rate_limit::clear(&key).await?;
    let Some(secret) = app_secret() else {
        return Ok(json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "APP_KEY is not configured",
        ));
    };
    let token = signed_token::issue(
        &secret,
        ABS_PURPOSE,
        user.id,
        None,
        ABS_TOKEN_TTL_SECS,
        signed_token::now_unix_seconds(),
    );
    let mut user_json = abs_user_json(&user);
    if let Some(obj) = user_json.as_object_mut() {
        obj.insert("token".to_string(), json!(token));
    }
    Ok(Json(json!({
        "user": user_json,
        "accessToken": token,
        "refreshToken": token,
    }))
    .into_response())
}

/// `GET /abs/api/me`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn me(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let rows = AbsBookmark::query()
        .filter(AbsBookmark::user_id.eq(user.id))
        .order_by(AbsBookmark::created_at.desc())
        .get()
        .await?;
    let bookmarks: Vec<Value> = rows.iter().map(bookmark_json).collect();
    let mut user_json = abs_user_json(&user);
    user_json["bookmarks"] = json!(bookmarks);
    Ok(Json(json!({
        "user": user_json,
        "accessToken": Value::Null,
        "refreshToken": Value::Null
    }))
    .into_response())
}

/// `GET /abs/api/libraries`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn libraries(request: Request) -> laravel::Result<Response> {
    let Some(_user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let library = library_json();
    Ok(Json(json!({
        "libraries": [library],
        "total": 1,
        "library": library
    }))
    .into_response())
}

/// `GET /abs/api/libraries/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(_user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    Ok(Json(library_json()).into_response())
}

/// `GET /abs/api/libraries/{id}/items`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_items(
    Params(id): Params<String>,
    Query(query): Query<LibraryQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    let page = query.page.unwrap_or(0);
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = page.saturating_mul(limit);
    let term = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty());

    let (podcast_ids, podcasts) = accessible_podcasts(user.id).await?;
    if podcast_ids.is_empty() {
        return Ok(Json(json!({
            "results": [],
            "total": 0,
            "page": page,
            "limit": limit,
            "libraryId": LIBRARY_ID
        }))
        .into_response());
    }

    let mut count_query = Episode::query().filter(Episode::podcast_id.is_in(podcast_ids.clone()));
    let mut list_query = Episode::query().filter(Episode::podcast_id.is_in(podcast_ids));
    if let Some(term) = term {
        count_query = count_query.filter(Episode::title.contains(term) | Episode::description_plain.contains(term));
        list_query = list_query.filter(Episode::title.contains(term) | Episode::description_plain.contains(term));
    }
    let total = count_query.count().await?;
    let episodes = list_query
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .limit(limit)
        .offset(offset)
        .get()
        .await?;
    let episode_ids: Vec<u64> = episodes.iter().map(|episode| episode.id).collect();
    let positions: HashMap<u64, PlaybackPosition> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        PlaybackPosition::query()
            .filter(PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.is_in(episode_ids))
            .get()
            .await?
            .into_iter()
            .map(|position| (position.episode_id, position))
            .collect()
    };
    let results: Vec<Value> = episodes
        .iter()
        .map(|episode| item_json(episode, podcasts.get(&episode.podcast_id), positions.get(&episode.id)))
        .collect();

    let _ = feeds::request_origin(&request);
    Ok(Json(json!({
        "results": results,
        "total": total,
        "page": page,
        "limit": limit,
        "libraryId": LIBRARY_ID
    }))
    .into_response())
}

/// `GET /abs/api/libraries/{id}/authors`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_authors(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    let (_ids, podcasts) = accessible_podcasts(user.id).await?;
    let mut authors: HashMap<String, u64> = HashMap::new();
    for podcast in podcasts.values() {
        if let Some(author) = podcast
            .author
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            *authors.entry(author.to_string()).or_insert(0) += 1;
        }
    }
    let rows: Vec<Value> = authors
        .into_iter()
        .map(|(name, count)| json!({ "id": name, "name": name, "numBooks": count }))
        .collect();
    Ok(Json(json!({ "authors": rows, "total": rows.len() })).into_response())
}

/// `GET /abs/api/libraries/{id}/series`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_series(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(_user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    Ok(Json(json!({ "results": [], "total": 0 })).into_response())
}

/// `GET /abs/api/libraries/{id}/search`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_search(
    Params(id): Params<String>,
    Query(query): Query<SearchQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    let term = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let (podcast_ids, podcasts) = accessible_podcasts(user.id).await?;
    let mut podcasts_out: Vec<Value> = Vec::new();
    let mut episodes_out: Vec<Value> = Vec::new();
    if let Some(term) = term
        && !podcast_ids.is_empty()
    {
        let matching: Vec<Podcast> = podcasts
            .values()
            .filter(|podcast| {
                podcast.title.to_lowercase().contains(&term.to_lowercase())
                    || podcast
                        .author
                        .as_deref()
                        .is_some_and(|author| author.to_lowercase().contains(&term.to_lowercase()))
            })
            .cloned()
            .collect();
        for podcast in &matching {
            let latest = Episode::query()
                .filter(Episode::podcast_id.eq(podcast.id))
                .order_by(Episode::published_at.desc())
                .order_by(Episode::id.desc())
                .limit(1)
                .get()
                .await?;
            if let Some(episode) = latest.first() {
                podcasts_out.push(json!({
                    "libraryItem": item_json(episode, Some(podcast), None)
                }));
            }
        }
        let episodes = Episode::query()
            .filter(
                Episode::podcast_id.is_in(podcast_ids)
                    & (Episode::title.contains(term) | Episode::description_plain.contains(term)),
            )
            .order_by(Episode::published_at.desc())
            .order_by(Episode::id.desc())
            .limit(20)
            .get()
            .await?;
        for episode in episodes {
            episodes_out.push(json!({
                "libraryItem": item_json(&episode, podcasts.get(&episode.podcast_id), None)
            }));
        }
    }
    Ok(Json(json!({
        "book": [],
        "podcast": podcasts_out,
        "authors": [],
        "series": [],
        "episodes": episodes_out,
        "genres": []
    }))
    .into_response())
}

/// `GET /abs/api/items/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn item(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    let podcast = Podcast::find(episode.podcast_id).await?;
    let position = PlaybackPosition::first_where(
        PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(episode.id),
    )
    .await?;
    Ok(Json(item_json(&episode, podcast.as_ref(), position.as_ref())).into_response())
}

/// `GET /abs/api/items/{id}/cover`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn item_cover(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    if let Some(image_url) = episode.image_url.as_deref() {
        return Ok(Redirect::to(image_url).into_response());
    }
    let origin = feeds::request_origin(&request);
    let podcast = Podcast::find(episode.podcast_id).await?;
    if let Some(image_url) = podcast.and_then(|podcast| podcast.image_url) {
        return Ok(Redirect::to(&image_url).into_response());
    }
    let cover_url = format!("{origin}/api/v1/podcasts/{}/cover", episode.podcast_id);
    Ok(Redirect::to(&cover_url).into_response())
}

/// `GET /abs/api/items/{id}/download` and `/play`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn item_stream(
    Params(id): Params<String>,
    mion: Section<Mion>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    if crate::services::access::accessible_episode(user.id, episode_id)
        .await?
        .is_none()
    {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    }
    media::stream_episode_for_user(user.id, episode_id, &mion, request).await
}

/// `GET /abs/api/me/progress/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn get_progress(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    let position = PlaybackPosition::first_where(
        PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(episode.id),
    )
    .await?;
    Ok(Json(progress_json(&episode, position.as_ref())).into_response())
}

/// `PATCH /abs/api/me/progress/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn update_progress(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<ProgressBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    let duration = body
        .duration
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(|value| value.round() as i64)
        .or(episode.duration_seconds);
    let position_from_progress = body
        .progress
        .filter(|value| value.is_finite())
        .zip(duration)
        .map(|(progress, duration)| (progress.clamp(0.0, 1.0) * duration as f64).round() as i64);
    let position_seconds = body
        .current_time
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(|value| value.round() as i64)
        .or(position_from_progress)
        .unwrap_or(0);
    let duration_secs = duration.map(|value| value as f64);
    let completed = body.is_finished.unwrap_or(false)
        || duration_secs
            .is_some_and(|duration| duration > 0.0 && (duration - position_seconds as f64) <= COMPLETED_THRESHOLD_SECS);
    let observed_at = laravel::now();
    let existing = PlaybackPosition::first_where(
        PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(episode.id),
    )
    .await?;
    let saved = match existing {
        Some(mut current) => {
            update!(current {
                position_seconds,
                duration_seconds: duration,
                completed,
                observed_at,
            })
            .await?;
            current
        }
        None => {
            create!(PlaybackPosition {
                user_id: user.id,
                episode_id: episode.id,
                position_seconds,
                duration_seconds: duration,
                completed,
                observed_at,
            })
            .await?
        }
    };
    Ok(Json(progress_json(&episode, Some(&saved))).into_response())
}

fn bookmark_json(bookmark: &AbsBookmark) -> Value {
    let created_ms = bookmark.created_at.as_second() * 1000;
    json!({
        "id": bookmark.id.to_string(),
        "libraryItemId": item_id(bookmark.episode_id),
        "episodeId": item_id(bookmark.episode_id),
        "title": bookmark.title,
        "time": bookmark.time_seconds,
        "createdAt": created_ms,
        "updatedAt": bookmark.updated_at.as_second() * 1000
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BookmarkBody {
    library_item_id: Option<String>,
    episode_id: Option<String>,
    time: Option<f64>,
    title: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollectionBody {
    name: Option<String>,
    description: Option<String>,
    books: Option<Vec<String>>,
}

async fn collection_json(playlist: &Playlist) -> laravel::Result<Value> {
    let items = PlaylistItem::query()
        .filter(PlaylistItem::playlist_id.eq(playlist.id))
        .order_by(PlaylistItem::position.asc())
        .get()
        .await?;
    let books: Vec<String> = items.iter().map(|item| item_id(item.episode_id)).collect();
    let created_ms = playlist.created_at.as_second() * 1000;
    Ok(json!({
        "id": playlist.id.to_string(),
        "libraryId": LIBRARY_ID,
        "name": playlist.name,
        "description": playlist.description,
        "books": books,
        "lastUpdated": playlist.updated_at.as_second() * 1000,
        "createdAt": created_ms
    }))
}

async fn add_collection_books(user_id: u64, playlist_id: u64, books: &[String]) -> laravel::Result<()> {
    for raw in books {
        let Some(episode_id) = parse_episode_id(raw) else {
            continue;
        };
        let Some(episode) = crate::services::access::accessible_episode(user_id, episode_id).await? else {
            continue;
        };
        if PlaylistItem::first_where(
            PlaylistItem::playlist_id.eq(playlist_id) & PlaylistItem::episode_id.eq(episode.id),
        )
        .await?
        .is_some()
        {
            continue;
        }
        let last = PlaylistItem::query()
            .filter(PlaylistItem::playlist_id.eq(playlist_id))
            .order_by(PlaylistItem::position.desc())
            .limit(1)
            .get()
            .await?;
        let next_position = last.first().map_or(0, |item| item.position.saturating_add(1));
        create!(PlaylistItem {
            playlist_id,
            episode_id: episode.id,
            position: next_position,
        })
        .await?;
    }
    Ok(())
}

/// `GET /abs/api/me/bookmarks`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn bookmarks(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let rows = AbsBookmark::query()
        .filter(AbsBookmark::user_id.eq(user.id))
        .order_by(AbsBookmark::created_at.desc())
        .get()
        .await?;
    let bookmarks: Vec<Value> = rows.iter().map(bookmark_json).collect();
    Ok(Json(json!({ "bookmarks": bookmarks, "total": bookmarks.len() })).into_response())
}

/// `POST /abs/api/me/bookmarks`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn create_bookmark(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<BookmarkBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    let raw_id = body.library_item_id.or(body.episode_id).unwrap_or_default();
    let Some(episode_id) = parse_episode_id(&raw_id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    let time_seconds = body
        .time
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map_or(0, |value| value.round() as i64);
    let title = body
        .title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let saved = create!(AbsBookmark {
        user_id: user.id,
        episode_id: episode.id,
        time_seconds,
        title,
    })
    .await?;
    Ok((StatusCode::CREATED, Json(bookmark_json(&saved))).into_response())
}

/// `PATCH /abs/api/me/bookmarks/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn update_bookmark(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bookmark_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid bookmark id"));
    };
    let Some(mut bookmark) =
        AbsBookmark::first_where(AbsBookmark::id.eq(bookmark_id) & AbsBookmark::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Bookmark not found"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<BookmarkBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    if let Some(time) = body.time.filter(|value| value.is_finite() && *value >= 0.0) {
        bookmark.time_seconds = time.round() as i64;
    }
    if let Some(title) = body.title {
        let trimmed = title.trim();
        bookmark.title = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    update!(bookmark {
        time_seconds: bookmark.time_seconds,
        title: bookmark.title.clone(),
    })
    .await?;
    Ok(Json(bookmark_json(&bookmark)).into_response())
}

/// `DELETE /abs/api/me/bookmarks/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn delete_bookmark(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bookmark_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid bookmark id"));
    };
    let Some(bookmark) =
        AbsBookmark::first_where(AbsBookmark::id.eq(bookmark_id) & AbsBookmark::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Bookmark not found"));
    };
    bookmark.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /abs/api/collections`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn collections(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let playlists = Playlist::query()
        .filter(Playlist::user_id.eq(user.id))
        .order_by(Playlist::created_at.desc())
        .get()
        .await?;
    let mut results = Vec::with_capacity(playlists.len());
    for playlist in &playlists {
        results.push(collection_json(playlist).await?);
    }
    Ok(Json(json!({ "collections": results, "total": results.len() })).into_response())
}

/// `POST /abs/api/collections`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn create_collection(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<CollectionBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    let name = body.name.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let Some(name) = name else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Collection name is required"));
    };
    let playlist = create!(Playlist {
        user_id: user.id,
        name,
        description: body.description.as_deref(),
    })
    .await?;
    if let Some(books) = body.books.as_deref() {
        add_collection_books(user.id, playlist.id, books).await?;
    }
    let json = collection_json(&playlist).await?;
    Ok((StatusCode::CREATED, Json(json)).into_response())
}

/// `GET /abs/api/collections/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn collection(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    Ok(Json(collection_json(&playlist).await?).into_response())
}

/// `PATCH /abs/api/collections/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn update_collection(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(mut playlist) =
        Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<CollectionBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    if let Some(name) = body.name.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        playlist.name = name.to_string();
    }
    if let Some(description) = body.description.as_deref() {
        let trimmed = description.trim();
        playlist.description = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    update!(playlist {
        name: playlist.name.clone(),
        description: playlist.description.clone(),
    })
    .await?;
    Ok(Json(collection_json(&playlist).await?).into_response())
}

/// `DELETE /abs/api/collections/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn delete_collection(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    playlist.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /abs/api/collections/{id}/book`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn collection_add_book(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<CollectionBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    if let Some(books) = body.books.as_deref() {
        add_collection_books(user.id, playlist.id, books).await?;
    }
    Ok(Json(collection_json(&playlist).await?).into_response())
}

/// `DELETE /abs/api/collections/{id}/book`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn collection_remove_book(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<CollectionBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    for raw in body.books.as_deref().unwrap_or(&[]) {
        let Some(episode_id) = parse_episode_id(raw) else {
            continue;
        };
        if let Some(item) = PlaylistItem::first_where(
            PlaylistItem::playlist_id.eq(playlist.id) & PlaylistItem::episode_id.eq(episode_id),
        )
        .await?
        {
            item.delete().await?;
        }
    }
    Ok(Json(collection_json(&playlist).await?).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_item_ids() {
        assert_eq!(parse_episode_id("ep-42"), Some(42));
        assert_eq!(parse_episode_id("42"), Some(42));
        assert_eq!(parse_episode_id("nope"), None);
        assert_eq!(item_id(42), "ep-42");
    }

    #[test]
    fn maps_media_extensions() {
        assert_eq!(media_extension("audio/mpeg"), "mp3");
        assert_eq!(media_extension("audio/x-m4a; charset=utf-8"), "m4a");
        assert_eq!(media_extension("video/mp4"), "mp4");
    }

    #[test]
    fn api_error_helper_is_json() {
        let response = json_error(StatusCode::BAD_REQUEST, "x");
        let _ = response;
    }
}
