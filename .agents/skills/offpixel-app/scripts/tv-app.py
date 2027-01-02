#!/usr/bin/env python3
"""Puts an app of your own on a rooted LG TV that runs Offpixel, and shows you what it looks like there.

  tv-app.py new <folder> --id com.example.hello --title "Hello"   a working app to start from
  tv-app.py check <folder>                 what would go wrong on the TV
  tv-app.py pack <folder> [file.ipk]       build the package only
  tv-app.py install <folder>               check, pack, copy, install, start
  tv-app.py start <id> [json]              start it, with launch parameters
  tv-app.py stop <id>
  tv-app.py shot [picture.jpg]             picture of the TV's screen
  tv-app.py list                           your own apps on the TV
  tv-app.py tile <id> <tile.png> [logo.png]   artwork of your own on Offpixel's home screen
  tv-app.py remove <id>

The TV's address comes from --tv or OFFPIXEL_TV. The key comes from --key or OFFPIXEL_KEY; without one it is the key the
Offpixel app for Mac has made. Only Python's standard library and `ssh` are needed.
"""
import argparse, io, json, os, re, shlex, struct, subprocess, sys, tarfile, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
TEMPLATE = os.path.join(HERE, "..", "assets", "template")
MAC_KEY = os.path.expanduser("~/Library/Application Support/Offpixel/id_ed25519")
APPS = "/media/developer/apps/usr/palm/applications"
OFFPIXEL = "org.webosbrew.offpixel"
APP_ID = re.compile(r"[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)+")
NOT_YOURS = ("com.webos.", "com.palm.", "com.lge.", "com.lg.", OFFPIXEL)
LEFT_OUT = {"node_modules", "__MACOSX"}

# What the web engine of webOS 6 (Chromium 79) does not know. A page that uses it is not half broken but usually blank.
TOO_NEW = [
    (r"\.(js|html?)$", r"\?\.[A-Za-z_\[(]", "optional chaining `?.` (Chromium 80)"),
    (r"\.(js|html?)$", r"[\w)\]]\s*\?\?=?\s*[\w\"'({\[]", "`??` (Chromium 80)"),
    (r"\.(js|html?)$", r"\.replaceAll\(", "`replaceAll` (Chromium 85)"),
    (r"\.(js|html?)$", r"\.at\(-?\d+\)", "`.at()` (Chromium 92)"),
    (r"\.(css|html?)$", r"(^|[;{\s])inset\s*:", "CSS `inset` (Chromium 87); write top, right, bottom, left"),
    (r"\.(css|html?)$", r"(^|[;{\s])aspect-ratio\s*:", "CSS `aspect-ratio` (Chromium 88)"),
    (r"\.(css|html?)$", r":(is|where|has|focus-visible)\b", "CSS `:is`, `:where`, `:has`, `:focus-visible` (Chromium 86 to 105)"),
    (r"\.(css|html?)$", r"@(layer|container)\b", "CSS `@layer`, `@container` (Chromium 99, 105)"),
]


def stop(text):
    sys.exit("error: " + text)


# ---- the app on this computer ------------------------------------------------------------------------------

def manifest(folder):
    path = os.path.join(folder, "appinfo.json")
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError) as e:
        stop("%s: %s" % (path, e))


def picture(path):
    """(kind, width, height) of a PNG, or (None, 0, 0)."""
    try:
        with open(path, "rb") as f:
            head = f.read(24)
    except OSError:
        return None, 0, 0
    if head[:8] == b"\x89PNG\r\n\x1a\n" and len(head) == 24:
        return ("png",) + struct.unpack(">II", head[16:24])
    return None, 0, 0


def files(folder):
    for root, dirs, names in os.walk(folder):
        dirs[:] = sorted(d for d in dirs if not d.startswith(".") and d not in LEFT_OUT)
        for name in sorted(names):
            if not name.startswith(".") and not name.endswith((".map", ".ipk")):
                path = os.path.join(root, name)
                yield path, os.path.relpath(path, folder).replace(os.sep, "/")


