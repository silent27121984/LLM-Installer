"""Build the Finder window without Finder automation or Accessibility permissions."""
from pathlib import Path
import sys

from dmgbuild import build_dmg
from ds_store import DSStore

POSITIONS = {"LLM Installer.app": (176, 213), "Applications": (504, 213)}


def create(root, label, output):
    app = root / "LLM Installer.app"
    build_dmg(
        str(output),
        "LLM Installer - " + label,
        settings={
            "format": "UDZO",
            "filesystem": "HFS+",
            "files": [str(app)],
            "symlinks": {"Applications": "/Applications"},
            "icon": str(app / "Contents/Resources/AppIcon.icns"),
            "background": str(root / "background.png"),
            "window_rect": ((120, 120), (680, 380)),
            "icon_size": 110,
            "text_size": 14,
            "icon_locations": POSITIONS,
            # Hiding the extension explicitly adds FinderInfo to the signed
            # bundle. Leave it to the user's Finder preferences instead.
        },
    )


def verify(volume):
    link = volume / "Applications"
    if not link.is_symlink() or str(link.readlink()) != "/Applications":
        raise ValueError("Invalid Applications link")
    if not (volume / ".background.tiff").is_file():
        raise ValueError("Missing Retina background")
    with DSStore.open(str(volume / ".DS_Store"), "r") as store:
        for name, pos in POSITIONS.items():
            if tuple(store[name]["Iloc"])[:2] != pos:
                raise ValueError("Unexpected Finder position for " + name)
        if store["."]["icvp"]["backgroundType"] != 2:
            raise ValueError("Missing Finder background reference")
    print("Finder layout and Applications link verified")


if __name__ == "__main__":
    if sys.argv[1] == "verify":
        verify(Path(sys.argv[2]))
    else:
        create(Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]))
