# Third-party notices

Echo's own code is under the MIT License (see `LICENSE`). This repository also includes:

| What | Where | License |
|---|---|---|
| [tinyasr](https://github.com/dkaraush/tinyasr) source, with one change described in `vendor/README.md` | `vendor/tinyasr` | Apache-2.0, in `vendor/tinyasr/LICENSE` |
| [TinyASR speech models](https://huggingface.co/TelegramMessenger/TinyASR), unmodified | `models/*.tzf.gz` | Apache-2.0, same text |
| [Silero VAD](https://github.com/snakers4/silero-vad), voice detection model | `models/silero_vad.onnx.gz` | MIT, below |
| [EB Garamond](https://github.com/octaviopardo/EBGaramond12) and [Figtree](https://github.com/erikdkennedy/figtree) fonts | `ui/*.woff2` | SIL Open Font License 1.1, in `ui/*-OFL.txt` |
| One Urdu recording from [FLEURS](https://huggingface.co/datasets/google/fleurs) by Google, converted to 16-bit | `tests/urdu.wav` | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |

The Rust libraries Echo uses are listed in `Cargo.toml` and `Cargo.lock` and are downloaded from crates.io when building,
each under its own license. The license texts for everything inside `Echo.exe` are in `THIRD_PARTY_LICENSES.txt`, next to
it on the [release page](https://github.com/sohaibakh/Echo/releases/latest).

Echo is an independent project, not affiliated with or endorsed by the authors of these works.

## Silero VAD

MIT License

Copyright (c) 2020-present Silero Team

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation
files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy,
modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,
ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
