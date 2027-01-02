# Pictures of an app

## What webOS wants

| Key in `appinfo.json` | Size | |
|---|---|---|
| `icon` | 80 x 80 PNG | required |
| `largeIcon` | 130 x 130 PNG | |
| `extraLargeIcon` | not in LG's documentation, but apps from LG's store have it, usually 192 x 192 | Offpixel prefers it |
| `splashBackground` | 1920 x 1080 PNG | shown by webOS while the app loads. Offpixel asks webOS to leave it out and keeps the tile on the screen instead |
| `iconColor` | `#rrggbb` | colour behind the icon |

Paths are relative to `appinfo.json` and have to stay inside the app's folder. `icon` and `largeIcon` may have a ground of their own.

The tile does not show the `title`. From the second row on it stands below the tile with the focus. So the logo has to say which app it is.

## What Offpixel makes of them

For each app Offpixel takes the first of `extraLargeIcon`, `largeIcon` and `icon` that is a PNG or JPEG of at most 2 MB. Then it

1. cuts away the empty margin,
2. makes the logo as large as 56 % of the width and 50 % of the height of the tile allow, but never larger than the original,
3. puts it in the middle of a ground in `iconColor`. If the corner of the picture is opaque, the ground takes the colour of that corner,
4. adds a little light from above.

| | Pixels |
|---|---|
| Tile with six in a row, the default | 260 x 146, and 318 x 179 with the focus |
| Tile with five in a row | 320 x 180, and 392 x 221 with the focus |
| The tile that opens into the app | 500 x 280 |
| Largest a logo gets there | 280 x 140 |

So the best picture is **the logo alone on a transparent ground, itself at least 280 pixels wide or 140 high**. Empty margin does not count. The
192 x 192 of most store apps is less than that and looks a little soft while the app opens. A wide logo fills more of the tile
than a square one. An icon with its own square background looks like a stamp on the tile; if you only have that, set `iconColor` to the same
colour.

White logo on a strong colour, or a coloured logo on black or white, can be seen best from a distance.

## A tile of your own design

If the logo in the middle is not enough, draw the whole tile:

| File | Size | |
|---|---|---|
| tile | 500 x 280 PNG | everything, without rounded corners; Offpixel cuts them |
| logo | 500 x 280 PNG, transparent | the logo alone in the same place, shown while the app opens |

```sh
scripts/tv-app.py tile com.example.myapp tile.png logo.png
```

The pictures stay on the TV when Offpixel is updated.
