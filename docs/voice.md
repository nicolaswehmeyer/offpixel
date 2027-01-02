# Voice control

Hold the microphone button of the Magic Remote, speak, let go. The TV understands it by itself: no account, no server, and no LG.
It takes the place of LG's voice recognition by itself if the TV's menus are in one of its languages, as soon as the speech model (about 35 MB) has been
downloaded. Settings, General, **Voice Control** switches it off and brings LG's voice back.

## What it understands

English, German, French and Spanish, one at a time. There are no fixed sentences. "Louder", "turn it up a bit" and "it's too quiet" all
do the same.

| Say for example | What happens |
|---|---|
| Open YouTube. Close Netflix | Starts or closes an app. The name does not have to be exact |
| Play Stranger Things on Netflix. Search for jazz on YouTube | Opens the app with the search. Tried with YouTube and Netflix. Apple TV asks for the profile first; Prime Video and many others just open, and you search there yourself |
| Louder. It's too loud. Volume twenty. Mute | Volume |
| Pause. Resume. Fast forward. Rewind. Next episode. Go back | The same keys the remote has. What an app makes of them is up to the app |
| Switch to HDMI 2. Go home | Inputs and the home screen |
| Turn off the TV | Only as a complete sentence. If anything else is in it, nothing happens |

If LG's keyboard is open, what you say is written into the text field instead. Fields for passwords are left alone.

It is not an assistant. It knows a few hundred words and what they mean for a TV. Titles of films are written down as they sound, and
an English title in a German sentence can go wrong.

## Privacy

- The microphone is in the remote. The TV opens it when the button goes down and closes it when the button comes up, after 15 seconds at the
  latest. The sign on the screen comes first, a red microphone, then the microphone opens.
- Only the button can open it. The daemon reads it from the input device of the Magic Remote. Keys sent by phones or over the network arrive on
  another device, and there is no command, socket or web address for it. Somebody who has root on the TV could of course write a program that
  listens, as on any TV or computer.
- Neither sound nor text is stored or logged.
- The recogniser runs as `nobody`, and so does a program of your own (see below).
- The only connection is the download of the speech model, when voice control is switched on or its language changes.

## The parts

| Part | What it does |
|---|---|
| `crates/offpixeld/src/voice` | Reads the button, decodes the sound (mSBC), finds the command and carries it out. A process of its own, `offpixeld --voice`. If it ends unexpectedly, the daemon closes the microphone and starts it again |
| `crates/offpixel-voice` | Speech to text with [TinyASR](https://github.com/dkaraush/tinyasr), which is written in Rust as well |
| `crates/offpixel-ui/src/hud.rs` | The pill on the screen, a small window above the app in front. webOS knows it from the first restart after the installation on; until then LG's own messages take its place |
| `/var/lib/webosbrew/offpixel-voice` | The speech model, 37 to 40 MB, and the speech detector Silero VAD. Gone when you switch voice control off |

The model and the pill are ready from about half a minute after the home screen on, so nothing has to be pressed first. Should memory run
short, the model goes, and comes back with the next button.

LG's own voice service has to go, or both would answer. Switching voice control on also switches **LG Voice** off under Settings, Homebrew, LG
Services. LG's assistant, voice search inside apps and USB microphones stop working. It comes back when you switch voice control off, unless it was off before.

Measured on an OLED C1 (webOS 6.5.3, four Cortex-A55) with synthetic recordings and the home screen in front:

| | |
|---|---|
| Memory with the model loaded | 49 MB (German and French), 56 MB (English); 5 to 13 MB more while recognising |
| The pill, waiting out of sight | 22 MB |
| Loading the model | 1.1 s |
| German, 0.9 to 2.4 s of speech, two threads | 0.5 to 0.9 s |
| English, 0.6 to 2.3 s of speech, two threads | 0.3 to 0.8 s |

That processor has instructions for dot products, which make it a third faster, but its kernel does not say so. Therefore the package has two
builds, and the daemon tries which one runs. Recognition begins in the first pause while the button is still down, so part of that time passes
before you let go.

## A program of your own

What is no command can go to a program of yours, for example to control your home. Put it on the TV as
`/var/lib/webosbrew/offpixel/voice-handler`. It has to belong to root, and nobody else may be able to change it or the folders above it.

- It is started for each sentence, as `nobody` and with an empty environment. The language (`en`) is its only argument, the text
  comes on stdin.
- What it writes to stdout is shown on the screen, up to 4096 bytes. It has 45 seconds.
- Anything but exit code 0 is shown as "No answer".

With a `name` in `/var/lib/webosbrew/offpixel/voice.json`, everything that begins with this name goes to the program, commands too:

```json
{"on": true, "language": "auto", "name": "Jarvis"}
```

## Testing

`cargo test` checks the commands in all four languages and the decoder. The whole way from the sound of a remote to the command can be tried on
a computer, with recordings encoded like those of the remote:

```sh
ffmpeg -i clip.wav -ac 1 -ar 16000 -c:a sbc -msbc 1 -f sbc clips/clip.msbc
cargo build --release -p offpixel-voice
VOICE_ENGINE=$PWD/target/release/offpixel-voice VOICE_MODELS=<folder> VOICE_CLIPS=$PWD/clips VOICE_LANGUAGE=en \
    cargo test -p offpixeld recordings -- --ignored --nocapture
```

The models are in [TinyASR's repository](https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models); unpack them with `gunzip`.

## Findings worth keeping

- The remote sends its sound as HID reports of 124 bytes that begin with `fe`, with two mSBC frames in each. `/dev/hidraw*` only exists while the
  remote is awake. A feature report `f9 03` opens the microphone and `f9 04` closes it. We never send the one that keeps it open.
- TinyASR has been under Apache-2.0 since 29 December 2026, the models too. Older versions are GPL and cannot be used here.
- Apps declare in `appinfo.json`, as `inAppVoiceIntent`, how they want to be started with something LG's voice has heard. Filled in with the
  intent `SearchContent`, Netflix opens with the results. Prime Video declares it too and ignores it.
- Telling the recogniser the names of the installed apps makes the difference between "Yotio" and "YouTube". Telling it too firmly makes it hear
  YouTube everywhere.
- `luna-send` prints nothing over SSH unless its input is closed: `luna-send ... </dev/null`.
