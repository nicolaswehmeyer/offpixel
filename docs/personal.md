# Making it yours

All of this is optional.

## Cameras

Settings, Home Screen, Cameras, Add Camera. Enter the address of the camera's stream, usually
`rtsp://user:password@address/path`. The TV plays it directly. The address stays on the TV.

## Wallpapers

The Mac app copies videos and photos to the TV: choose **Wallpapers**.

- **Add Earth, Moon and Sun** fetches six calm 4K videos made from NASA footage, about 220 MB.
- **Add your own** takes photos (JPEG, PNG, HEIC) and videos (MP4 or MOV with H.264 or HEVC, up to 4K). A photo fills the
  screen and gives way to the next picture after two minutes. A video that ends the way it begins looks best, because it
  is repeated; it plays without sound.

200 MB always stay free for apps. The videos survive updates of Offpixel and go when you remove it. Without the app,
`offpixel-install` does the same: `wallpapers`, `add-pack`, `add-video`, `add-photo` and `remove-video`.

The six videos are "Earth, Moon and Sun", courtesy of NASA: the Earth filmed from the International Space Station
(Johnson Space Center), the Moon's Apennines by the [Scientific Visualization Studio](https://svs.gsfc.nasa.gov/4655),
and the corona by the [Solar Dynamics Observatory](https://svs.gsfc.nasa.gov/12034). NASA material is in the public domain.
NASA does not endorse this project.

### From a server

If you have many, put them on any web server in your network, together with a `catalog.json`, and enter its address under Settings, Home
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

## Widgets and layout

Settings, Home Screen, **Widgets** puts a clock, the date and the weather above the apps. The sky behind the clock shows sun,
clouds, fog, rain, snow or a thunderstorm, by day or by night. It is painted once when the weather changes, so it costs nothing
in between.

The weather comes from [Open-Meteo](https://open-meteo.com) (CC BY 4.0), without an account, every half hour while the home screen is in
front, and not at all while the widget is off. A TV does not know where it is. Under **Location** you can choose a city;
until you do, [GeoJS](https://www.geojs.io) looks up which one your internet address belongs to. That can be the next large city.

**Layout**, next to it, sets the size of the tiles, whether all apps show their names, and the dark glass behind the rows.

## Startup logo

Any PNG with a transparent or black background. Choose it in the Mac app with **Startup logo**, or send it with
`offpixel-install logo <ip> picture.png`. Settings, Home Screen, Startup Logo switches between it, Offpixel's and none.
Only use pictures you may use.

## Tiles

A tile shows the app's own logo on its own colour, so every app from LG's store gets one. To use a picture of yours, place it on the TV as
`assets/tiles/<app id>.png`, 500 x 280, in Offpixel's app folder. `<app id>-logo.png` of the same size, transparent, is
shown while the app opens.

## A control service of your own

The home screen gets everything over HTTP from `127.0.0.1:9123`. If you run something with the same interface as
`crates/offpixel-control`, for example to connect your home automation, create the file
`/var/lib/webosbrew/offpixel/external-service` and the built-in service stays off.
