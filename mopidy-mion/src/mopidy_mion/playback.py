import logging

from mopidy import backend

from . import uris
from .api import MionApiError

logger = logging.getLogger(__name__)


class MionPlaybackProvider(backend.PlaybackProvider):
    def translate_uri(self, uri):
        parsed = uris.parse(uri)
        if parsed is None or parsed[0] != "episode" or parsed[1] is None:
            return None
        try:
            return self.backend.client.stream_url(parsed[1])
        except MionApiError as err:
            logger.error("Mopidy-Mion: could not resolve stream URL for %s: %s", uri, err)
            return None
