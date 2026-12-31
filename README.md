<p align="center"><img src="assets/icon.png" width="112" alt="MicRouting icon"></p>
<h1 align="center">MicRouting</h1>
<p align="center">Your mic, your apps and your sounds, mixed into one virtual mic with wires you can see.<br>
A free soundboard, real-time voice changer, noise removal and audio mixer for Discord, games and streams on Windows. <b>About 8 MB of RAM</b> while it works in the background.</p>

<p align="center"><a href="https://kamikazi951.github.io/MicRouting/"><img src="docs/film.webp" width="100%" alt="A 38-second film: background noise switched off, a mic, music and sounds wired to Discord, a private talk with Claude Code, 12 languages, voice effects, the soundboard and the mute key"></a></p>

<p align="center">
<a href="https://github.com/Kamikazi951/MicRouting/releases/latest/download/MicRouting-Setup.exe"><img src="docs/download.svg" height="56" alt="Download for Windows"></a>
<a href="https://kamikazi951.github.io/MicRouting/"><img src="docs/watch.svg" height="56" alt="Watch with sound"></a>
<a href="https://github.com/Kamikazi951/MicRouting/releases/latest/download/MicRouting.streamDeckPlugin"><img src="docs/plugin.svg" height="56" alt="Stream Deck plugin"></a>
</p>

<p align="center">The first button downloads the newest installer directly. New here? <a href="#install">Four steps to set it up</a>.</p>

> **Early version.** Tested on one Windows 11 PC so far.

## Who it is for

