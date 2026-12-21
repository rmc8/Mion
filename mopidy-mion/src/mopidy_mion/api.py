import json
import urllib.error
import urllib.parse
import urllib.request
from typing import Any


class MionApiError(RuntimeError):
    """Raised when a Mion API request fails or returns an invalid payload."""


class MionClient:
    """Minimal read-only client for the Mion REST API."""

    def __init__(self, base_url: str, api_key: str, timeout: float = 15.0):
        self.base_url = base_url.rstrip("/")
        self.api_key = api_key
        self.timeout = timeout

    def _request(self, path: str, params: dict[str, Any] | None = None) -> Any:
        url = f"{self.base_url}{path}"
        if params:
            url = f"{url}?{urllib.parse.urlencode(params)}"
        request = urllib.request.Request(
            url,
            headers={
                "Authorization": f"Bearer {self.api_key}",
                "Accept": "application/json",
                "User-Agent": "Mopidy-Mion/0.1.1",
            },
        )
        try:
            with urllib.request.urlopen(request, timeout=self.timeout) as response:
                payload = response.read()
        except urllib.error.HTTPError as err:
            raise MionApiError(f"Mion API {path} returned HTTP {err.code}") from err
        except urllib.error.URLError as err:
            raise MionApiError(f"Mion API {path} request failed: {err.reason}") from err
        try:
            return json.loads(payload.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as err:
            raise MionApiError(f"Mion API {path} returned invalid JSON") from err

    def podcasts(self) -> list[dict[str, Any]]:
        return self._request("/api/v1/podcasts")

    def episodes(self, podcast_id: int) -> list[dict[str, Any]]:
        return self._request("/api/v1/episodes", {"podcast_id": podcast_id, "limit": 100})

    def episode(self, episode_id: int) -> dict[str, Any]:
        return self._request(f"/api/v1/episodes/{episode_id}")

    def stream_url(self, episode_id: int) -> str:
        payload = self._request(f"/api/v1/episodes/{episode_id}/stream-url")
        url = payload.get("url") if isinstance(payload, dict) else None
        if not isinstance(url, str) or not url:
            raise MionApiError(f"Mion API returned no stream URL for episode {episode_id}")
        return url

    def queue(self) -> list[dict[str, Any]]:
        payload = self._request("/api/v1/queue")
        items = payload.get("items") if isinstance(payload, dict) else None
        return items if isinstance(items, list) else []

    def playlists(self) -> list[dict[str, Any]]:
        return self._request("/api/v1/playlists")

    def playlist(self, playlist_id: int) -> dict[str, Any]:
        return self._request(f"/api/v1/playlists/{playlist_id}")

    def search(self, query: str, limit: int = 50) -> dict[str, Any]:
        return self._request("/api/v1/library/search", {"q": query, "limit": limit})
