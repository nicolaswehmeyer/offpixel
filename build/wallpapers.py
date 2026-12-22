#!/usr/bin/env python3
"""Makes the video wallpapers "Earth, Moon and Sun" from NASA footage, which is in the public domain.

Most shots from the space station last only ten seconds. They are slowed down, with the frames in between
computed from the motion, so that they become calm enough for a background.

usage: wallpapers.py <download-dir> <out-dir> [id ...]        (needs PyAV and Pillow; takes about half an hour)

The download directory needs these files:
  UltraHighDefinition4KViewofPlanetEarth.webm, JeffsEarth4K.webm   from Wikimedia Commons, "Ultra High Definition
      (4K) View of Planet Earth" and "Jeff's Earth - 4K", both NASA Johnson Space Center
  moon.mp4   apennines_2160p30.mp4 from https://svs.gsfc.nasa.gov/4655, NASA's Scientific Visualization Studio
The sun is read from https://svs.gsfc.nasa.gov/12034 directly, because the whole file has 9 GB.
"""
import json, os, sys
from fractions import Fraction
import av
from av.filter import Graph

SVS = "https://assets.science.nasa.gov/content/dam/science/cds/svs/"
EARTH, LIGHT = "Earth", "Moon and Sun"
# id, name, category, file, seconds from and to, slow-down, crop (w:h:x:y) or None
SHOTS = [
    ("blue-planet", "Blue Planet", EARTH, "UltraHighDefinition4KViewofPlanetEarth.webm", 11.0, 67.0, 1, "3408:1916:216:122"),
    ("red-sea", "Nile and Red Sea", EARTH, "JeffsEarth4K.webm", 251.0, 261.5, 4, "3408:1916:216:122"),
    ("namib", "Namib Desert", EARTH, "JeffsEarth4K.webm", 132.3, 139.3, 4, "3408:1916:216:122"),
    ("orbital-sunset", "Orbital Sunset", EARTH, "JeffsEarth4K.webm", 154.5, 163.5, 4, "3408:1916:216:122"),
    ("lunar-sunrise", "Lunar Sunrise", LIGHT, "moon.mp4", 3.0, 29.5, 2, None),
    ("solar-corona", "Solar Corona", LIGHT, SVS + "a010000/a012000/a012034/SDO_UHD_30mins_YouTube.mp4", 140.0, 180.0, 1, None),
]
W, H, FPS = 3840, 2160, "30000/1001"


def frames(source, start, end, slow, crop):
    """The shot, slowed down, in 4K at a steady rate."""
    c = av.open(source)
    s = c.streams.video[0]
    s.thread_type = "AUTO"
    c.seek(int(start * 1e6))
    graph = Graph()
    chain = [graph.add_buffer(template=s, time_base=s.time_base)]
    if crop:
        chain.append(graph.add("crop", crop))
    chain.append(graph.add("setpts", f"{slow}*(PTS-STARTPTS)"))
    if slow > 1:
        chain.append(graph.add("minterpolate", f"fps={FPS}:mi_mode=mci:mc_mode=aobmc:me_mode=bidir:me=epzs"))
    else:
        chain.append(graph.add("fps", FPS))
    chain.append(graph.add("scale", f"{W}:{H}:flags=lanczos"))
    chain.append(graph.add("format", "yuv420p10le"))
    chain.append(graph.add("buffersink"))
    for a, b in zip(chain, chain[1:]):
        a.link_to(b)
    graph.configure()
    for frame in c.decode(s):
        if frame.time < start:
            continue
        if frame.time > end:
            break
        graph.push(frame)
        while True:
            try:
                yield graph.pull()
            except (av.error.BlockingIOError, av.error.EOFError):
                break
    c.close()


def make(shot, src, out):
    name, title, category, file, start, end, slow, crop = shot
    path = os.path.join(out, name + ".mp4")
    source = file if "://" in file else os.path.join(src, file)
    o = av.open(path + ".part", "w", format="mp4", options={"movflags": "+faststart"})
    v = o.add_stream("libx265", rate=Fraction(FPS))
    v.width, v.height, v.pix_fmt = W, H, "yuv420p10le"
    v.codec_context.codec_tag = "hvc1"
    # Clouds and the noise of the corona would take 30 Mbit/s; the cap keeps the pack at a reasonable size.
    v.options = {"crf": "21", "preset": "slow", "x265-params":
                 "log-level=error:aq-mode=3:keyint=90:vbv-maxrate=9000:vbv-bufsize=18000"}
    for i, frame in enumerate(frames(source, start, end, slow, crop)):
        if i == 0:
            still = frame.to_image()
        frame.pts = i
        frame.time_base = 1 / Fraction(FPS)
        frame.pict_type = 0
        for packet in v.encode(frame):
            o.mux(packet)
    for packet in v.encode():
        o.mux(packet)
    o.close()
    os.rename(path + ".part", path)
    still.resize((1920, 1080)).save(os.path.join(out, name + ".jpg"), quality=88)
    still.resize((570, 320)).save(os.path.join(out, name + "-thumb.jpg"), quality=85)
    print(f"{name}: {i + 1} frames, {os.path.getsize(path) / 1e6:.0f} MB", flush=True)


if __name__ == "__main__":
    src, out, only = sys.argv[1], sys.argv[2], sys.argv[3:]
    os.makedirs(out, exist_ok=True)
    for shot in SHOTS:
        if not only or shot[0] in only:
            make(shot, src, out)
    items = [{"id": s[0], "name": s[1], "category": s[2], "file": s[0] + ".mp4", "poster": s[0] + ".jpg"} for s in SHOTS]
    with open(os.path.join(out, "catalog.json"), "w") as f:
        json.dump({"credit": "NASA", "items": items}, f, indent=1)
