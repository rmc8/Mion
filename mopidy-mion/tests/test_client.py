import importlib.util
import json
import unittest
import urllib.parse
from pathlib import Path
from unittest import mock

_SRC = Path(__file__).resolve().parents[1] / "src" / "mopidy_mion"


def _load(name):
    spec = importlib.util.spec_from_file_location(name, _SRC / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


uris = _load("uris")
api = _load("api")
MionApiError = api.MionApiError
MionClient = api.MionClient


class FakeResponse:
    def __init__(self, payload):
        self._payload = payload

    def read(self):
        return json.dumps(self._payload).encode("utf-8")

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False


class UriTests(unittest.TestCase):
    def test_parse_root_and_directories(self):
        self.assertEqual(uris.parse("mion:"), ("root", None))
        self.assertEqual(uris.parse("mion:podcasts"), ("podcasts", None))
        self.assertEqual(uris.parse("mion:queue"), ("queue", None))
        self.assertEqual(uris.parse("mion:playlists"), ("playlists", None))

    def test_parse_entities(self):
        self.assertEqual(uris.parse("mion:podcast:12"), ("podcast", 12))
        self.assertEqual(uris.parse("mion:episode:34"), ("episode", 34))
        self.assertEqual(uris.parse("mion:playlist:5"), ("playlist", 5))

    def test_parse_rejects_unknown(self):
        self.assertIsNone(uris.parse("http://example.com"))
        self.assertIsNone(uris.parse("mion:podcast:abc"))
        self.assertIsNone(uris.parse("mion:unknown:1"))


class ClientTests(unittest.TestCase):
    def test_stream_url_requests_endpoint_with_auth(self):
        client = MionClient("http://localhost:8000/", "secret-key")
        with mock.patch("urllib.request.urlopen", return_value=FakeResponse({"url": "http://x/stream"})) as urlopen:
            url = client.stream_url(7)
        self.assertEqual(url, "http://x/stream")
        request = urlopen.call_args.args[0]
        self.assertEqual(request.full_url, "http://localhost:8000/api/v1/episodes/7/stream-url")
        self.assertEqual(request.get_header("Authorization"), "Bearer secret-key")

    def test_search_encodes_query(self):
        client = MionClient("http://localhost:8000", "key")
        with mock.patch(
            "urllib.request.urlopen",
            return_value=FakeResponse({"podcasts": [], "episodes": []}),
        ) as urlopen:
            client.search("café talk")
        parsed = urllib.parse.urlparse(urlopen.call_args.args[0].full_url)
        self.assertEqual(parsed.path, "/api/v1/library/search")
        self.assertEqual(urllib.parse.parse_qs(parsed.query)["q"], ["café talk"])

    def test_missing_stream_url_raises(self):
        client = MionClient("http://localhost:8000", "key")
        with mock.patch("urllib.request.urlopen", return_value=FakeResponse({"episode_id": 1})):
            with self.assertRaises(MionApiError):
                client.stream_url(1)


if __name__ == "__main__":
    unittest.main()
