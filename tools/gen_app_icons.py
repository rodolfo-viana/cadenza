#!/usr/bin/env python3
"""Build the desktop and UI icons from src-tauri/icons/icon2.png.

    python3 tools/gen_app_icons.py

Requires Node.js to run the Tauri CLI's `icon` command.
"""

import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "src-tauri/icons"
SOURCE = ICONS / "icon2.png"
TAURI_ICON = ["npx", "--yes", "@tauri-apps/cli@2.12.1", "icon"]
BUNDLE_ICONS = ("32x32.png", "128x128.png", "128x128@2x.png", "icon.png", "icon.ico")
# The interface draws the icon at 72 px at most: it gets the 256 px one, not the artwork.
UI_ICON = "128x128@2x.png"


def main() -> None:
    """Refresh the bundle icons and the copy served by the frontend."""
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run([*TAURI_ICON, str(SOURCE), "-o", tmp], check=True, stdout=subprocess.DEVNULL)
        for name in BUNDLE_ICONS:
            shutil.copyfile(Path(tmp) / name, ICONS / name)
    shutil.copyfile(ICONS / UI_ICON, ROOT / "ui/cadenza.png")


if __name__ == "__main__":
    main()
