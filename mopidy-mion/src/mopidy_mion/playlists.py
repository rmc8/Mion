import logging

from mopidy import backend
from mopidy.models import Playlist, Ref

from . import uris
from .api import MionApiError
from .models import track_from_episode

logger = logging.getLogger(__name__)


class MionPlaylistsProvider(backend.PlaylistsProvider):
    """Bidirectional view of the user's Mion playlists."""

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
        try:
            payload = self.client.create_playlist(name)
        except MionApiError as err:
            logger.warning("Mopidy-Mion: could not create playlist %s: %s", name, err)
            return None
        playlist_id = payload.get("id") if isinstance(payload, dict) else None
        if playlist_id is None:
            return None
        return Playlist(uri=uris.playlist_uri(int(playlist_id)), name=payload.get("name") or name, tracks=[])

    def save(self, playlist):
        parsed = uris.parse(playlist.uri)
        if parsed is None or parsed[0] != "playlist" or parsed[1] is None:
            return None
        playlist_id = parsed[1]
        try:
            self.client.update_playlist(playlist_id, name=playlist.name)
            existing = self.client.playlist(playlist_id)
            existing_ids = [int(item["episode_id"]) for item in existing.get("items", [])]
            desired_ids = []
            for track in playlist.tracks:
                tp = uris.parse(track.uri)
                if tp is not None and tp[0] == "episode" and tp[1] is not None:
                    desired_ids.append(tp[1])
            existing_set = set(existing_ids)
            desired_set = set(desired_ids)
            for eid in existing_ids:
                if eid not in desired_set:
                    self.client.remove_playlist_item(playlist_id, eid)
            for eid in desired_ids:
                if eid not in existing_set:
                    self.client.add_playlist_item(playlist_id, eid)
            if desired_ids:
                self.client.reorder_playlist(playlist_id, desired_ids)
        except MionApiError as err:
            logger.warning("Mopidy-Mion: could not save playlist %s: %s", playlist.uri, err)
            return None
        return playlist

    def delete(self, uri):
        parsed = uris.parse(uri)
        if parsed is None or parsed[0] != "playlist" or parsed[1] is None:
            return False
        try:
            self.client.delete_playlist(parsed[1])
        except MionApiError as err:
            logger.warning("Mopidy-Mion: could not delete playlist %s: %s", uri, err)
            return False
        return True
