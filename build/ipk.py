#!/usr/bin/env python3
"""Pack dist/offpixel-tv.tar.gz as an IPK for the Homebrew Channel, with the manifest its store reads.

usage: build/ipk.py        (after build/package.sh, which calls it)

An IPK is a Debian package with other paths: an ar archive of `debian-binary`, `control.tar.gz` and `data.tar.gz`.
LG's packer (ares-package) needs Node and makes every folder writable for everybody, so this does it by hand.
"""
import gzip
import hashlib
import io
import json
import pathlib
import tarfile

DIST = pathlib.Path(__file__).resolve().parent.parent / "dist"
RELEASES = "https://github.com/nicolaswehmeyer/offpixel/releases"
SOURCE = "https://github.com/nicolaswehmeyer/offpixel"


def targz(files):
    """`files` maps paths to (bytes, mode). The same input always gives the same archive."""
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        folders = {str(p) for name in files for p in pathlib.PurePosixPath(name).parents} - {"."}
        for folder in sorted(folders):
            entry = tarfile.TarInfo(folder)
            entry.type, entry.mode = tarfile.DIRTYPE, 0o755
            tar.addfile(entry)
        for name, (data, mode) in sorted(files.items()):
            entry = tarfile.TarInfo(name)
            entry.size, entry.mode = len(data), mode
            tar.addfile(entry, io.BytesIO(data))
    return gzip.compress(raw.getvalue(), 9, mtime=0)


def ar(members):
    out = b"!<arch>\n"
    for name, data in members:
        out += f"{name:<16}{0:<12}{0:<6}{0:<6}{'100644':<8}{len(data):<10}`\n".encode() + data
        out += b"\n" * (len(data) % 2)
    return out


files = {}
with tarfile.open(DIST / "offpixel-tv.tar.gz") as package:
    for entry in package:
        if entry.isfile():
            files[entry.name.split("/", 1)[1]] = (package.extractfile(entry).read(), entry.mode & 0o755)

info = json.loads(files["app/appinfo.json"][0])
app, version = info["id"], info["version"]
# The app itself lies open; what needs root goes to `system`, where tv/install.sh --setup finds it.
data = {}
for name, content in files.items():
    place = name.removeprefix("app/") if name.startswith("app/") else f"system/{name}"
    data[f"usr/palm/applications/{app}/{place}"] = content
package_info = {"id": app, "version": version, "app": app}
data[f"usr/palm/packages/{app}/packageinfo.json"] = (json.dumps(package_info, indent=2).encode(), 0o644)

control = f"""Package: {app}
Version: {version}
Section: misc
Priority: optional
Architecture: arm
Installed-Size: {sum(len(d) for d, _ in data.values())}
Maintainer: N/A <nobody@example.com>
Description: {info["appDescription"]}
webOS-Package-Format-Version: 2
"""
ipk = ar([
    ("debian-binary", b"2.0\n"),
    ("control.tar.gz", targz({"control": (control.encode(), 0o644)})),
    ("data.tar.gz", targz(data)),
])
name = f"{app}_{version}_arm.ipk"
for old in DIST.glob("*.ipk"):
    old.unlink()
(DIST / name).write_bytes(ipk)

manifest = {
    "id": app,
    "version": version,
    "type": info["type"],
    "title": info["title"],
    "appDescription": info["appDescription"],
    "iconUri": f"{RELEASES}/download/v{version}/icon.png",
    "sourceUrl": SOURCE,
    "rootRequired": True,
    "ipkUrl": f"{RELEASES}/download/v{version}/{name}",
    "ipkHash": {"sha256": hashlib.sha256(ipk).hexdigest()},
    "ipkSize": len(ipk),
}
(DIST / f"{app}.manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
(DIST / "icon.png").write_bytes(files["app/icon.png"][0])
print(f"{name}  {len(ipk)} bytes")
