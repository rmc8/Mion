use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Duration, NaiveDate, Utc, Weekday};
use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::{Episode, Podcast, User};

#[laravel::query]
pub struct StatsQuery {
    pub year: Option<String>,
}

#[derive(db::FromRow)]
struct DailyAggregate {
    day: String,
    seconds: i64,
    sessions: i64,
}

#[derive(db::FromRow)]
struct TotalsAggregate {
    total_seconds: i64,
    session_count: i64,
    speed_saved_seconds: i64,
    skip_saved_seconds: i64,
}

#[derive(db::FromRow)]
struct ClientAggregate {
    client: String,
    seconds: i64,
}

#[derive(db::FromRow)]
struct HourAggregate {
    hour: i64,
    seconds: i64,
}

#[derive(db::FromRow)]
struct PodcastAggregate {
    podcast_id: u64,
    seconds: i64,
    sessions: i64,
}

#[derive(db::FromRow)]
struct RecentSessionRow {
    id: u64,
    episode_id: u64,
    podcast_id: u64,
    media_kind: String,
    client: String,
    delta_seconds: i64,
    listened_at: Timestamp,
}

#[derive(db::FromRow)]
struct CompletedEpisodeRow {
    episode_id: u64,
    title: String,
    duration_seconds: i64,
}

