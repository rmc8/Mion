import logging

from mopidy import backend
from mopidy.models import Ref, SearchResult

from . import uris
from .api import MionApiError
from .models import track_from_episode

logger = logging.getLogger(__name__)


class MionLibraryProvider(backend.LibraryProvider):
    root_directory = Ref.directory(uri=uris.ROOT, name="Mion")

    def __init__(self, backend):
        self._backend = backend

    @property
    def client(self):
        return self._backend.client

    def browse(self, uri):
        parsed = uris.parse(uri)
        if parsed is None:
            return []
        kind, item_id = parsed
        try:
            if kind in ("root", ""):
                return [
                    Ref.directory(uri=uris.PODCASTS, name="Podcasts"),
                    Ref.directory(uri=uris.QUEUE, name="Queue"),
                    Ref.directory(uri=uris.PLAYLISTS, name="Playlists"),
                ]
            if kind == "podcasts":
                return [
                    Ref.directory(uri=uris.podcast_uri(int(podcast["id"])), name=podcast.get("title") or "")
                    for podcast in self.client.podcasts()
                ]
            if kind == "podcast" and item_id is not None:
                return [
                    Ref.track(uri=uris.episode_uri(int(episode["id"])), name=episode.get("title") or "")
                    for episode in self.client.episodes(item_id)
                ]
            if kind == "queue":
                return [
                    Ref.track(
                        uri=uris.episode_uri(int(item["episode"]["id"])),
                        name=item["episode"].get("title") or "",
                    )
                    for item in self.client.queue()
                    if isinstance(item.get("episode"), dict)
                ]
            if kind == "playlists":
                return [
                    Ref.playlist(uri=uris.playlist_uri(int(playlist["id"])), name=playlist.get("name") or "")
                    for playlist in self.client.playlists()
                ]
            if kind == "playlist" and item_id is not None:
                return self._playlist_refs(item_id)
        except MionApiError as err:
            logger.warning("Mopidy-Mion: browse failed for %s: %s", uri, err)
            return []
        return []

    def _playlist_refs(self, playlist_id):
        payload = self.client.playlist(playlist_id)
        refs = []
        for item in payload.get("items", []):
            episode_id = int(item["episode_id"])
            name = ""
            try:
                name = self.client.episode(episode_id).get("title") or ""
            except MionApiError as err:
                logger.debug("Mopidy-Mion: could not load episode %s: %s", episode_id, err)
            refs.append(Ref.track(uri=uris.episode_uri(episode_id), name=name))
        return refs

    def lookup(self, uris_to_lookup):
        tracks = []
        for uri in uris_to_lookup:
            parsed = uris.parse(uri)
            if parsed is None or parsed[0] != "episode" or parsed[1] is None:
                continue
            try:
                tracks.append(track_from_episode(self.client.episode(parsed[1])))
            except MionApiError as err:
                logger.warning("Mopidy-Mion: lookup failed for %s: %s", uri, err)
        return tracks

    def search(self, query, uris=None, exact=False):
        term = (query or "").strip()
        if not term:
            return SearchResult(uri="mion:search", tracks=[])
        try:
            payload = self.client.search(term)
        except MionApiError as err:
            logger.warning("Mopidy-Mion: search failed for %r: %s", term, err)
            return SearchResult(uri="mion:search", tracks=[])
        tracks = [track_from_episode(episode) for episode in payload.get("episodes", [])]
        return SearchResult(uri="mion:search", tracks=tracks)
