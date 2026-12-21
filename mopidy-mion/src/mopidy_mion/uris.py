SCHEME = "mion"
ROOT = "mion:"

PODCASTS = "mion:podcasts"
QUEUE = "mion:queue"
PLAYLISTS = "mion:playlists"


def podcast_uri(podcast_id: int) -> str:
    return f"{SCHEME}:podcast:{podcast_id}"


def episode_uri(episode_id: int) -> str:
    return f"{SCHEME}:episode:{episode_id}"


def playlist_uri(playlist_id: int) -> str:
    return f"{SCHEME}:playlist:{playlist_id}"


def parse(uri: str) -> tuple[str, int | None] | None:
    """Parse a Mion URI into ``(kind, id)`` or return ``None`` for unknown URIs."""
    if not uri.startswith(f"{SCHEME}:"):
        return None
    path = uri[len(SCHEME) + 1 :]
    if path in ("", "podcasts", "queue", "playlists"):
        return (path or "root", None)
    kind, _, raw_id = path.partition(":")
    if kind in ("podcast", "episode", "playlist") and raw_id.isdigit():
        return (kind, int(raw_id))
    return None
