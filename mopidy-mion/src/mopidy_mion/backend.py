import pykka
from mopidy import backend, exceptions

from .api import MionClient
from .library import MionLibraryProvider
from .playback import MionPlaybackProvider
from .playlists import MionPlaylistsProvider


class MionBackend(pykka.ThreadingActor, backend.Backend):
    uri_schemes = ["mion"]

    def __init__(self, config, audio):
        super().__init__()
        self.config = config
        api_url = config["mion"]["api_url"]
        api_key = config["mion"]["api_key"]
        if not api_key:
            raise exceptions.BackendError("Mopidy-Mion: api_key must be set in the [mion] config section.")
        self.client = MionClient(api_url, api_key)
        self.library = MionLibraryProvider(self)
        self.playback = MionPlaybackProvider(audio=audio, backend=self)
        self.playlists = MionPlaylistsProvider(self)
