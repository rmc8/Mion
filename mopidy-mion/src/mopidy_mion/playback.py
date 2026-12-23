import logging
import time

from mopidy import backend

from . import uris
from .api import MionApiError

logger = logging.getLogger(__name__)


class MionPlaybackProvider(backend.PlaybackProvider):
    def __init__(self, audio, backend):
        super().__init__(audio, backend)
        self._current_episode_id: int | None = None
        self._last_position_ms: int = 0
        self._play_started_at: float | None = None

    def _report_current(self, completed: bool = False) -> None:
        episode_id = self._current_episode_id
        if episode_id is None:
            return
        position_secs = max(0, int(self._last_position_ms / 1000))
        listened_secs = 0
        if self._play_started_at is not None:
            listened_secs = max(0, int(time.monotonic() - self._play_started_at))
            self._play_started_at = None
        try:
            self.backend.client.report_progress(
                episode_id=episode_id,
                position_seconds=position_secs,
                completed=completed,
                listened_seconds=listened_secs,
            )
        except MionApiError as err:
            logger.warning("Mopidy-Mion: could not report progress for episode %s: %s", episode_id, err)

    def translate_uri(self, uri):
        parsed = uris.parse(uri)
        if parsed is None or parsed[0] != "episode" or parsed[1] is None:
            return None
        try:
            return self.backend.client.stream_url(parsed[1])
        except MionApiError as err:
            logger.error("Mopidy-Mion: could not resolve stream URL for %s: %s", uri, err)
            return None

    def change_track(self, track):
        if self._current_episode_id is not None:
            self._report_current(completed=False)
        parsed = uris.parse(track.uri) if track is not None else None
        self._current_episode_id = parsed[1] if (parsed is not None and parsed[0] == "episode") else None
        self._last_position_ms = 0
        self._play_started_at = None
        return super().change_track(track)

    def play(self):
        result = super().play()
        if result and self._current_episode_id is not None:
            self._play_started_at = time.monotonic()
        return result

    def pause(self):
        self._last_position_ms = self.get_time_position()
        result = super().pause()
        self._report_current(completed=False)
        return result

    def stop(self):
        self._last_position_ms = self.get_time_position()
        result = super().stop()
        self._report_current(completed=False)
        self._current_episode_id = None
        return result
