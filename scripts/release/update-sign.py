#!/usr/bin/env python3
"""KomarOS update signing tool.

    keygen   create an Ed25519 key pair (private key never leaves this machine)
    manifest build and sign update-manifest.json for a release

The updater verifies the signature over the exact manifest bytes and refuses
unsigned GitHub releases. The public key is embedded in the user's config
(updates.public_key) and the private key is stored as a CI secret.

    scripts/release/update-sign.py keygen --out keys/
    scripts/release/update-sign.py manifest --version 0.2.0 --channel stable \
        --deb dist/linux/komaros_0.2.0_amd64.deb --out dist/release \
        --iso dist/iso/KomarOS-Live-x86_64.iso \
        --key keys/update-key.pem --notes-file CHANGELOG.md
"""

import argparse
import base64
import hashlib
import json
import os
import sys

try:
    from cryptography.hazmat.primitives import serialization
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
except ImportError:  # pragma: no cover - environment hint
    print("error: pip install cryptography", file=sys.stderr)
    raise SystemExit(2)


def keygen(args):
    os.makedirs(args.out, exist_ok=True)
    private_path = os.path.join(args.out, "update-key.pem")
    if os.path.exists(private_path):
        print(f"error: {private_path} already exists; refusing to overwrite", file=sys.stderr)
        return 1
    key = Ed25519PrivateKey.generate()
    pem = key.private_bytes(
        encoding=serialization.Encoding.PEM,
        format=serialization.PrivateFormat.PKCS8,
        encryption_algorithm=serialization.NoEncryption(),
    )
    with open(private_path, "wb") as fh:
        fh.write(pem)
    try:
        os.chmod(private_path, 0o600)
    except OSError:
        pass
    public_raw = key.public_key().public_bytes(
        encoding=serialization.Encoding.Raw,
        format=serialization.PublicFormat.Raw,
    )
    public_b64 = base64.b64encode(public_raw).decode()
    with open(os.path.join(args.out, "update-key.pub"), "w", encoding="utf-8") as fh:
        fh.write(public_b64 + "\n")
    print("private key:", private_path, "(keep it out of the repository)")
    print("public key (put in updates.public_key / GitHub secret):")
    print(public_b64)
    return 0


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def manifest(args):
    if not os.path.exists(args.key):
        print(f"error: private key not found: {args.key}", file=sys.stderr)
        return 1
    deb = os.path.abspath(args.deb)
    if not os.path.exists(deb):
        print(f"error: package not found: {deb}", file=sys.stderr)
        return 1
    notes = ""
    if args.notes_file and os.path.exists(args.notes_file):
        with open(args.notes_file, encoding="utf-8") as fh:
            notes = fh.read()[:8000]

    base = args.base_url.rstrip("/")
    deb_name = os.path.basename(deb)
    entry = {
        "version": args.version,
        "channel": args.channel,
        "notes": notes,
        "url": f"{base}/{deb_name}",
        "sha256": sha256(deb),
    }
    appimage = None
    if args.appimage:
        app = os.path.abspath(args.appimage)
        if os.path.exists(app):
            appimage = app
            entry["appimage_url"] = f"{base}/{os.path.basename(app)}"
            entry["appimage_sha256"] = sha256(app)
        else:
            print(f"warning: AppImage not found, not listed: {app}", file=sys.stderr)

    iso = None
    if args.iso:
        image = os.path.abspath(args.iso)
        if os.path.exists(image):
            iso = image
            entry["iso_url"] = f"{base}/{os.path.basename(image)}"
            entry["iso_sha256"] = sha256(image)
        else:
            print(f"warning: Live ISO not found, not listed: {image}", file=sys.stderr)

    body = json.dumps(entry, indent=2, ensure_ascii=False).encode()
    with open(args.key, "rb") as fh:
        key = serialization.load_pem_private_key(fh.read(), password=None)
    signature = key.sign(body)

    out = os.path.abspath(args.out)
    os.makedirs(out, exist_ok=True)
    manifest_path = os.path.join(out, "update-manifest.json")
    with open(manifest_path, "wb") as fh:
        fh.write(body)
    with open(manifest_path + ".sig", "w", encoding="ascii") as fh:
        fh.write(base64.b64encode(signature).decode() + "\n")

    sums = [f"{entry['sha256']}  {deb_name}"]
    if appimage:
        sums.append(f"{entry['appimage_sha256']}  {os.path.basename(appimage)}")
    if iso:
        sums.append(f"{entry['iso_sha256']}  {os.path.basename(iso)}")
    with open(os.path.join(out, "SHA256SUMS"), "w", encoding="utf-8") as fh:
        fh.write("\n".join(sums) + "\n")

    print(f"manifest:  {manifest_path}")
    print(f"signature: {manifest_path}.sig")
    print(f"deb sha256: {entry['sha256']}")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("keygen")
    p.add_argument("--out", default="keys")
    p.set_defaults(func=keygen)

    p = sub.add_parser("manifest")
    p.add_argument("--version", required=True)
    p.add_argument("--channel", default="stable")
    p.add_argument("--deb", required=True)
    p.add_argument("--appimage")
    p.add_argument("--iso", help="Live ISO to publish in the signed manifest")
    p.add_argument("--key", required=True)
    p.add_argument("--out", default="dist/release")
    p.add_argument("--notes-file")
    p.add_argument(
        "--base-url",
        default="https://github.com/OWNER/KomarOS/releases/latest/download",
        help="URL prefix of the release assets",
    )
    p.set_defaults(func=manifest)

    args = parser.parse_args()
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())