def check(folder):
    """Two lists: what has to be changed, and what should be looked at."""
    info, wrong, look = manifest(folder), [], []
    app = str(info.get("id", ""))
    if not APP_ID.fullmatch(app) or len(app) > 100:
        wrong.append("id: small letters, digits, dots and dashes, such as com.example.hello")
    if app.startswith(NOT_YOURS):
        wrong.append("id: %s belongs to somebody else" % app)
    if not re.fullmatch(r"\d{1,9}\.\d{1,9}\.\d{1,9}", str(info.get("version", ""))):
        wrong.append("version: three numbers, such as 1.0.0")
    if not str(info.get("title", "")).strip():
        wrong.append("title is missing")
    if info.get("type") not in ("web", "native"):
        wrong.append('type: "web", or "native" for a compiled program')
    if info.get("visible") is False:
        wrong.append("visible is false: the home screen would not show it")

    def inside(key):
        name = str(info.get(key, ""))
        path = os.path.realpath(os.path.join(folder, name))
        ours = path.startswith(os.path.realpath(folder) + os.sep)
        return path if name and ours and os.path.isfile(path) else None

    if not inside("main"):
        wrong.append("main: there is no such file")
    for key, side, needed in (("icon", 80, True), ("largeIcon", 130, False)):
        path = inside(key)
        if not path:
            (wrong if needed else look).append("%s: a PNG of %dx%d is missing" % (key, side, side))
        elif picture(path) != ("png", side, side):
            (wrong if needed else look).append("%s: has to be a PNG of %dx%d" % (key, side, side))
    path = inside("extraLargeIcon")
    if not path:
        look.append("extraLargeIcon is missing: the logo on the home screen will be small")
    else:
        kind, w, h = picture(path)
        if not kind or os.path.getsize(path) > 2 << 20:
            wrong.append("extraLargeIcon: a PNG of at most 2 MB")
        elif w < 280 and h < 140:
            look.append("extraLargeIcon: %dx%d is small; the logo itself should be 280 wide or 140 high" % (w, h))
    if not info.get("iconColor"):
        look.append("iconColor is missing: it is the colour of the tile")
    if info.get("type") == "web":
        if info.get("disableBackHistoryAPI") is not True:
            look.append("disableBackHistoryAPI is not true: the Back key will not reach the app")
        for path, name in files(folder):
            if not re.search(r"\.(js|css|html?)$", name):
                continue
            with open(path, encoding="utf-8", errors="replace") as f:
                text = f.read()
            for block in re.findall(r"\{([^{}]*)\}", text if name.endswith(("css", "html", "htm")) else ""):
                if re.search(r"display\s*:\s*(inline-)?flex", block) and re.search(r"(^|[;\s])(row-|column-)?gap\s*:", block):
                    look.append("%s: `gap` in a flex box (Chromium 84); use margins or a grid" % name)
                    break
            for ending, pattern, what in TOO_NEW:
                if re.search(ending, name) and re.search(pattern, text, re.M):
                    look.append("%s: %s" % (name, what))
            if re.search(r"(sk-[A-Za-z0-9_-]{20,}|AIza[\w-]{30,}|BEGIN [A-Z ]*PRIVATE KEY)", text):
                wrong.append("%s: there is a secret key in it. Keep it on a computer and ask that one" % name)
    return info, wrong, look


def report(folder):
    info, wrong, look = check(folder)
    for text in look:
        print("look at  " + text)
    for text in wrong:
        print("wrong    " + text)
    if wrong:
        sys.exit(1)
    return info


def archive(entries):
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode="w:gz", format=tarfile.GNU_FORMAT) as tar:
        for name, data, mode in entries:
            item = tarfile.TarInfo(name)
            item.mtime, item.uname, item.gname, item.mode = int(time.time()), "root", "root", mode
            if data is None:
                item.type = tarfile.DIRTYPE
                tar.addfile(item)
            else:
                item.size = len(data)
                tar.addfile(item, io.BytesIO(data))
    return out.getvalue()


