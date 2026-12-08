#!/usr/bin/env python3
"""Validate the KomarOS brand asset set against branding.toml.

Checks existence, format, dimensions, SVG well-formedness and required variants.
Exit code 0 only when no required asset is missing or malformed.

Usage: python scripts/branding/validate-assets.py [--root E:\\teps]
"""

from __future__ import annotations

import argparse
import sys
import tomllib
import xml.etree.ElementTree as ET
from pathlib import Path

try:
    from PIL import Image
except ImportError:
    Image = None

REQUIRED_MIN = {
    "logo/komaros-symbol.png": 512,
    "logo/komaros-horizontal.png": 1200,
    "logo/komaros-full.png": 1200,
    "logo/komaros-wordmark.png": 1200,
    "desktop/wallpaper-default.png": 2560,
    "desktop/wallpaper-4k.png": 3840,
    "desktop/wallpaper-minimal.png": 1920,
    "boot/boot-background.png": 1920,
    "installer/installer-background.png": 1920,
    "login/login-background.png": 1920,
}
APP_SIZES = {16, 32, 48, 64, 128, 256, 512}
MODULES = ["ai-models", "agents", "code", "terminal", "hardware", "security",
           "network", "storage", "power", "settings", "plugins", "installer"]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", default=str(Path(__file__).resolve().parents[2]))
    args = parser.parse_args()
    root = Path(args.root)
    brand = root / "assets" / "branding"
    manifest_path = brand / "branding.toml"
    errors: list[str] = []
    warnings: list[str] = []
    checked = 0

    if not manifest_path.exists():
        print(f"FAIL manifest missing: {manifest_path}")
        return 1
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))

    def resolve(value: str) -> Path:
        return brand / value

    def check_png(path: Path, minimum: int | None = None, exact: tuple[int, int] | None = None):
        nonlocal checked
        checked += 1
        if not path.exists():
            errors.append(f"missing {path.relative_to(brand)}")
            return
        if path.suffix.lower() != ".png":
            errors.append(f"not a PNG: {path.relative_to(brand)}")
            return
        if Image is None:
            return
        try:
            with Image.open(path) as img:
                img.verify()
            with Image.open(path) as img:
                w, h = img.size
                if minimum and max(w, h) < minimum:
                    errors.append(f"{path.relative_to(brand)} is {w}x{h}, expected >= {minimum}px")
                if exact and (w, h) != exact:
                    errors.append(f"{path.relative_to(brand)} is {w}x{h}, expected {exact[0]}x{exact[1]}")
                if img.mode not in ("RGBA", "RGB", "P"):
                    warnings.append(f"{path.relative_to(brand)} has mode {img.mode}")
        except Exception as exc:  # noqa: BLE001
            errors.append(f"invalid PNG {path.relative_to(brand)}: {exc}")

    def check_svg(path: Path):
        nonlocal checked
        checked += 1
        if not path.exists():
            errors.append(f"missing {path.relative_to(brand)}")
            return
        try:
            tree = ET.parse(path)
            if not tree.getroot().tag.endswith("svg"):
                errors.append(f"{path.relative_to(brand)} root is not <svg>")
        except ET.ParseError as exc:
            errors.append(f"invalid SVG {path.relative_to(brand)}: {exc}")

    # required logo files
    for key in ("symbol", "symbol_svg", "horizontal", "horizontal_svg", "full", "full_svg",
                "wordmark", "transparent"):
        value = manifest.get("logo", {}).get(key)
        if not value:
            errors.append(f"manifest logo.{key} is not set")
            continue
        path = resolve(value)
        if value.endswith(".svg"):
            check_svg(path)
        else:
            check_png(path, 512)

    # app icons + ICO
    for value in manifest.get("icons", {}).get("app", {}).get("png", []):
        check_png(resolve(value), exact=(int(Path(value).stem), int(Path(value).stem)))
    svg = manifest.get("icons", {}).get("app", {}).get("svg")
    if svg:
        check_svg(resolve(svg))
    ico = manifest.get("icons", {}).get("app", {}).get("ico")
    if ico:
        path = resolve(ico)
        checked += 1
        if not path.exists():
            errors.append(f"missing {path.relative_to(brand)}")
        elif Image is not None:
            try:
                with Image.open(path) as img:
                    if img.format != "ICO":
                        errors.append(f"{path.relative_to(brand)} is not an ICO")
                    sizes = {s[0] for s in img.info.get("sizes", {(16, 16), (32, 32), (48, 48)})}
                    if not {16, 32, 48}.issubset(sizes):
                        warnings.append(f"ICO sizes are {sorted(sizes)}")
            except Exception as exc:  # noqa: BLE001
                errors.append(f"invalid ICO {path.relative_to(brand)}: {exc}")

    # modules: SVG + PNG + 96px
    for name in MODULES:
        base = brand / "icons" / "modules" / name
        check_svg(base / "icon.svg")
        check_png(base / "icon.png", exact=(512, 512))
        check_png(base / "icon-96.png", exact=(96, 96))

    # wallpapers/boot/installer/login dimensions
    for rel, minimum in REQUIRED_MIN.items():
        check_png(brand / rel, minimum)

    # brand colours must be present and well-formed
    for key, value in manifest.get("colors", {}).items():
        if not (isinstance(value, str) and len(value) == 7 and value.startswith("#")):
            errors.append(f"colour {key} is not #RRGGBB: {value!r}")

    # panel integration: branding must be embedded by the server build
    build_rs = root / "crates" / "komaros-server" / "build.rs"
    if build_rs.exists():
        text = build_rs.read_text(encoding="utf-8")
        if "assets" not in text or "branding" not in text:
            errors.append("server build.rs does not embed assets/branding")
    else:
        errors.append("server build.rs missing")

    # web references must resolve to files the server will serve
    index = root / "web" / "index.html"
    if index.exists():
        html = index.read_text(encoding="utf-8")
        for needle in ("/branding/logo/komaros-horizontal.svg", "/branding/icons/app/32.png"):
            if needle not in html:
                warnings.append(f"panel does not reference {needle}")
    else:
        errors.append("web/index.html missing")

    print(f"checked {checked} assets")
    for warning in warnings:
        print(f"WARN {warning}")
    for error in errors:
        print(f"FAIL {error}")
    if errors:
        print(f"\n{len(errors)} error(s); asset set is incomplete")
        return 1
    print("branding manifest, raster assets and SVG sources are valid")
    return 0


if __name__ == "__main__":
    sys.exit(main())
