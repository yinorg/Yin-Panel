#!/usr/bin/env python3
"""Package the editable built-in themes into the zips the binary embeds.

`backend/resources/builtin-themes/<package>/` is the source of truth: a
`manifest.json`, the DTCG documents it references, and the declared resources.
This script refreshes the `sha256` of every declared resource, then writes
`<package>.zip` next to the directory. The Rust side reads only the zip, so keep
this in the release flow whenever a built-in theme changes:

    python3 scripts/build-builtin-themes.py

The zip is written with fixed timestamps so packaging twice produces identical
bytes; the revision id is computed by the server from the file contents, not
from the zip.
"""

import hashlib
import json
import pathlib
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
THEMES = ROOT / "backend" / "resources" / "builtin-themes"
FIXED_TIME = (2020, 1, 1, 0, 0, 0)


def sha256(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def package(directory: pathlib.Path) -> pathlib.Path:
    manifest_path = directory / "manifest.json"
    manifest = json.loads(manifest_path.read_text())
    entries = ["manifest.json"]

    for document in (manifest.get("tokens") or {}).get("documents", {}).values():
        entries.append(document)
    for resource in manifest.get("resources") or []:
        resource["sha256"] = sha256(directory / resource["path"])
        entries.append(resource["path"])

    manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")

    archive = directory.parent / f"{manifest['id']}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as bundle:
        for name in sorted(entries):
            info = zipfile.ZipInfo(name, FIXED_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            bundle.writestr(info, (directory / name).read_bytes())

    return archive


def main() -> None:
    for directory in sorted(THEMES.iterdir()):
        if not directory.is_dir():
            continue
        archive = package(directory)
        manifest = json.loads((directory / "manifest.json").read_text())
        print(f"  {manifest['id']:18s} {manifest['version']:10s} -> {archive.name} ({archive.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
