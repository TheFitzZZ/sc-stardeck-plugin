import base64
import io
from pathlib import Path

from PIL import Image


def asset_path(directory, name):
    if not isinstance(name, str) or not name or Path(name).is_absolute():
        return None
    for extension in ("", ".png", ".svg"):
        candidate = (directory / (name + extension)).resolve()
        if candidate.is_relative_to(directory) and candidate.is_file():
            return candidate
    return None


def image_media(directory, source):
    """Resolve packaged artwork or decode a raster data URI; empty means reset."""
    if source is None or source == "":
        return None
    if not isinstance(source, str):
        raise ValueError("Invalid image.")
    if source.startswith("data:"):
        mime, _, encoded = source.partition(",")
        known_types = {
            "data:image/png;base64": "PNG",
            "data:image/jpeg;base64": "JPEG",
            "data:image/webp;base64": "WEBP",
        }
        if mime not in known_types:
            raise ValueError("Invalid image.")
        with Image.open(io.BytesIO(base64.b64decode(encoded, validate=True)), formats=[known_types[mime]]) as image:
            if image.width > 2048 or image.height > 2048:
                raise ValueError("Image is too large.")
            return image.convert("RGBA")
    path = asset_path(directory, source)
    if path and path.suffix.lower() in (".png", ".jpg", ".jpeg", ".svg"):
        return path
    raise ValueError("Invalid image path.")
