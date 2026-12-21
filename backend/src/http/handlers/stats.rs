use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate, TimeZone, Timelike, Utc, Weekday};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Episode, ListeningEvent, PlaybackPosition, Podcast, User};

#[laravel::query]
pub struct StatsQuery {
    pub year: Option<String>,
}

pub async fn overview(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<StatsQuery>,
) -> laravel::Result<Json<serde_json::Value>> {
    let events = ListeningEvent::query()
        .filter(ListeningEvent::user_id.eq(user.id))
        .order_by(ListeningEvent::listened_at.desc())
        .get()
        .await?;

    let completed_positions = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::completed.eq(true))
        .get()
        .await?;

    let podcast_ids: Vec<u64> = events.iter().map(|e| e.podcast_id).collect();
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

    let mut episode_ids: Vec<u64> = events.iter().map(|e| e.episode_id).collect();
    episode_ids.extend(completed_positions.iter().map(|p| p.episode_id));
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

    let today = Utc::now().date_naive();
    let mut by_year: BTreeMap<i32, i64> = BTreeMap::new();
    let mut all_days: BTreeMap<NaiveDate, (i64, usize)> = BTreeMap::new();

    for event in &events {
        if let Some(dt) = Utc.timestamp_opt(event.listened_at.as_second(), 0).single() {
            let date = dt.date_naive();
            *by_year.entry(date.year()).or_insert(0) += event.delta_seconds;
            let day_entry = all_days.entry(date).or_insert((0, 0));
            day_entry.0 = day_entry.0.saturating_add(event.delta_seconds);
            day_entry.1 += 1;
        }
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

    let mut total_seconds: i64 = 0;
    let mut speed_saved_seconds: i64 = 0;
    let mut skip_saved_seconds: i64 = 0;
    let mut by_weekday = [0_i64; 7];
    let mut by_hour = [0_i64; 24];
    let mut by_client: BTreeMap<String, i64> = BTreeMap::new();
    let mut by_day: BTreeMap<NaiveDate, (i64, usize)> = BTreeMap::new();
    let mut by_podcast: HashMap<u64, (i64, usize)> = HashMap::new();
    let mut scoped_events: Vec<&ListeningEvent> = Vec::new();

    for event in &events {
        let Some(dt) = Utc.timestamp_opt(event.listened_at.as_second(), 0).single() else {
            continue;
        };
        let date = dt.date_naive();
        if let Some(fy) = filter_year
            && date.year() != fy
        {
            continue;
        }

        scoped_events.push(event);
        total_seconds = total_seconds.saturating_add(event.delta_seconds);
        speed_saved_seconds = speed_saved_seconds.saturating_add(event.speed_saved_seconds);
        skip_saved_seconds = skip_saved_seconds.saturating_add(event.skip_saved_seconds);
        *by_client.entry(event.client.clone()).or_insert(0) += event.delta_seconds;

        let day_entry = by_day.entry(date).or_insert((0, 0));
        day_entry.0 = day_entry.0.saturating_add(event.delta_seconds);
        day_entry.1 += 1;

        let weekday_idx = match date.weekday() {
            Weekday::Mon => 0,
            Weekday::Tue => 1,
            Weekday::Wed => 2,
            Weekday::Thu => 3,
            Weekday::Fri => 4,
            Weekday::Sat => 5,
            Weekday::Sun => 6,
        };
        by_weekday[weekday_idx] = by_weekday[weekday_idx].saturating_add(event.delta_seconds);
        let hour_idx = dt.hour() as usize;
        if hour_idx < 24 {
            by_hour[hour_idx] = by_hour[hour_idx].saturating_add(event.delta_seconds);
        }

        // Keep audiobooks in totals, but rank only podcasts in show comparisons.
        if event.media_kind != "audiobook" {
            let show = by_podcast.entry(event.podcast_id).or_insert((0, 0));
            show.0 = show.0.saturating_add(event.delta_seconds);
            show.1 += 1;
        }
    }

    let scoped_completed: Vec<&PlaybackPosition> = completed_positions
        .iter()
        .filter(|pos| {
            let Some(fy) = filter_year else {
                return true;
            };
            Utc.timestamp_opt(pos.updated_at.as_second(), 0)
                .single()
                .is_some_and(|dt| dt.date_naive().year() == fy)
        })
        .collect();

    let session_count = scoped_events.len();
    let avg_session_seconds = if session_count == 0 {
        0
    } else {
        total_seconds / i64::try_from(session_count).unwrap_or(1)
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
            let date = today - chrono::Duration::days(offset);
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

    let unique_podcasts = by_podcast.len();
    let mut ranked_podcasts: Vec<(u64, i64, usize)> = by_podcast
        .into_iter()
        .map(|(id, (secs, count))| (id, secs, count))
        .collect();
    ranked_podcasts.sort_by_key(|a| std::cmp::Reverse(a.1));

    let total_podcast_seconds: i64 = ranked_podcasts.iter().map(|p| p.1).sum();
    let top_podcasts: Vec<serde_json::Value> = ranked_podcasts
        .iter()
        .take(8)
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
                "title": podcast.map(|p| p.title.as_str()).unwrap_or("Unknown"),
                "image_url": podcast.and_then(|p| p.image_url.as_deref()),
                "seconds": secs,
                "sessions": sessions,
                "share_pct": (share_pct * 10.0).round() / 10.0,
            })
        })
        .collect();

    let longest_completed = scoped_completed
        .iter()
        .filter_map(|pos| {
            let ep = episodes.get(&pos.episode_id)?;
            let dur = pos.duration_seconds.or(ep.duration_seconds)?;
            Some((dur, ep))
        })
        .max_by_key(|(dur, _)| *dur)
        .map(|(duration_seconds, ep)| {
            json!({
                "episode_id": ep.id,
                "title": ep.title,
                "duration_seconds": duration_seconds,
            })
        });

    let recent_sessions: Vec<serde_json::Value> = scoped_events
        .iter()
        .take(15)
        .map(|event| {
            json!({
                "id": event.id,
                "episode_id": event.episode_id,
                "episode_title": episodes.get(&event.episode_id).map(|e| e.title.as_str()).unwrap_or("Unknown"),
                "podcast_id": event.podcast_id,
                "podcast_title": podcasts.get(&event.podcast_id).map(|p| p.title.as_str()).unwrap_or("Unknown"),
                "media_kind": event.media_kind,
                "client": event.client,
                "delta_seconds": event.delta_seconds,
                "listened_at": event.listened_at.as_second(),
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
            "completed_episodes": scoped_completed.len(),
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
            && *date == prev + chrono::Duration::days(1)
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
