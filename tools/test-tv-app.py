#!/usr/bin/env python3
"""Tests of the script in the skill `offpixel-app`, with a stand-in for the TV: `python3 tools/test-tv-app.py`."""
import importlib.util, io, json, os, stat, subprocess, sys, tarfile, tempfile, unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SKILL = os.path.join(ROOT, ".agents/skills/offpixel-app")
SCRIPT = os.path.join(SKILL, "scripts/tv-app.py")
spec = importlib.util.spec_from_file_location("tv_app", SCRIPT)
tv_app = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(tv_app)

# Runs what would run on the TV here, with a `luna-send` that answers as webOS does.
SSH = """#!/bin/sh
for last; do :; done
echo "$last" >> "$FAKE/commands"
PATH="$FAKE:$PATH" exec sh -c "$last"
"""
LUNA = """#!/bin/sh
case "$*" in
*dev/install*) echo '{"returnValue":true}'; echo '{"returnValue":true,"details":{"state":"installing"}}'
    echo "{\\"returnValue\\":true,\\"details\\":{\\"state\\":\\"$STATE\\",\\"reason\\":\\"$REASON\\"}}"; sleep 5 ;;
*listApps*) echo '{"returnValue":true,"apps":[{"id":"com.example.a","title":"A","version":"1.0.0","folderPath":"/media/developer/apps/usr/palm/applications/com.example.a"},{"id":"netflix","folderPath":"/media/cryptofs/apps"}]}' ;;
*executeOneShot*) echo picture > /tmp/tv-app-shot.jpg; echo '{"returnValue":true}' ;;
*nowhere*) echo '{"returnValue":false,"errorText":"no such app"}' ;;
*) echo '{"returnValue":true}' ;;
esac
"""


