from typing import Any

from mopidy.models import Album, Artist, Image, Track

from . import uris


def track_from_episode(episode: dict[str, Any]) -> Track:
    episode_id = int(episode["id"])
    podcast_id = int(episode["podcast_id"])
    show = episode.get("podcast_title") or "Mion"
    images = (Image(uri=episode["image_url"]),) if episode.get("image_url") else ()
    duration = episode.get("duration_seconds")
    length = int(duration * 1000) if isinstance(duration, (int, float)) and duration > 0 else None
    return Track(
        uri=uris.episode_uri(episode_id),
        name=episode.get("title") or "",
        length=length,
        artists=[Artist(name=show, uri=uris.podcast_uri(podcast_id))],
        album=Album(name=show, uri=uris.podcast_uri(podcast_id), images=images),
    )
