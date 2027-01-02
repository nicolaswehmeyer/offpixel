# Making it yours

All of this is optional.

## Cameras

Settings, Home Screen, Cameras, Add Camera. Enter the address of the camera's stream, usually
`rtsp://user:password@address/path`. The TV plays it directly. The address stays on the TV.

## Wallpapers

Your own photos and videos, stored on the TV or on a computer in your network: see [backgrounds.md](backgrounds.md).

## Widgets and layout

Settings, Home Screen, **Widgets** puts a clock, the date and the weather above the apps. They stand right on the
picture, without a box of their own.

The weather comes from [Open-Meteo](https://open-meteo.com) (CC BY 4.0), without an account, every half hour while the home screen is in
front, and not at all while the widget is off. A TV does not know where it is. Under **Location** you can choose a city;
until you do, [GeoJS](https://www.geojs.io) looks up which one your internet address belongs to. That can be the next large city.

**Layout**, next to it, sets the size of the tiles, whether all apps show their names, where they stand, and the
glass behind the first row, frosted or clear.

## Startup logo

Any PNG with a transparent or black background. Choose it in the Mac app with **Startup logo**, or send it with
`offpixel-install logo <ip> picture.png`. Settings, Home Screen, Startup Logo switches between it, Offpixel's and none.
Only use pictures you may use.

## Tiles

A tile shows the app's own logo on its own colour, so every app from LG's store gets one. To use a picture of yours, place it on the TV as
`assets/tiles/<app id>.png`, 500 x 280, in Offpixel's app folder. `<app id>-logo.png` of the same size, transparent, is
shown while the app opens.

## Voice commands of your own

What [voice control](voice.md) does not know can go to a program of yours: see [there](voice.md#a-program-of-your-own).

## A control service of your own

The home screen gets everything over HTTP from `127.0.0.1:9123`. If you run something with the same interface as
`crates/offpixel-control`, for example to connect your home automation, create the file
`/var/lib/webosbrew/offpixel/external-service` and the built-in service stays off.