class Case(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = self.tmp.name
        self.app = os.path.join(self.dir, "my app")
        for name, text in (("ssh", SSH), ("luna-send", LUNA)):
            path = os.path.join(self.dir, name)
            with open(path, "w") as f:
                f.write(text)
            os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)

    def tearDown(self):
        self.tmp.cleanup()

    def run_it(self, *args, **env):
        env = dict(os.environ, PATH=self.dir + ":" + os.environ["PATH"], FAKE=self.dir, STATE="installed", REASON="",
                   OFFPIXEL_TV="tv", **env) if not env else dict(
            os.environ, PATH=self.dir + ":" + os.environ["PATH"], FAKE=self.dir, OFFPIXEL_TV="tv", **env)
        done = subprocess.run([sys.executable, SCRIPT, *args], cwd=self.dir, env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, timeout=30)
        return done.returncode, done.stdout.decode()

    def new(self):
        code, out = self.run_it("new", self.app, "--id", "com.example.mine", "--title", "Mine é")
        self.assertEqual(code, 0, out)

    def change(self, **keys):
        path = os.path.join(self.app, "appinfo.json")
        with open(path, encoding="utf-8") as f:
            info = json.load(f)
        info.update(keys)
        with open(path, "w", encoding="utf-8") as f:
            json.dump({k: v for k, v in info.items() if v is not None}, f)

    def test_the_template_is_ready_for_the_tv(self):
        self.new()
        info, wrong, look = tv_app.check(self.app)
        self.assertEqual((info["id"], info["title"], wrong, look), ("com.example.mine", "Mine é", [], []))

    def test_what_would_fail_is_named(self):
        self.new()
        for keys, word in (({"id": "Hello"}, "id"), ({"id": "com.webos.app.home"}, "somebody else"), ({"version": "1.0"}, "version"),
                           ({"icon": "../../x.png"}, "icon"), ({"icon": "logo.png"}, "80x80"), ({"main": "no.html"}, "main"),
                           ({"visible": False}, "visible")):
            with self.subTest(keys):
                self.change(**keys)
                self.assertTrue(any(word in w for w in tv_app.check(self.app)[1]), keys)
                self.change(id="com.example.mine", version="1.0.0", icon="icon.png", main="index.html", visible=True)

    def test_code_for_newer_browsers_is_noticed(self):
        self.new()
        for name, text, found in (("a.js", "x = a?.b", 1), ("a.js", "x = a ?? b", 1), ("a.js", "x = a ? .5 : 1", 0), ("a.css", "p{inset:0}", 1),
                                  ("a.css", "p{box-shadow: inset 0 0 1px}", 0),
                                  ("a.css", "p{display:flex;\n gap: 4px}", 1), ("a.css", "p{display:grid; gap: 4px}", 0)):
            with self.subTest(text):
                path = os.path.join(self.app, name)
                with open(path, "w") as f:
                    f.write(text)
                self.assertEqual(len(tv_app.check(self.app)[2]), found)
                os.remove(path)
        with open(os.path.join(self.app, "key.js"), "w") as f:
            f.write("k = 'sk-" + "a" * 30 + "'")
        self.assertTrue(any("secret" in w for w in tv_app.check(self.app)[1]))

    def test_the_package_holds_the_app_and_nothing_else(self):
        self.new()
        os.makedirs(os.path.join(self.app, "node_modules/x"))
        os.makedirs(os.path.join(self.app, "img"))
        for name in (".env", "node_modules/x/y.js", "img/a.txt"):
            with open(os.path.join(self.app, name), "w") as f:
                f.write("x")
        _, data = tv_app.pack(self.app)
        self.assertTrue(data.startswith(b"!<arch>\n"))
        at, members = 8, {}
        while at < len(data):
            head = data[at:at + 60].decode()
            size = int(head[48:58])
            members[head[:16].strip().rstrip("/")] = data[at + 60:at + 60 + size]
            at += 60 + size + size % 2
        self.assertEqual(list(members), ["debian-binary", "control.tar.gz", "data.tar.gz"])
        with tarfile.open(fileobj=io.BytesIO(members["data.tar.gz"])) as tar:
            names = tar.getnames()
        base = "./usr/palm/applications/com.example.mine/"
        self.assertIn(base + "img/a.txt", names)
        self.assertFalse([n for n in names if ".env" in n or "node_modules" in n])
        self.assertLess(names.index(base + "img"), names.index(base + "img/a.txt"))

    def test_install_start_and_look(self):
        self.new()
        code, out = self.run_it("install", self.app)
        self.assertEqual(code, 0, out)
        with open(os.path.join(self.dir, "commands")) as f:
            commands = f.read()
        self.assertIn('launch', commands)
        self.assertIn("com.example.mine", commands)
        self.assertEqual(self.run_it("shot", "a.jpg"), (0, "a.jpg\n"))
        code, out = self.run_it("list")
        self.assertTrue("com.example.a" in out and "netflix" not in out)

    def test_failures_are_told(self):
        self.new()
        code, out = self.run_it("install", self.app, STATE="install failed", REASON="FAILED_IPKG_INSTALL")
        self.assertTrue(code and "FAILED_IPKG_INSTALL" in out, out)
        code, out = self.run_it("start", "nowhere")
        self.assertTrue(code and "no such app" in out)
        for bad in ("com.webos.app.home", "x; reboot", "org.webosbrew.offpixel"):
            self.assertTrue(self.run_it("remove", bad)[0], bad)

    def test_the_skill_follows_the_format(self):
        with open(os.path.join(SKILL, "SKILL.md"), encoding="utf-8") as f:
            text = f.read()
        head = dict(line.split(": ", 1) for line in text.split("---\n")[1].splitlines())
        self.assertEqual(head["name"], os.path.basename(SKILL))
        self.assertTrue(0 < len(head["description"]) <= 1024 and len(head["compatibility"]) <= 500 and len(text.splitlines()) < 500)
        for folder in (".claude/skills/offpixel-app",):
            self.assertTrue(os.path.isfile(os.path.join(ROOT, folder, "SKILL.md")), folder)


if __name__ == "__main__":
    unittest.main()
