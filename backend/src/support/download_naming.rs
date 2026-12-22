use crate::models::{Episode, Podcast};
use crate::support::storage::sanitize_filename_with_extension;

pub const DEFAULT_DOWNLOAD_FILENAME_TEMPLATE: &str = "ep-{episode_id}";

pub struct DownloadNaming<'a> {
    pub podcast_id: u64,
    pub episode_id: u64,
    pub episode_title: &'a str,
    pub podcast_title: Option<&'a str>,
    pub published_second: Option<i64>,
}

impl<'a> DownloadNaming<'a> {
    #[must_use]
    pub fn from_episode(episode: &'a Episode, podcast: Option<&'a Podcast>) -> Self {
        Self {
            podcast_id: episode.podcast_id,
            episode_id: episode.id,
            episode_title: &episode.title,
            podcast_title: podcast.map(|item| item.title.as_str()),
            published_second: episode.published_at.map(|published| published.as_second()),
        }
    }
}

fn format_date(seconds: i64) -> String {
    chrono::DateTime::from_timestamp(seconds, 0).map_or_else(String::new, |date| date.format("%Y-%m-%d").to_string())
}

/// Renders a download filename from a user template.
///
/// Supported placeholders: `{podcast}`, `{podcast_id}`, `{episode}`, `{episode_id}`, `{title}`,
/// `{date}`, and `{year}`. The result is sanitized to a single filename component and the
/// extension is appended by Mion.
#[must_use]
pub fn render_filename(template: &str, naming: &DownloadNaming<'_>, ext: &str) -> String {
    let template = template.trim();
    let template = if template.is_empty() {
        DEFAULT_DOWNLOAD_FILENAME_TEMPLATE
    } else {
        template
    };
    let episode_id = naming.episode_id.to_string();
    let podcast_id = naming.podcast_id.to_string();
    let date = naming.published_second.map_or_else(String::new, format_date);
    let year = date.get(..4).unwrap_or_default();
    let podcast_title = naming.podcast_title.unwrap_or("");

    let rendered = template
        .replace("{podcast_id}", &podcast_id)
        .replace("{podcast}", podcast_title)
        .replace("{episode_id}", &episode_id)
        .replace("{episode}", naming.episode_title)
        .replace("{title}", naming.episode_title)
        .replace("{date}", &date)
        .replace("{year}", year);

    sanitize_filename_with_extension(&rendered, ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naming() -> DownloadNaming<'static> {
        DownloadNaming {
            podcast_id: 7,
            episode_id: 42,
            episode_title: "Episode / Title: Test",
            podcast_title: Some("Tech Show"),
            published_second: Some(1_704_067_200),
        }
    }

    #[test]
    fn default_template_uses_episode_id() {
        assert_eq!(render_filename("", &naming(), "mp3"), "ep-42.mp3");
    }

    #[test]
    fn renders_known_placeholders_and_sanitizes() {
        assert_eq!(
            render_filename("{date} - {podcast} - {episode}", &naming(), "mp3"),
            "2024-01-01 - Tech Show - Episode _ Title_ Test.mp3"
        );
        assert_eq!(
            render_filename("{year}/{podcast_id}/{episode_id}", &naming(), "m4a"),
            "2024_7_42.m4a"
        );
    }

    #[test]
    fn keeps_extension_when_template_is_long() {
        let long = "あ".repeat(200);
        let rendered = render_filename(&long, &naming(), "mp3");
        assert!(rendered.ends_with(".mp3"));
        assert!(rendered.len() <= 255);
    }
}