def pack(folder):
    """An IPK. By hand, because the `ar` of macOS makes archives webOS finds empty."""
    info = manifest(folder)
    app = info["id"]
    base = "./usr/palm/applications/" + app
    entries, known = [], set()

    def folder_for(path):
        if path not in known and path != ".":
            folder_for(os.path.dirname(path))
            known.add(path)
            entries.append((path, None, 0o755))

    folder_for(base)
    for path, name in files(folder):
        folder_for(os.path.dirname(base + "/" + name))
        runs = info["type"] == "native" and name == info["main"]
        with open(path, "rb") as f:
            entries.append((base + "/" + name, f.read(), 0o755 if runs else 0o644))
    about = "".join(k + ": " + v + "\n" for k, v in (
        ("Package", app), ("Version", info["version"]), ("Section", "misc"), ("Priority", "optional"),
        ("Architecture", "arm" if info["type"] == "native" else "all"), ("Installed-Size", "1"),
        ("Maintainer", "nobody"), ("Description", " ".join(str(info["title"]).split())),
        ("webOS-Package-Format-Version", "2"), ("webOS-Packager-Version", "x.y.x")))
    out = b"!<arch>\n"
    for name, data in (("debian-binary", b"2.0\n"),
                       ("control.tar.gz", archive([("./control", about.encode(), 0o644)])),
                       ("data.tar.gz", archive(entries))):
        head = "%-16s%-12d%-6d%-6d%-8s%-10d`\n" % (name + "/", int(time.time()), 0, 0, "100644", len(data))
        out += head.encode() + data + (b"\n" if len(data) % 2 else b"")
    return info, out


def new(folder, app, title):
    if os.path.exists(folder) and os.listdir(folder):
        stop("%s is not empty" % folder)
    if not APP_ID.fullmatch(app) or app.startswith(NOT_YOURS):
        stop("--id: a name of your own, such as com.example.hello")
    for path, name in files(TEMPLATE):
        with open(path, "rb") as f:
            data = f.read()
        if name == "appinfo.json":
            info = json.loads(data.decode())
            info.update(id=app, title=title)
            data = (json.dumps(info, indent=2, ensure_ascii=False) + "\n").encode()
        to = os.path.join(folder, name)
        os.makedirs(os.path.dirname(to), exist_ok=True)
        with open(to, "wb") as f:
            f.write(data)
    print("%s is ready. Next: change it, then tv-app.py check, then install" % folder)


# ---- the TV ------------------------------------------------------------------------------------------------

