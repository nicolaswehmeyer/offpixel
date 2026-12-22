# Making it yours

All of this is optional.

## Cameras

Settings, Home Screen, Cameras, Add Camera. Enter the address of the camera's stream, usually
`rtsp://user:password@address/path`. The TV plays it directly. The address stays on the TV.

## Videos behind the apps

Put videos on any web server in your network, together with a `catalog.json`, and enter its address under Settings, Home
Screen, Video Source. It has to start with `http://`.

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

`file` and `poster` are relative to the catalogue. Videos may be 4K HEVC; the TV decodes them in hardware. The poster
has to be the first frame of the video, 1920 x 1080: it bridges the moment until the video runs.

## Startup logo

Any PNG with a transparent or black background. Choose it in the Mac app with **Startup logo**, or send it with
`oxo-install logo <ip> picture.png`. Settings, Home Screen, Startup Logo switches between it, Oxolight's and none.
Only use pictures you may use.

## Tiles

A tile shows the app's own icon on its own colour. To use a picture of yours, place it on the TV as
`assets/tiles/<app id>.png`, 500 x 280, in Oxolight's app folder. `<app id>-logo.png` of the same size, transparent, is
shown while the app opens.

## A control service of your own

The home screen gets everything over HTTP from `127.0.0.1:9123`. If you run something with the same interface as
`crates/oxo-tvd`, for example to connect your home automation, create the file
`/var/lib/webosbrew/oxolight/external-service` and the built-in service stays off.
