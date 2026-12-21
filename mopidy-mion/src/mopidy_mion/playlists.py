import logging

from mopidy import backend
from mopidy.models import Playlist, Ref

from . import uris
from .api import MionApiError
from .models import track_from_episode

logger = logging.getLogger(__name__)


class MionPlaylistsProvider(backend.PlaylistsProvider):
    """Read-only view of the user's Mion playlists."""

    def __init__(self, backend):
        self._backend = backend

    @property
    def client(self):
        return self._backend.client

    def as_list(self):
        try:
            playlists = self.client.playlists()
        except MionApiError as err:
            logger.warning("Mopidy-Mion: could not list playlists: %s", err)
            return []
        return [
            Ref.playlist(uri=uris.playlist_uri(int(playlist["id"])), name=playlist.get("name") or "")
            for playlist in playlists
        ]

    def get_items(self, uri):
        playlist = self.lookup(uri)
        return list(playlist.tracks) if playlist is not None else []

    def lookup(self, uri):
        parsed = uris.parse(uri)
        if parsed is None or parsed[0] != "playlist" or parsed[1] is None:
            return None
        try:
            payload = self.client.playlist(parsed[1])
        except MionApiError as err:
            logger.warning("Mopidy-Mion: could not load playlist %s: %s", uri, err)
            return None
        tracks = []
        for item in payload.get("items", []):
            try:
                tracks.append(track_from_episode(self.client.episode(int(item["episode_id"]))))
            except MionApiError as err:
                logger.warning("Mopidy-Mion: could not load playlist item %s: %s", item.get("episode_id"), err)
        info = payload.get("playlist") or {}
        return Playlist(uri=uri, name=info.get("name") or "", tracks=tracks)

    def refresh(self):
        pass

    def create(self, name):
        return None

    def save(self, playlist):
        return None

    def delete(self, uri):
        return None