pub async fn overview(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<StatsQuery>,
) -> laravel::Result<Json<serde_json::Value>> {
    let user_id = user.id;
    let today = Utc::now().date_naive();

    // Daily aggregates over all listening events (bounded by the number of distinct days).
    let daily_rows: Vec<DailyAggregate> = db::query!(
        "SELECT SUBSTR(CAST(listened_at AS TEXT), 1, 10) AS day,
                COALESCE(SUM(delta_seconds), 0) AS seconds,
                COUNT(*) AS sessions
         FROM listening_events
         WHERE user_id = {user_id}
         GROUP BY SUBSTR(CAST(listened_at AS TEXT), 1, 10)"
    )
    .select_as()
    .await?;

    let mut by_year: BTreeMap<i32, i64> = BTreeMap::new();
    let mut all_days: BTreeMap<NaiveDate, (i64, usize)> = BTreeMap::new();
    for row in daily_rows {
        let Ok(date) = NaiveDate::parse_from_str(&row.day, "%Y-%m-%d") else {
            continue;
        };
        *by_year.entry(date.year()).or_insert(0) += row.seconds;
        let sessions = usize::try_from(row.sessions).unwrap_or(0);
        let entry = all_days.entry(date).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(row.seconds);
        entry.1 += sessions;
    }

    let available_years: Vec<i32> = by_year.keys().rev().copied().collect();
    let requested_year = query.year.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let is_all_time = matches!(requested_year, Some("all"));
    let parsed_year = requested_year.and_then(|s| s.parse::<i32>().ok());
    let selected_year = parsed_year
        .filter(|y| available_years.contains(y))
        .or_else(|| available_years.first().copied())
        .unwrap_or_else(|| today.year());
    let filter_year: Option<i32> = if is_all_time {
        None
    } else {
        parsed_year.filter(|y| available_years.contains(y))
    };
    let year_bind: Option<String> = filter_year.map(|y| y.to_string());

    // Scoped totals (filtered by the selected year, or all-time).
    let totals: TotalsAggregate = db::query!(
        "SELECT COALESCE(SUM(delta_seconds), 0) AS total_seconds,
                COUNT(*) AS session_count,
                COALESCE(SUM(speed_saved_seconds), 0) AS speed_saved_seconds,
                COALESCE(SUM(skip_saved_seconds), 0) AS skip_saved_seconds
         FROM listening_events
         WHERE user_id = {user_id}
           AND SUBSTR(CAST(listened_at AS TEXT), 1, 4) = COALESCE({year_bind}, SUBSTR(CAST(listened_at AS TEXT), 1, 4))"
    )
    .select_one_as()
    .await?
    .unwrap_or(TotalsAggregate {
        total_seconds: 0,
        session_count: 0,
        speed_saved_seconds: 0,
        skip_saved_seconds: 0,
    });

    let total_seconds = totals.total_seconds;
    let session_count = usize::try_from(totals.session_count).unwrap_or(0);
    let speed_saved_seconds = totals.speed_saved_seconds;
    let skip_saved_seconds = totals.skip_saved_seconds;
    let avg_session_seconds = if session_count == 0 {
        0
    } else {
        total_seconds / i64::try_from(session_count).unwrap_or(1)
    };

    let client_rows: Vec<ClientAggregate> = db::query!(
        "SELECT client, COALESCE(SUM(delta_seconds), 0) AS seconds
         FROM listening_events
         WHERE user_id = {user_id}
           AND SUBSTR(CAST(listened_at AS TEXT), 1, 4) = COALESCE({year_bind}, SUBSTR(CAST(listened_at AS TEXT), 1, 4))
         GROUP BY client"
    )
    .select_as()
    .await?;
    let by_client: BTreeMap<String, i64> = client_rows.into_iter().map(|r| (r.client, r.seconds)).collect();

    let hour_rows: Vec<HourAggregate> = db::query!(
        "SELECT CAST(SUBSTR(CAST(listened_at AS TEXT), 12, 2) AS INTEGER) AS hour,
                COALESCE(SUM(delta_seconds), 0) AS seconds
         FROM listening_events
         WHERE user_id = {user_id}
           AND SUBSTR(CAST(listened_at AS TEXT), 1, 4) = COALESCE({year_bind}, SUBSTR(CAST(listened_at AS TEXT), 1, 4))
         GROUP BY CAST(SUBSTR(CAST(listened_at AS TEXT), 12, 2) AS INTEGER)"
    )
    .select_as()
    .await?;
    let mut by_hour = [0_i64; 24];
    for row in hour_rows {
        if let Ok(hour) = usize::try_from(row.hour)
            && hour < by_hour.len()
        {
            by_hour[hour] = by_hour[hour].saturating_add(row.seconds);
        }
    }

    // Weekday is derived from the per-day aggregates so it stays consistent on every dialect.
    let mut by_weekday = [0_i64; 7];
    for (&date, &(seconds, _)) in &all_days {
        if filter_year.is_some_and(|year| date.year() != year) {
            continue;
        }
        let weekday_idx = match date.weekday() {
            Weekday::Mon => 0,
            Weekday::Tue => 1,
            Weekday::Wed => 2,
            Weekday::Thu => 3,
            Weekday::Fri => 4,
            Weekday::Sat => 5,
            Weekday::Sun => 6,
        };
        by_weekday[weekday_idx] = by_weekday[weekday_idx].saturating_add(seconds);
    }

    // Podcast totals across the scope (excluding audiobooks from show comparisons).
    let podcast_rows: Vec<PodcastAggregate> = db::query!(
        "SELECT podcast_id,
                COALESCE(SUM(delta_seconds), 0) AS seconds,
                COUNT(*) AS sessions
         FROM listening_events
         WHERE user_id = {user_id}
           AND media_kind <> 'audiobook'
           AND SUBSTR(CAST(listened_at AS TEXT), 1, 4) = COALESCE({year_bind}, SUBSTR(CAST(listened_at AS TEXT), 1, 4))
         GROUP BY podcast_id"
    )
    .select_as()
    .await?;

    let unique_podcasts = podcast_rows.len();
    let total_podcast_seconds: i64 = podcast_rows.iter().map(|r| r.seconds).sum();
    let mut ranked_podcasts: Vec<(u64, i64, usize)> = podcast_rows
        .into_iter()
        .map(|r| (r.podcast_id, r.seconds, usize::try_from(r.sessions).unwrap_or(0)))
        .collect();
    ranked_podcasts.sort_by_key(|a| (Reverse(a.1), a.0));
    let top_podcast_rows: Vec<(u64, i64, usize)> = ranked_podcasts.iter().take(8).copied().collect();

    // Recent sessions (limit 15) and the completed-episode aggregates.
    let recent_rows: Vec<RecentSessionRow> = db::query!(
        "SELECT id, episode_id, podcast_id, media_kind, client, delta_seconds, listened_at
         FROM listening_events
         WHERE user_id = {user_id}
           AND SUBSTR(CAST(listened_at AS TEXT), 1, 4) = COALESCE({year_bind}, SUBSTR(CAST(listened_at AS TEXT), 1, 4))
         ORDER BY listened_at DESC
         LIMIT 15"
    )
    .select_as()
    .await?;

    let completed = true;
    let completed_count: i64 = db::query!(
        "SELECT COUNT(*) AS count
         FROM playback_positions
         WHERE user_id = {user_id}
           AND completed = {completed}
           AND SUBSTR(CAST(updated_at AS TEXT), 1, 4) = COALESCE({year_bind}, SUBSTR(CAST(updated_at AS TEXT), 1, 4))"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    let completed_count = usize::try_from(completed_count).unwrap_or(0);

    let longest_completed_row: Option<CompletedEpisodeRow> = db::query!(
        "SELECT e.id AS episode_id,
                e.title AS title,
                COALESCE(p.duration_seconds, e.duration_seconds) AS duration_seconds
         FROM playback_positions p
         JOIN episodes e ON e.id = p.episode_id
         WHERE p.user_id = {user_id}
           AND p.completed = {completed}
           AND SUBSTR(CAST(p.updated_at AS TEXT), 1, 4) = COALESCE({year_bind}, SUBSTR(CAST(p.updated_at AS TEXT), 1, 4))
           AND COALESCE(p.duration_seconds, e.duration_seconds) IS NOT NULL
         ORDER BY COALESCE(p.duration_seconds, e.duration_seconds) DESC
         LIMIT 1"
    )
    .select_one_as()
    .await?;

    // Only load the podcasts and episodes referenced by the response.
    let mut podcast_ids: Vec<u64> = top_podcast_rows.iter().map(|(id, _, _)| *id).collect();
    podcast_ids.extend(recent_rows.iter().map(|r| r.podcast_id));
    podcast_ids.sort_unstable();
    podcast_ids.dedup();
    let podcasts: HashMap<u64, Podcast> = if podcast_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|p| (p.id, p))
            .collect()
    };

    let mut episode_ids: Vec<u64> = recent_rows.iter().map(|r| r.episode_id).collect();
    episode_ids.sort_unstable();
    episode_ids.dedup();
    let episodes: HashMap<u64, Episode> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        Episode::query()
            .filter(Episode::id.is_in(episode_ids))
            .get()
            .await?
            .into_iter()
            .map(|e| (e.id, e))
            .collect()
    };

    let (year_seconds, year_active_days, year_longest_streak, best_month, monthly_seconds) =
        compute_year_metrics(&all_days, selected_year);

    let best_weekday = by_weekday
        .iter()
        .enumerate()
        .filter(|(_, secs)| **secs > 0)
        .max_by_key(|(_, secs)| **secs)
        .and_then(|(idx, _)| u32::try_from(idx).ok());

    let peak_hour = by_hour
        .iter()
        .enumerate()
        .filter(|(_, secs)| **secs > 0)
        .max_by_key(|(_, secs)| **secs)
        .and_then(|(idx, _)| u32::try_from(idx).ok());

    let current_week_days: Vec<serde_json::Value> = (0..7)
        .rev()
        .map(|offset| {
            let date = today - Duration::days(offset);
            let (seconds, sessions) = all_days.get(&date).copied().unwrap_or((0, 0));
            json!({
                "date": date.to_string(),
                "seconds": seconds,
                "sessions": sessions,
                "is_today": offset == 0,
            })
        })
        .collect();

    let current_week_seconds: i64 = current_week_days.iter().filter_map(|d| d["seconds"].as_i64()).sum();
    let current_week_sessions: u64 = current_week_days.iter().filter_map(|d| d["sessions"].as_u64()).sum();

    let daily_activity: Vec<serde_json::Value> = all_days
        .iter()
        .filter(|(date, _)| date.year() == selected_year)
        .map(|(date, (seconds, sessions))| {
            json!({
                "date": date.to_string(),
                "seconds": seconds,
                "sessions": sessions,
            })
        })
        .collect();

    let top_podcasts: Vec<serde_json::Value> = top_podcast_rows
        .iter()
        .map(|&(podcast_id, secs, sessions)| {
            let podcast = podcasts.get(&podcast_id);
            let share_pct = if total_podcast_seconds > 0 {
                #[expect(clippy::cast_precision_loss)]
                {
                    (secs as f64 / total_podcast_seconds as f64) * 100.0
                }
            } else {
                0.0
            };

            json!({
                "podcast_id": podcast_id,
                "title": podcast.map_or("Unknown", |p| p.title.as_str()),
                "image_url": podcast.and_then(|p| p.image_url.as_deref()),
                "seconds": secs,
                "sessions": sessions,
                "share_pct": (share_pct * 10.0).round() / 10.0,
            })
        })
        .collect();

    let longest_completed = longest_completed_row.map(|row| {
        json!({
            "episode_id": row.episode_id,
            "title": row.title,
            "duration_seconds": row.duration_seconds,
        })
    });

    let recent_sessions: Vec<serde_json::Value> = recent_rows
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "episode_id": row.episode_id,
                "episode_title": episodes.get(&row.episode_id).map_or("Unknown", |e| e.title.as_str()),
                "podcast_id": row.podcast_id,
                "podcast_title": podcasts.get(&row.podcast_id).map_or("Unknown", |p| p.title.as_str()),
                "media_kind": row.media_kind,
                "client": row.client,
                "delta_seconds": row.delta_seconds,
                "listened_at": row.listened_at.as_second(),
            })
        })
        .collect();

    let top_show = top_podcasts.first();
    let scope = if filter_year.is_some() { "year" } else { "all" };

    Ok(Json(json!({
        "scope": scope,
        "total_seconds": total_seconds,
        "session_count": session_count,
        "avg_session_seconds": avg_session_seconds,
        "speed_saved_seconds": speed_saved_seconds,
        "skip_saved_seconds": skip_saved_seconds,
        "current_week_seconds": current_week_seconds,
        "current_week_sessions": current_week_sessions,
        "current_week_days": current_week_days,
        "year_review": {
            "year": selected_year,
            "available_years": available_years,
            "seconds": year_seconds,
            "sessions": session_count,
            "active_days": year_active_days,
            "longest_streak": year_longest_streak,
            "best_month": best_month,
            "best_weekday": best_weekday,
            "peak_hour": peak_hour,
            "unique_podcasts": unique_podcasts,
            "speed_saved_seconds": speed_saved_seconds,
            "skip_saved_seconds": skip_saved_seconds,
            "top_podcast": top_show.and_then(|p| p["title"].as_str()),
            "top_podcast_id": top_show.and_then(|p| p["podcast_id"].as_u64()),
            "top_podcast_image_url": top_show.and_then(|p| p["image_url"].as_str()),
            "top_podcast_seconds": top_show.and_then(|p| p["seconds"].as_i64()).unwrap_or(0),
            "completed_episodes": completed_count,
            "longest_completed_episode": longest_completed,
        },
        "daily_activity": daily_activity,
        "monthly_seconds": monthly_seconds,
        "hourly_seconds": by_hour,
        "top_podcasts": top_podcasts,
        "weekday_seconds": by_weekday,
        "clients": by_client,
        "recent_sessions": recent_sessions,
    })))
}

