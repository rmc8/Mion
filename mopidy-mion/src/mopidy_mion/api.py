import json
import urllib.error
import urllib.parse
import urllib.request
from typing import Any


class MionApiError(RuntimeError):
    """Raised when a Mion API request fails or returns an invalid payload."""


class MionClient:
    """Client for the Mion REST API."""

    def __init__(self, base_url: str, api_key: str, timeout: float = 15.0):
        self.base_url = base_url.rstrip("/")
        self.api_key = api_key
        self.timeout = timeout

    def _request(
        self,
        path: str,
        params: dict[str, Any] | None = None,
        method: str = "GET",
        body: Any | None = None,
    ) -> Any:
        url = f"{self.base_url}{path}"
        if params:
            url = f"{url}?{urllib.parse.urlencode(params)}"
        headers = {
            "Authorization": f"Bearer {self.api_key}",
            "Accept": "application/json",
            "User-Agent": "Mopidy-Mion/0.1.1",
        }
        data: bytes | None = None
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            headers["Content-Type"] = "application/json"
        request = urllib.request.Request(url, data=data, headers=headers, method=method)
        try:
            with urllib.request.urlopen(request, timeout=self.timeout) as response:
                payload = response.read()
        except urllib.error.HTTPError as err:
            raise MionApiError(f"Mion API {path} returned HTTP {err.code}") from err
        except urllib.error.URLError as err:
            raise MionApiError(f"Mion API {path} request failed: {err.reason}") from err
        if not payload:
            return None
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

    def create_playlist(self, name: str, description: str | None = None) -> dict[str, Any]:
        body: dict[str, Any] = {"name": name}
        if description is not None:
            body["description"] = description
        return self._request("/api/v1/playlists", method="POST", body=body)

    def update_playlist(self, playlist_id: int, name: str | None = None, description: str | None = None) -> Any:
        body: dict[str, Any] = {}
        if name is not None:
            body["name"] = name
        if description is not None:
            body["description"] = description
        return self._request(f"/api/v1/playlists/{playlist_id}", method="PATCH", body=body)

    def delete_playlist(self, playlist_id: int) -> None:
        self._request(f"/api/v1/playlists/{playlist_id}", method="DELETE")

    def add_playlist_item(self, playlist_id: int, episode_id: int) -> Any:
        return self._request(
            f"/api/v1/playlists/{playlist_id}/items",
            method="POST",
            body={"episode_id": episode_id},
        )

    def remove_playlist_item(self, playlist_id: int, episode_id: int) -> None:
        self._request(f"/api/v1/playlists/{playlist_id}/items/{episode_id}", method="DELETE")

    def reorder_playlist(self, playlist_id: int, episode_ids: list[int]) -> Any:
        return self._request(
            f"/api/v1/playlists/{playlist_id}/reorder",
            method="PUT",
            body={"episode_ids": episode_ids},
        )

    def report_progress(
        self,
        episode_id: int,
        position_seconds: int,
        duration_seconds: int | None = None,
        completed: bool = False,
        listened_seconds: int = 0,
    ) -> Any:
        import time

        now_ms = int(time.time() * 1000)
        update: dict[str, Any] = {
            "episode_id": episode_id,
            "position_seconds": max(0, int(position_seconds)),
            "completed": completed,
            "listened": max(0, int(listened_seconds)),
            "client": "mopidy",
            "at": now_ms,
        }
        if duration_seconds is not None and duration_seconds > 0:
            update["duration_seconds"] = int(duration_seconds)
        return self._request(
            "/api/v1/progress",
            method="POST",
            body={"sent_at": now_ms, "updates": [update]},
        )
