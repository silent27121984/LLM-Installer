"""Assemble the macOS bundle from a single-architecture release executable."""
import argparse
from pathlib import Path
import plistlib
import re
import shutil
import struct

ROOT = Path(__file__).resolve().parents[2]
ARCH = {"arm64": 0x0100000C, "x86_64": 0x01000007}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arch", choices=ARCH)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path, help="Fresh staging directory")
    args = parser.parse_args()
    with args.binary.open("rb") as f:
        magic, cpu, _, kind = struct.unpack("<4I", f.read(16))
    if (magic, cpu, kind) != (0xFEEDFACF, ARCH[args.arch], 2):
        parser.error("Expected a thin Mach-O executable for " + args.arch)
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    version = re.search(r'^version = "(\d+\.\d+\.\d+)"', manifest, re.M)[1]
    contents = args.out / "LLM Installer.app" / "Contents"
    contents.mkdir(parents=True, exist_ok=False)
    (contents / "MacOS").mkdir()
    (contents / "Resources").mkdir()
    dest = contents / "MacOS/llm-installer"
    shutil.copyfile(args.binary, dest)
    dest.chmod(0o755)
    info = {
        "CFBundleName": "LLM Installer",
        "CFBundleDisplayName": "LLM Installer",
        "CFBundleExecutable": dest.name,
        "CFBundleIdentifier": "com.llminstaller.desktop",
        "CFBundlePackageType": "APPL",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "CFBundleIconFile": "AppIcon.icns",
        "CFBundleDevelopmentRegion": "ru",
        "CFBundleSupportedPlatforms": ["MacOSX"],
        "LSMinimumSystemVersion": "13.3",
        "NSHighResolutionCapable": True,
        "NSPrincipalClass": "NSApplication",
        "NSAppTransportSecurity": {"NSAllowsLocalNetworking": True},
    }
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    print(version)


if __name__ == "__main__":
    main()
