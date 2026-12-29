<p><img src="docs/icon.png" width="96" height="96" alt=""></p>

# STAQ

**English** | [Українська](README.uk.md)

A file manager and archiver for Windows. Archives open like ordinary folders: look inside, drag one file out, change it and put it back.

### [Download STAQ-Setup.exe](https://logo-ua.github.io/staq/download/STAQ-Setup.exe)

Version 2.1.1, 6.0 MB. Windows 10 and 11, 64-bit.<br>
Website with a live demo: **[logo-ua.github.io/staq](https://logo-ua.github.io/staq/)**

[![STAQ: a file manager and archiver for Windows](docs/shots/archive-en.webp)](https://logo-ua.github.io/staq/)

## Installing

1. **Open STAQ-Setup.exe.** Windows may say that it does not know the publisher, because the installer has no paid signature. Press “More info”, then “Run anyway”.
2. **Press Install.** Choose a language and press the one big button. Administrator rights are not needed.
3. **Open STAQ.** To open archives in it with a double click, choose STAQ in its settings: Windows lets only you decide that.

If the browser refuses to keep an `.exe` file, take [the same installer in a ZIP archive](https://logo-ua.github.io/staq/download/STAQ-Setup.zip).

## What it can do

- **Old and rare archives.** ZIP, RAR, 7z, TAR, ISO, DMG, CAB and dozens more, down to ARJ, ACE, LZH and ZOO.
- **Undo.** Copying, moving, renaming and deleting can be taken back.
- **Tabs.** Several folders in one window, as in a browser.
- **Clean Downloads.** What has been lying there for over a month can go to the Recycle Bin by itself. STAQ asks first.
- **The same name twice.** When a file is already there, both are shown side by side with their size and date: replace, skip or keep both.
- **In the menu of Explorer.** Right-click an archive for “Extract here”, a folder for “Open in STAQ”.
- **Open source.** The code is published under the MIT License.

## What goes online

STAQ itself sends nothing: no statistics and no file names. Everything stays on your computer. Archives are read with the help of 7-Zip.

Made by [Gamer Centre](https://logo.ua). News: [t.me/Gamer_Centre](https://t.me/Gamer_Centre).

## Source code

The window is a Svelte page inside Microsoft Edge WebView2, the rest is Rust and Tauri 2. Archives are read by 7-Zip, while RAR archives are created by the program’s own code.

In version 1 the program was called “Гавань” (Havan), so `havan` and `app.havan` still turn up inside. These are old internal names, and the settings of existing users depend on them.

### Building

It is built on Linux, straight for Windows. Checked on Ubuntu 24.04 with Rust 1.100, Node.js 22 and NSIS 3.09. Rust is installed with [rustup](https://rustup.rs), Node.js comes from [nodejs.org](https://nodejs.org). On a Windows computer the same should work in Ubuntu 24.04 inside WSL, but this has not been tried yet.

```sh
sudo apt install g++-mingw-w64-x86-64-posix nsis
rustup target add x86_64-pc-windows-gnu

(cd ui && npm ci && npm run build)       # the page
(cd src-tauri && cargo build --release --target x86_64-pc-windows-gnu --features tauri/custom-protocol)
setup/pack.sh                            # STAQ-Setup.exe and STAQ-Setup.zip
```

The finished program is `src-tauri/target/x86_64-pc-windows-gnu/release/staq.exe`. It needs `WebView2Loader.dll` (Cargo puts it there by itself) and `7z.dll` next to it.

`7z.dll` is already built and lies in `src-tauri/windows`. It is 7-Zip 26.06 without any changes; `engine/build.sh` builds it again from the official code.

The page can also be seen without the program, with a made-up computer: `cd ui && npx vite --mode demo`, then `http://localhost:5198/?lang=en`.

### What is where

| Folder | What is in it |
|---|---|
| `ui` | the window: `src/components` holds its parts, `src/lib` holds state, actions and words, `mock.ts` is a made-up computer for the browser; `src/dash` is the look shared by all Gamer Centre programs |
| `src-tauri/src` | the program: `commands.rs` is everything the page may ask for; `jobs.rs` is long work; `look.rs` is the quick look; `sweep.rs` cleans Downloads; `harbor.rs` drags files |
| `core/src` | files and archives without a window: `archive.rs`, `pack.rs`, `work.rs`; `seven` talks to 7-Zip; `rar` creates RAR 5 from RARLAB’s description of the format; `retro.rs` is for archives of the past |
| `shell/src` | what Windows gives: drives, the Recycle Bin, the clipboard, thumbnails, the menu of Explorer |
| `engine/build.sh` | builds 7-Zip |
| `setup` | the installer, shared by all the programs: the script `setup.nsi`, the part of STAQ in `apps/staq.nsh`, the window `gc.dll` (code in `gc.cpp`) |
| `native` | what draws the window of the installer: colours, shapes, font |
| `tools/licenses.py` | gathers the licences of third-party parts into `src-tauri/windows/licenses.txt` |

### Changing things

- Words in five languages: `ui/src/lib/words.ts` (the window) and `src-tauri/src/words.rs`; the words of the Explorer menu are in `setup/words.h`.
- Colours: `ui/src/dash/theme.css`. Icon: `src-tauri/icons`, the icon of archives: `src-tauri/windows/archive.ico`.
- The files the program can open are listed in `setup/apps/staq.nsh`.
- Version number: `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `ui/package.json`, `setup/pack.sh`.
- Words, colours, marks and the installer are made for all the programs at once by the `dash` folder of a separate archive, `DASH-source.zip`, which is not part of this repository.

### Checks

On Linux they need a few more packages:

```sh
sudo apt install g++ git make libwebkit2gtk-4.1-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev

engine/build.sh linux                                               # 7-Zip for Linux, the checks need it
HAVAN_ENGINE=$PWD/engine/out-linux/7z.so cargo test --manifest-path core/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

Some checks take archives made by other programs. `core/tests/samples.sh <folder>` prepares them, and the checks find them through the variable `HAVAN_SAMPLES=<folder>`; without it these checks are skipped.

### Where it lives on a computer

- Program: `%LOCALAPPDATA%\STAQ`
- Settings: `%LOCALAPPDATA%\app.havan`
- Language: `HKCU\Software\Gamer Centre\STAQ`, value `Language` (`en`, `uk`, `ru`, `ro`, `he`); without it the program speaks English

### Third-party parts

Their licences are gathered in [`src-tauri/windows/licenses.txt`](src-tauri/windows/licenses.txt): 7-Zip (LGPL, parts under BSD, the unRAR restriction), PDF.js, Tauri and other Rust libraries, the fonts Exo 2 and Rubik, Phosphor icons, Svelte.

### Licence

The code of STAQ is under the [MIT License](LICENSE): you may use it, change it and pass it on, as long as that text stays with it. Third-party parts keep their own licences, listed above.
