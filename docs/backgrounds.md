# Your own photos and videos

Offpixel shows them behind your apps and as the screen saver. There are two ways to get them there.

| | On the TV | From a server |
|---|---|---|
| Good for | A handful | A whole collection |
| You need | The Offpixel app for Mac | A computer, Raspberry Pi or NAS that is on when the TV is |
| Space | What the TV has left | As much as the server has |

## On the TV

Open the Mac app and choose **Wallpapers**.

- **Add Earth, Moon and Sun** fetches six calm 4K videos made from NASA footage, about 220 MB.
- **Add your own** takes photos (JPEG, PNG, HEIC) and videos (MP4 or MOV with H.264 or HEVC, up to 4K).

200 MB always stay free for apps. The files survive updates of Offpixel and go when you remove it. Without the app,
`offpixel-install` does the same: `wallpapers`, `add-pack`, `add-video`, `add-photo` and `remove-video`.

## From a server

Put your files in a folder, share the folder with a small web server, and tell the TV its address.

### 1. Share a folder

**To try it out**, any computer with Python will do. Open a terminal in the folder with your pictures and run

```sh
python3 -m http.server 8080
```

It runs until you close the terminal. Photos work well this way. Many videos do not, above all those from a phone, because this
little server can only send a file from its beginning.

**For videos, and to keep it running** on a Raspberry Pi, a NAS or anything else with Docker, use [Caddy](https://caddyserver.com). Replace
`/path/to/pictures` with your folder:

```sh
docker run -d --name pictures --restart unless-stopped -p 8080:80 \
  -v /path/to/pictures:/srv:ro caddy caddy file-server --browse --root /srv
```

**If you have a web server already**, turn on its file list for the folder. In nginx that is `autoindex on;`, in Apache
`Options +Indexes`.

Then open `http://<address of the computer>:8080` in a browser. If you see a list of your files, the TV will find them too.

### 2. Tell the TV

Open Settings, Home Screen, **Your Own Server** and enter the address, for example `192.168.0.20:8080`. The page tells you
how many photos and videos it found, or what is wrong.

From then on they play in place of what is stored on the TV. Settings, Home Screen, **Selection** turns single ones off
and changes their order. When you add files, choose **Check Again**, or wait until the TV is turned on the next time.

Give the computer a fixed address in your router, or the TV will not find it again when the address changes.

### What it can show

- **Photos:** JPEG and PNG, up to 50 megapixels. A photo stays for two minutes. Upright ones stand in front of a blurred
  version of themselves.
- **Videos:** MP4, MOV, M4V and MKV with H.264 or HEVC, up to 4K. They play without sound. A video that ends the way it
  begins looks best.
- **Folders** inside your folder are read too, up to three levels deep and 1000 files altogether.
- **A smooth start for videos:** a photo with the same name, `coast.jpg` beside `coast.mp4`, is shown until the video runs. Best is
  its first frame. Without one the video fades in from black.

HEIC photos from an iPhone have to be converted to JPEG first.

### If your server shows no file list

Home Assistant, for example, delivers what is in its `www` folder, but shows no list. Then add a text file with one name
per line, and give the TV the address of that file, such as `homeassistant.local:8123/local/pictures/list.txt`:

```
beach.jpg
coast.mp4
winter/first-snow.jpg
```

### Names, categories and stills of your own

For full control, put a `catalog.json` beside the files and enter its address.

```json
{
  "items": [
    {
      "id": "coast",
      "name": "Coast in the morning",
      "category": "Landscape",
      "file": "coast.mp4",
      "poster": "coast.jpg"
    }
  ]
}
```

`file` and `poster` are relative to the catalogue. Leave out `file` for a photo. The poster of a video should be its first
frame, 1920 x 1080.

### If it does not work

| The TV says | What helps |
|---|---|
| Server Not Reachable | Is the computer on, and does its firewall let others in? Does the address open in the browser of your phone, in the same Wi-Fi? |
| Folder Not Found | Check the part after the address. Capital letters count. |
| No Photos or Videos | The browser has to show a list of files, not a web page. |
| Password Required | Offpixel can only open folders without a password. |
| https Not Supported | Use the address with `http://`. |

If a video is skipped, the server cannot send parts of a file (Python's cannot, Caddy, nginx and Apache can), or the TV cannot decode
its format. To find out which, play it from a USB stick with LG's own player.

### Before you share a folder

Everybody in your network can open it, without a password. Only put pictures there that everyone at home may see, and do
not forward the port to the internet. Only use pictures and videos you have the right to use.

## The NASA videos

"Earth, Moon and Sun", courtesy of NASA: the Earth filmed from the International Space Station (Johnson Space Center), the Moon's
Apennines by the [Scientific Visualization Studio](https://svs.gsfc.nasa.gov/4655), and the corona by the
[Solar Dynamics Observatory](https://svs.gsfc.nasa.gov/12034). NASA material is in the public domain. NASA does not
endorse this project.