class TV:
    def __init__(self, address, key):
        if not address:
            stop("which TV? --tv <address> or OFFPIXEL_TV. Offpixel shows it under Settings, Network")
        if address.startswith("-"):
            stop("not an address: " + address)
        self.ssh = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "StrictHostKeyChecking=accept-new"]
        key = key or (MAC_KEY if os.path.exists(MAC_KEY) else None)
        if key:
            self.ssh += ["-o", "IdentitiesOnly=yes", "-i", key]
        self.ssh.append("root@" + address)

    def run(self, command, data=None):
        done = subprocess.run(self.ssh + [command], input=data if data is not None else b"", stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE)
        if done.returncode == 255:
            stop("no connection: " + done.stderr.decode(errors="replace").strip())
        if done.returncode:
            stop("the TV says: " + (done.stderr or done.stdout).decode(errors="replace").strip())
        return done.stdout

    def luna(self, uri, payload):
        """One call to a service of webOS. Without `</dev/null` luna-send says nothing over SSH."""
        out = self.run("luna-send -n 1 -w 8000 %s %s </dev/null" % (
            shlex.quote("luna://" + uri), shlex.quote(json.dumps(payload))))
        try:
            reply = json.loads(out.decode(errors="replace"))
        except ValueError:
            stop("%s does not answer" % uri)
        if reply.get("returnValue") is not True:
            stop("%s: %s" % (uri, reply.get("errorText", reply)))
        return reply

    def install(self, app, package):
        path = "/tmp/%s.ipk" % app
        self.run("cat > " + shlex.quote(path), package)
        ask = json.dumps({"id": "com.ares.defaultName", "ipkUrl": path, "subscribe": True})
        child = subprocess.Popen(
            self.ssh + ["luna-send -i luna://com.webos.appInstallService/dev/install %s </dev/null" % shlex.quote(ask)],
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        late = threading.Timer(90, child.kill)
        late.start()
        result = "no answer within 90 seconds"
        for line in child.stdout:
            try:
                reply = json.loads(line.decode(errors="replace"))
            except ValueError:
                continue
            details = reply.get("details") or {}
            state = str(details.get("state", ""))
            if reply.get("returnValue") is False or "fail" in state:
                result = details.get("reason") or reply.get("errorText") or state
                break
            if state == "installed":
                result = None
                break
        late.cancel()
        child.kill()
        self.run("rm -f " + shlex.quote(path))
        if result:
            stop("not installed: %s" % result)

    def start(self, app, params):
        self.luna("com.webos.applicationManager/launch", {"id": app, "params": params})

    def shot(self, to):
        path = "/tmp/tv-app-shot.jpg"
        self.luna("com.webos.service.capture/executeOneShot",
                  {"path": path, "method": "DISPLAY", "format": "JPG", "width": 1920, "height": 1080})
        data = self.run("cat %s; rm -f %s" % (path, path))
        with open(to, "wb") as f:
            f.write(data)
        print(to)


def own(app):
    if not APP_ID.fullmatch(app) or app.startswith(NOT_YOURS):
        stop("not an app of yours: " + app)
    return app


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--tv", default=os.environ.get("OFFPIXEL_TV"))
    p.add_argument("--key", default=os.environ.get("OFFPIXEL_KEY"))
    p.add_argument("--id")
    p.add_argument("--title")
    p.add_argument("what", choices=["new", "check", "pack", "install", "start", "stop", "shot", "list", "tile", "remove"])
    p.add_argument("rest", nargs="*")
    a = p.parse_intermixed_args()
    need = {"new": 1, "check": 1, "pack": 1, "install": 1, "start": 1, "stop": 1, "tile": 2, "remove": 1}
    if len(a.rest) < need.get(a.what, 0):
        p.error("something is missing after %r" % a.what)
    rest = a.rest + [None, None]

    if a.what == "new":
        return new(rest[0], a.id or "", a.title or "My App")
    if a.what == "check":
        _, _, look = check(rest[0])
        report(rest[0])
        return print("nothing is wrong, but see above" if look else "ready for the TV")
    if a.what == "pack":
        report(rest[0])
        info, package = pack(rest[0])
        to = rest[1] or "%s_%s.ipk" % (info["id"], info["version"])
        with open(to, "wb") as f:
            f.write(package)
        return print(to)

    tv = TV(a.tv, a.key)
    if a.what == "install":
        report(rest[0])
        info, package = pack(rest[0])
        tv.install(info["id"], package)
        tv.start(info["id"], {})
        print("%s %s is on the TV and open. Offpixel shows it after its other apps." % (info["title"], info["version"]))
    elif a.what == "start":
        try:
            params = json.loads(rest[1] or "{}")
        except ValueError as e:
            stop("parameters: %s" % e)
        tv.start(rest[0], params)
    elif a.what == "stop":
        tv.luna("com.webos.applicationManager/closeByAppId", {"id": rest[0]})
    elif a.what == "shot":
        tv.shot(rest[0] or "tv.jpg")
    elif a.what == "list":
        reply = tv.luna("com.webos.applicationManager/listApps", {"properties": ["id", "title", "version", "folderPath"]})
        for x in reply.get("apps", []):
            if str(x.get("folderPath", "")).startswith(APPS):
                print("%-44s %-10s %s" % (x.get("id"), x.get("version"), x.get("title")))
    elif a.what == "tile":
        app, folder = own(rest[0]), "%s/%s/assets/tiles" % (APPS, OFFPIXEL)
        for path, end in ((rest[1], ".png"), (rest[2], "-logo.png")):
            if path:
                if picture(path) != ("png", 500, 280):
                    stop("%s: has to be a PNG of 500x280" % path)
                with open(path, "rb") as f:
                    to = shlex.quote("%s/%s%s" % (folder, app, end))
                    tv.run("mkdir -p %s && cat > %s && chmod 644 %s" % (shlex.quote(folder), to, to), f.read())
        print("Shown after Settings, Home Screen, Restart Home Screen.")
    elif a.what == "remove":
        tv.luna("com.webos.appInstallService/dev/remove", {"id": own(rest[0])})
        print("removed")


if __name__ == "__main__":
    main()