fn compute_year_metrics(
    by_day: &BTreeMap<NaiveDate, (i64, usize)>,
    year: i32,
) -> (i64, usize, usize, Option<u32>, [i64; 12]) {
    let mut seconds: i64 = 0;
    let mut active_days: usize = 0;
    let mut by_month = [0_i64; 12];
    let mut streak: usize = 0;
    let mut longest_streak: usize = 0;
    let mut prev_date: Option<NaiveDate> = None;

    for (date, &(day_secs, _)) in by_day {
        if date.year() != year || day_secs <= 0 {
            continue;
        }
        seconds = seconds.saturating_add(day_secs);
        active_days += 1;
        let month_idx = date.month0() as usize;
        if month_idx < 12 {
            by_month[month_idx] = by_month[month_idx].saturating_add(day_secs);
        }

        if let Some(prev) = prev_date
            && *date == prev + Duration::days(1)
        {
            streak += 1;
        } else {
            streak = 1;
        }
        longest_streak = longest_streak.max(streak);
        prev_date = Some(*date);
    }

    let best_month = by_month
        .iter()
        .enumerate()
        .filter(|(_, secs)| **secs > 0)
        .max_by_key(|(_, secs)| **secs)
        .map(|(idx, _)| u32::try_from(idx + 1).unwrap_or(1));

    (seconds, active_days, longest_streak, best_month, by_month)
}
