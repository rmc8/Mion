import logging
import pathlib
from importlib.metadata import PackageNotFoundError, version

from mopidy import config, ext

try:
    __version__ = version("Mopidy-Mion")
except PackageNotFoundError:
    __version__ = "0.1.1"

logger = logging.getLogger(__name__)


class Extension(ext.Extension):
    dist_name = "Mopidy-Mion"
    ext_name = "mion"
    version = __version__

    def get_default_config(self):
        return config.read(pathlib.Path(__file__).parent / "ext.conf")

    def get_config_schema(self):
        schema = super().get_config_schema()
        schema["api_url"] = config.String()
        schema["api_key"] = config.Secret()
        return schema

    def setup(self, registry):
        from .backend import MionBackend

        registry.add("backend", MionBackend)
