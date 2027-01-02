<p align="center"><img src="docs/logo.png" width="96" alt=""></p>
<h1 align="center">Echo</h1>
<p align="center">Private, offline voice typing for Windows.<br>Hold a key, talk, let go. Your words appear at the cursor, in any app.</p>

![Echo's setup: hold a key, talk, and the text appears](docs/welcome.png)

Echo runs speech recognition entirely on your PC. No account, no cloud, no subscription: nothing you say leaves your
computer.

## Demo

[![Echo typing a message, then getting two names and a time wrong](docs/demo.gif)](https://github.com/sohaibakh/Echo/raw/main/docs/demo.mp4)

**[Download the full demo with sound](https://github.com/sohaibakh/Echo/raw/main/docs/demo.mp4)** (MP4, 1:46, 8 MB).

Echo isn't 100% accurate: names, numbers and unusual words can come out wrong, as the demo shows, so read the text over
before you send it. The dictated text in the video is Echo's real output; the app windows around it are recreated, and the
voices are computer generated.

## Features

- **Works in every app.** The text is pasted wherever your cursor is.
- **Two ways to talk.** Hold the hotkey while you speak, or press it twice to go hands-free and once more to finish. Esc
  discards the recording.
- **Any hotkey, any microphone.** Key combinations, modifiers alone (Ctrl+Win), or a side button on your mouse.
- **Six languages, and Roman Urdu.** English, Urdu, Hindi, Marathi, Russian and Ukrainian. Roman Urdu writes what you say
  in Latin letters ("aap kaise hain"): it is recognized with the Hindi model, so spellings won't always be yours.
- **Switch without opening it.** A second hotkey goes round the languages you pick and shows the one you are on.
- **Starts with Windows, if you like.** It then waits in the tray. Off until you turn it on.
- **Nothing gets lost.** If no text box was open, your words are in the History, which deletes them after the time you
  choose.
- **One small app.** A single exe with the speech models inside, written in Rust. It waits in the tray.

| Home | History |
|---|---|
| ![Settings for hotkey, language and microphone](docs/home.png) | ![Saved texts and when they are deleted](docs/history.png) |

## Download

**[Download Echo.exe](https://github.com/sohaibakh/Echo/releases/latest/download/Echo.exe)** (70 MB), open it, and follow
the setup. There is nothing to install. It needs 64-bit Windows 11, or Windows 10 with the
[WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

The exe isn't signed, so Windows may warn about an unknown publisher: choose "More info", then "Run anyway". The
[release page](https://github.com/sohaibakh/Echo/releases/latest) has its checksum.

## Build and run

You need [Rust](https://rustup.rs), and the Visual Studio C++ build tools with the Windows SDK.

```powershell
git clone https://github.com/sohaibakh/Echo.git
cd Echo
cargo build --release
.\target\release\echo.exe
```

The first start walks you through the setup. Closing the window leaves Echo in the tray; click its icon to get the window
back, or right-click it to quit.

To make a copy for other people, run `powershell -ExecutionPolicy Bypass -File share.ps1`. It builds `dist\Echo.exe`
without the folder names of your PC, which Rust otherwise puts in the exe.

## Privacy

- Audio is processed in memory and never written to disk or sent anywhere.
- Dictated texts are kept in `%APPDATA%\Echo\history.json` for an hour, a day, a week (the default), a month, or until you
  delete them. You can also turn saving off. The file is not encrypted.
- Settings are in `%APPDATA%\Echo\config.json`.
- Echo watches the keyboard only to notice its hotkey. It doesn't record what you type.

## Good to know

- Choose the language before you speak; it isn't detected.
- The dictated text stays on the clipboard, replacing what was there.
- One dictation can last up to 10 minutes.
- Windows hides the keyboard from normal apps while an app running as administrator is in front, so the hotkey doesn't
  work there.
- Antivirus programs may check Echo the first time it opens the microphone, which can take up to half a minute. The status
  says "Getting ready" until then.
- For more languages, put their [model pack](https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models)
  (`.tzf.gz`) in a `models` folder next to the exe, keeping its file name, and restart Echo.

## How it works

| File | |
|---|---|
| `src/main.rs` | Startup, the main loop, the recorder and transcriber threads |
| `src/hotkey.rs`, `src/keys.rs` | Watching the keys and choosing a hotkey; the simulated Ctrl+V |
| `src/audio.rs`, `src/resample.rs` | Microphone capture, conversion to 16 kHz mono |
| `src/speech.rs` | Model loading and transcription |
| `src/history.rs` | Saved dictations and their deletion |
| `src/window.rs`, `ui/` | The setup and settings window |
| `src/overlay.rs`, `src/tray.rs`, `src/paint.rs` | The floating pill and the tray icon |
| `src/config.rs`, `src/status.rs`, `src/events.rs` | Settings, app state, messages to the main thread |

Run the tests with `cargo test`.

## License and credits

Echo is released under the [MIT License](LICENSE). Speech recognition is by
[tinyasr](https://github.com/dkaraush/tinyasr) with the
[TinyASR models](https://huggingface.co/TelegramMessenger/TinyASR). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)
for everything included here and its licenses.
