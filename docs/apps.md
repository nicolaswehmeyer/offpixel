# Your own apps

Offpixel shows every app that is installed on the TV, yours too. You can write one yourself or have a coding agent do it. It gets a tile on the home
screen, starts like any other app, and answers to its name when you use [voice control](voice.md).

This guide is new. Apps have been installed this way on an OLED C1, but the script and the template here have so far only been tried without a TV. If a step
fails, please [open an issue](https://github.com/nicolaswehmeyer/offpixel/issues/new/choose).

## With a coding agent

Open your agent (Claude Code, Codex, Cursor and others) in an empty folder on a computer in the same network as the TV, and paste this. Replace the
two lines at the end.

```text
Build an app for my LG TV, which runs the home screen Offpixel, and put it on the TV.

1. Run `git clone --depth 1 https://github.com/nicolaswehmeyer/offpixel offpixel-src` and read
   offpixel-src/.agents/skills/offpixel-app/SKILL.md completely. It explains how apps get onto the TV, which picture
   sizes are needed, and what the TV's old browser cannot do. Follow it.
2. Tell me in a few sentences which of the ways described there fits my app, and ask me what you cannot find out yourself.
3. Start from the template, build the app, install it with the script of the skill, take a picture of the TV's screen and
   look at it. Improve it until it is good. Do not change anything else on the TV.
4. At the end tell me how to start it, how to update it and how to remove it.

Address of my TV: <Offpixel shows it under Settings, Network>
What I want: <for example: a dashboard with the next departures of my tram stop>
```

If you have installed Offpixel with the Mac app, the key for the TV is already on that Mac. On another computer, set `OFFPIXEL_KEY` to a key that
may log in to the TV.

## By hand

```sh
git clone --depth 1 https://github.com/nicolaswehmeyer/offpixel && cd offpixel
alias tv-app=$PWD/.agents/skills/offpixel-app/scripts/tv-app.py
export OFFPIXEL_TV=<address of the TV>

tv-app new ~/my-app --id com.example.myapp --title "My App"
tv-app install ~/my-app
tv-app shot tv.jpg
```

That is a working app with a focus, the keys of the remote and a tile. The files are plain HTML, CSS and JavaScript.

## Which way fits

| You want | Take |
|---|---|
| A dashboard, a remote for your home, a chat with an AI, a small game | A web app, as above |
| 3D games, or a program that runs on your computer already | [Remote Screen](remote-screen.md): the computer draws, the TV shows it and passes the remote on |
| To see a camera | No app. Settings, Home Screen, Cameras |
| The TV to answer what you ask it | A [program for voice control](voice.md#a-program-of-your-own) |
| Something as fast and small as Offpixel itself | A native app. `crates/offpixel-ui` is one |

## Pictures

| Key in `appinfo.json` | Size |
|---|---|
| `icon` | 80 x 80 PNG, required |
| `largeIcon` | 130 x 130 PNG |
| `extraLargeIcon` | the logo alone on a transparent ground, itself 280 wide or 140 high. This is what you see on the home screen |
| `iconColor` | colour of the tile, such as `#1f3a5f` |

Or draw the whole tile: 500 x 280 PNG. [More about pictures](../.agents/skills/offpixel-app/references/icons.md),
[about the platform](../.agents/skills/offpixel-app/references/platform.md).

## Keep in mind

- Everybody who gets the files of an app can read what is in them. Keys for AI services belong on a computer at home, which the app then asks.
- Apps you install this way are not checked by anybody. Only install what you or your agent have written, or what you trust.
- Your apps stay when Offpixel is updated or removed.