- **Gamers.** Your team hears you, not your keyboard. Mute, play a sound or change your voice with a key, without leaving the game.
- **Streamers.** OBS gets one mic with your clean voice, your soundboard and your music, each with its own volume. Music can go down by itself while you talk, a soft beep tells you when you talk while muted, and a small plugin puts mute, sounds, voices and presets on your Stream Deck. [How to set it up in OBS](#streaming-with-obs)
- **Discord friends.** Play music through your mic on Discord, from Spotify, a browser or any player, without a bot. You set how loud it is for them.
- **People who talk to an AI.** Dictate to Claude Code, Codex or ChatGPT during a call, and your friends do not hear that part.
- **Calls and recordings.** A clear voice on WhatsApp, Zoom and Teams, and a recorder that keeps your friends, your mic or one app.

If you know Voicemeeter or Voicemod: MicRouting does the part of both that most people need, in one small open-source app. Voicemeeter has more inputs and outputs, and Voicemod has many more voices.

## What it does

- **Routing.** Drag a wire from your mic or any app to the virtual mic. Click that wire to switch it off. Moving arrows show where sound passes.
- **One card, one job.** A program that plays, such as Spotify or a game, has one wire out, to your friends. A program that hears you, such as Discord, WhatsApp or ChatGPT, has one wire in. The wires go around the cards, so you see where each sound really comes from.
- **Talk in private.** Click *Talk in private* and choose Claude Code, Codex, ChatGPT or WhatsApp. While it listens to you, your friends on Discord do not hear you; when it stops, they hear you again. The switch *Friends hear me too* on its card gives it what your friends hear instead. If you added the program another way, check that this switch is off. MicRouting sets the right mic when the program follows the Windows default.
- **Silence with one click.** Switch off *It hears me* on Discord's card and the virtual mic goes silent for every program that uses it, until you switch it on again.
- **Presets.** Save your wires, volumes and voice as a button with an icon, then switch with one click. Your mic keeps running while you switch.
- **Noise removal.** [DeepFilterNet3](https://github.com/Rikorose/DeepFilterNet) removes keyboard, fan and the sound of touching the mic, also while you talk. More filters for breath, rumble and room echo. Everything runs on your PC.
- **Tone.** One click for a radio host, warm, clear or bright voice, or your own bass, body, clarity, air and warmth. A drawing shows what each choice does. **Auto volume** works like an auto limiter that also goes up: it raises you when you are quiet, holds you back when you shout, and shows by how much. In a test with a tone, a sudden jump of 20 dB came out only about 4 dB louder.
- **Real-time voice changer.** Deep, Monster, High, Chipmunk, Robot, Alien, Radio, Echo.
- **Soundboard for Discord, games and streams.** Point it at a folder; every MP3, WAV, FLAC, M4A (AAC) or OGG (Vorbis) file becomes a button.
- **Hotkeys.** One key to mute, record, switch a preset, change your voice or play a sound. They work while another program is in front, also in most games.
- **Tells you when you talk while muted** in MicRouting, with a soft beep in your headphones. Your friends do not hear it.
- **Save the last 30 seconds.** Something funny just happened? Press a key and it becomes a file. Off until you switch it on in **Recorder**.
- **Music makes room for your voice.** Choose *Lower it while I talk* in the menu of an app or the soundboard, and friends hear it more quietly while you speak.
- **A first check** with four lines that turn green: the virtual mic, your voice, your PC's sound, and Discord.
- **Before and after video.** Talk for five seconds, click *Save as a video*, and you get a 10-second clip of your voice without and with MicRouting, ready to post.
- **Stream Deck and OpenDeck.** One small plugin for both, with buttons that show when you are muted. [How to add it](#buttons-on-a-stream-deck-or-opendeck)
- **OBS.** Nothing to install. [How to set it up](#streaming-with-obs)
- **Recorder.** Record your friends, your mic or a single app. Choose who is in the file, the folder and the quality.
- **Hear yourself** live, or record five seconds and compare before and after. Only you hear it.
- **Updates with one click.** When it starts and then every six hours, it asks GitHub for a newer version and shows an **Update** button. The download is checked, installed, and MicRouting opens again.
- **Twelve languages:** English, العربية (the whole window reads from right to left), Français, Español, Português, Deutsch, Italiano, Türkçe, Русский, 中文, 日本語, 한국어. It follows Windows, and you can change it in **Settings**.
- **Stays out of the way.** Close the window and it keeps working beside the clock. It can start with Windows.

**Save as a video** makes a clip like this one, with the sound:

![A video frame: loud bars before, silence between the words after](docs/screens/8-video.png)

The window in the film is a drawing of the real one. The pictures use a test signal and sample names.

## It watches the small things

- **One button mutes your mic** in every program that uses the virtual mic, and in recordings. Discord's own mute stops only Discord. A program you talk to in private uses your real mic, so this mute does not reach it.
- **It tells you when a voice app still uses your real mic**, where filters, effects and that mute cannot reach.
- **Testing your voice is private.** While you listen to yourself or record a test, nothing goes to the virtual mic.
- **It tells you when your mic is gone.** Voice apps cannot notice that the virtual mic went silent; MicRouting can.
- **It warns you when Windows sends all your PC's sound to your friends**, which often happens right after installing VB-CABLE, and lets you choose your headphones again right there.
- **A browser wired to your friends is switched off at the next start**, so a private tab is never shared by surprise.
- **Your real mic comes back** as the Windows default when you quit MicRouting or shut down the PC.
- **The recorder says who is in the file** and who is not.

## How light is it?

Measured on 31 December 2026 with version 0.6.0, after about 20 hours of running, on a Ryzen 9 5950X (32 threads), Windows 11. The open window was measured on 26 December 2026 with version 0.1.0 and not again since.

| State | RAM | CPU |
|---|---|---|
| In the background, no window | **about 8 MB** | 0.3 % of the PC |
| Window open | **about 100 MB** | 0.1–0.3 % of the PC |

RAM is what Task Manager shows (private working set). CPU is about 3 to 10 % of one core; on a PC with fewer cores its share of the whole PC is larger. Most of the memory of the open window belongs to the graphics driver. After the window closes, Windows takes back what is no longer used; the program still has about 100 MB reserved, which does not sit in your RAM.

**Compare it yourself.** Numbers from different PCs cannot be compared fairly, so this page does not claim to be "X times lighter" than another program. Open MicRouting and the program you use now, then run this in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File docs\measure.ps1 MicRouting,Discord
```

It adds up every process whose name starts with what you typed.

## How much noise does it remove?

Measured on files: a computer voice mixed with made-up noises, default filters. The numbers show how loud the noise still is while nobody talks; every 10 dB less sounds about half as loud.

| Noise | Before the filter | Version 0.1.0 | Version 0.2.0 |
|---|---|---|---|
| Keyboard | −33 dB | −36 dB | **−96 dB** |
| Rubbing the mic | −32 dB | −67 dB | **−99 dB** |
| Dull bumps | −33 dB | −33 dB | **−82 dB** |
| Hard knocks on the mic | −32 dB | −35 dB | **−45 dB** |

Hard knocks are lowered, not gone. Your voice reaches your friends about 20 ms later than with 0.1.0. A real room can give other numbers.

## Buttons on a Stream Deck or OpenDeck

One plugin works in both programs. It is a separate small file, so MicRouting stays light if you have no deck.

1. Download [`MicRouting.streamDeckPlugin`](https://github.com/Kamikazi951/MicRouting/releases/latest/download/MicRouting.streamDeckPlugin).
2. **Stream Deck**: open the file. **OpenDeck**: go to *Plugins*, then *Install from file*, and choose it.
3. Drag a MicRouting button onto a key: *Mute my mic*, *Record*, *Save last 30 s*, *Preset*, *Voice effect*, *Play a sound* or *Stop sounds*. For a preset, voice or sound, choose its name below.

A preset key shows the icon you gave that preset in MicRouting, and follows you when you change it. The preset you are using is lit. To use a picture of your own on a key, tick *Keep my own picture* below its name.

The mute key turns red while you are muted, and green with a lock while you talk in private. "Real mic" on it, in yellow, means a voice app still listens to your real mic, where this mute cannot reach. "Off" means MicRouting is not running.

The plugin needs MicRouting 0.5.0 or newer on Windows (0.6.0 for *Save last 30 s*, 0.7.0 for the lit preset and the green key). It has not been tested on a real Stream Deck yet.

**Without the plugin**, any program that can run a command works too. **Settings** copies the command for you:

| Command | What it does |
|---|---|
| `MicRouting.exe --mute` | Mic off, press again for on |
| `MicRouting.exe --preset Gaming` | Uses that preset |
| `MicRouting.exe --voice Robot` | That voice, press again for normal |
| `MicRouting.exe --sound Applause` | Plays a sound from your soundboard |
| `MicRouting.exe --stop-sounds` | Stops every sound |
| `MicRouting.exe --record` | Starts or stops the recorder |
| `MicRouting.exe --save-last` | Saves the last 30 seconds, if you switched that on in Recorder |

MicRouting must be running. The command asks the running copy and ends at once.

## Streaming with OBS

OBS needs no plugin. It sees the virtual mic like any other mic.

1. In OBS, open *Settings → Audio*. Set *Mic/Auxiliary Audio* to the virtual mic (*CABLE Output*) and the other mics to *Disabled*.
2. Remove OBS's own *Noise Suppression* filter from that mic. MicRouting already did the work, and a second filter cuts music and sounds.
3. If you wired music or an app to the virtual mic, your viewers would hear it twice: once from the mic and once from *Desktop Audio*. Set *Desktop Audio* to *Disabled* and add your game with *Application Audio Capture* instead.

The virtual mic is one source in OBS. If you want music on its own track, wire only your voice to it and add the music in OBS. MicRouting's beeps play in your headphones, so viewers hear them if *Desktop Audio* captures those headphones.

## Install

1. **Install [VB-CABLE](https://vb-audio.com/Cable/)**, the free virtual mic by VB-Audio, and restart the PC. MicRouting needs it and does not include it.
2. [Download MicRouting](https://github.com/Kamikazi951/MicRouting/releases/latest/download/MicRouting-Setup.exe) and open the file. It installs for your user only and never asks for administrator rights.
3. Your browser may hold the file back first: in Edge, click the three dots beside it, then *Keep*. Windows may say **"Windows protected your PC"**, because the installer has no paid signature yet. If you downloaded it from this page, choose *More info*, then *Run anyway*. You can check the file against `SHA256SUMS.txt` with `Get-FileHash`.
4. Open MicRouting. The first time, **Get ready** shows what is still missing and helps you fix it. You can open it again with **Check my setup** in **Settings**.

![Get ready: four checks, three green and one still red](docs/screens/9-get-ready.png)

In Discord, set *Noise Suppression* to *None*, or it will cut your music and sounds.

Works on 64-bit Windows 11. Windows 10 (2004 or newer) should work but has not been tested.

## Privacy

- No account, no ads, no tracking. MicRouting goes online for one thing: when it starts and then every six hours (every five minutes while GitHub does not answer) it asks for the newest version number, and it downloads an update when you click **Update**. GitHub sees your IP address, as with any web page. You can switch this off in **Settings**. The buttons that open a web page use your browser.
- Your voice stays in memory. It is written to disk only when you press **Record**, **Save the last 30 seconds** or **Save as a video**. If you switch on *Keep the last 30 seconds*, that sound, your friends' voices included, also waits in memory only and is overwritten all the time. The video stays on your PC; MicRouting never uploads it.
- For hotkeys, Windows tells MicRouting only about the keys you chose. It does not read what you type.
- Tell people before you record them. In many places the law asks for it.

## Good to know

- An app's sound is copied, not moved: you keep hearing it as before.
- Known voice apps, such as Discord, Zoom and Teams, can go to the recorder but never to the virtual mic, so friends never hear themselves.
- Some protected programs do not let Windows share their sound.
- A program that was closed when you quit or uninstalled MicRouting may keep the virtual mic. Before you uninstall, open it and remove its card, or reset it in Windows: Settings, Sound, Volume mixer.
- Settings are in `%APPDATA%\MicRouting`. Uninstalling leaves them and your recordings in place.

## Build it from source

You need [Rust](https://rustup.rs) and the Visual Studio Build Tools with the C++ workload.

```powershell
cargo test
cargo build --release
```

The installer is made by [GitHub Actions](.github/workflows/release.yml) from a version tag, on a clean machine: change `version` in `Cargo.toml`, then push a tag such as `v0.3.0`.

| File | Job |
|---|---|
| `src/engine.rs` | Captures the mic and apps, mixes, and plays into the virtual cable |
| `src/dsp.rs`, `src/fx.rs` | Voice filters and effects |
| `src/queue.rs` | Keeps devices with different clocks in step |
| `src/soundboard.rs`, `src/recorder.rs` | Sound files in, recordings out |
| `src/apps.rs` | Finds the programs that make sound |
| `src/video.rs` | Makes the before and after video |
| `src/update.rs` | Finds and installs a newer version |
| `src/command.rs` | The commands for Stream Deck and OpenDeck |
| `src/tray.rs`, `src/default_mic.rs` | The icon beside the clock, hotkeys, starting with Windows, the default mic |
| `src/ui.rs`, `src/ui/` | The window |
| `deck/` | The Stream Deck and OpenDeck plugin, a separate program |

## Licence

MicRouting is under the [MIT licence](LICENSE). Its libraries are listed in [THIRD-PARTY.md](THIRD-PARTY.md), with their full licence texts in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). VB-CABLE is a separate product by [VB-Audio](https://vb-audio.com/Cable/), which is donationware. MicRouting is not connected to VB-Audio, Voicemod, Discord or any other company named here.
