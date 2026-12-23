> [!NOTE]
> **DEVELOPER NOTE**
>
> This is my attempt to re-write a modern vibe coded clipboard history. Past tools have not fit my flow, so it has been fun making something of my own.
>
> Feel free to submit ideas, bug reports or a PR.





<div align="center">

<img src="app/assets/icon.png" width="96" alt="Clipboard icon">

# Clipboard

**Everything you copied, one shortcut away.**

A fast, modern clipboard manager for Windows, written in Rust.

[![Licence: MIT](https://img.shields.io/badge/licence-MIT-5B8CFF)](LICENSE)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-5B8CFF)
![Rust](https://img.shields.io/badge/Rust-2024-B06BFF)

<img src="docs/demo.gif" alt="Ctrl+Shift+V opens Clipboard, typing report finds a clip, and Enter pastes it into a message">

<details><summary>Dark theme</summary>

<img src="docs/demo-dark.gif" alt="Ctrl+Shift+V opens Clipboard, typing report finds a clip, and Enter pastes it into a message">

</details>

</div>

## What it does

- **Remembers what you copy** – text, links, images, files and colours, all searchable.
- **Pastes from the Clipboard window** – press `Ctrl+Shift+V` anywhere, type to search, press `Enter`.
- **Finds any emoji** – type `:` and a word, such as `:party`, or open the Emoji list, then press `Enter` to paste it.
- **Keeps what matters** – pin clips or sort them into coloured folders.
- **Shows only what you use** – hide categories such as Colours or Files and put the rest, folders included, in your own order.
- **Finds text in pictures** – the words in a copied picture are read on your PC, with Windows' own text recognition, so a search finds the picture. **Copy text** in the library copies them.
- **Quick paste** – right-click a clip and choose **Quick paste** to give it keys of its own, such as `Ctrl+Alt+1`, that paste it into any window without opening Clipboard.
- **Colours code** – JSON, XML and program code show in colours, with three colour schemes in Settings › Appearance.
- **Snips the screen** – drag over any part of the screen, with a magnifier for exact pixels, and the picture becomes a clip.
- **Works on text** – change case, sort lines, tidy spaces, format JSON, or join several clips.
- **Looks at home on Windows** – light and dark, your accent colour, and optional Acrylic or Mica glass.
- **Stays on your PC** – no account and no cloud.

## Paste without leaving the keyboard

<img src="docs/popup.png" alt="The Clipboard window with search, filters, folders and a preview">

<details><summary>Dark theme</summary>

<img src="docs/popup-dark.png" alt="The Clipboard window with search, filters, folders and a preview">

</details>

| Keys | Action |
| --- | --- |
| `Ctrl+Shift+V` | Open Clipboard (you can change this) |
| `Enter` | Paste |
| `Shift+Enter` | Paste as plain text |
| `Ctrl+Enter` | Copy without pasting |
| `Ctrl+1` – `Ctrl+9` | Paste one of the first nine |
| `Tab` | Next list or folder |
| `Ctrl+P` | Pin the clip |
| `Ctrl+E` | Edit the clip in the library |
| `Ctrl+Delete` | Delete the clip |
| `Ctrl+R` | Show or hide a password or key |
| `Ctrl+Shift+P` | Keep Clipboard open while you use other windows |

### Screen snip

Choose **Screen snip** in the tray icon's menu or the library's More menu, or give it a shortcut in Settings › Shortcuts.

### Emoji

Press `Win+.` anywhere to open Clipboard on its Emoji list, in place of Windows' own emoji panel. Or type `:` in Clipboard's search box, or press `Tab` until the Emoji list opens, to search every emoji by name or keyword. Arrow keys move around the grid, `Enter` pastes, `Ctrl+Enter` only copies, and `Ctrl+T` changes the skin tone. Recently used emoji come first, except in incognito.

While Clipboard runs, `Ctrl+Shift+V` opens it in every program, including those that use these keys for plain-text paste. Choose other keys in Settings › Shortcuts, or add more: up to eight shortcuts can open Clipboard, so `Ctrl+Shift+V` and `Win+V` can both work. Keys Windows keeps for itself, such as `Win+V`, work too, without changing any Windows setting, except while a program run as administrator is in front: Windows then keeps them. Settings warns when a shortcut repeats another or can't be used because another program holds it.

In `settings.json`, `shortcuts.popup` is a list, such as `["Ctrl+Shift+V", "Win+V"]`; a single string from an older version still works.

## A library for everything

<img src="docs/library.png" alt="The library showing a copied image">

<details><summary>Dark theme</summary>

<img src="docs/library-dark.png" alt="The library showing a copied image">

</details>

Press `Ctrl+,` to open Settings. There, type in **Find a setting** (`Ctrl+F`) to search every page at once. Press `Ctrl+M` for a compact list with one line for each clip, and `Ctrl+B` to collapse the side menu to icons. Both also have buttons.

<img src="docs/compact.png" alt="The library with a compact list and the side menu collapsed to icons">

<details><summary>Dark theme</summary>

<img src="docs/compact-dark.png" alt="The library with a compact list and the side menu collapsed to icons">

</details>

## Your categories, your order

<img src="docs/categories.png" alt="The Categories settings, with a switch and arrows for every category and folder">

<details><summary>Dark theme</summary>

<img src="docs/categories-dark.png" alt="The Categories settings, with a switch and arrows for every category and folder">

</details>

Drag a category or folder in the side list, or right-click it to move or hide it. Settings › Categories does the same from the keyboard. Hiding one never deletes clips; they stay under All clips. Clipboard follows the same order.

## Private when you need it

<img src="docs/incognito.png" alt="The Incognito switch and its explanation">

<details><summary>Dark theme</summary>

<img src="docs/incognito-dark.png" alt="The Incognito switch and its explanation">

</details>

- **Incognito** – switch it on and nothing you copy is saved until you switch it off.
- **Passwords and keys** – passwords, card numbers and API keys in a clip show as dots until you press `Ctrl+R` or **Show**. This only hides them on screen; pasting still gives the real text.
- **Password managers** – copies they mark as private are skipped.
- **Excluded programs** – choose programs that are never recorded.
- **Lock and encryption** – off at first. Settings › Lock and encryption encrypts saved clips with your Windows account or with a password of your own.
- **Limits** – set how many clips to keep and for how long, or clear the history on exit.

If Clipboard ever crashes, it writes a short report to `%APPDATA%\PasteHistory\crashes`. Reports stay on your PC; the newest five are kept for at most 30 days.

Clipboard goes online only to look for updates, which you can turn off, or when you press Translate, which opens Google Translate in your browser with that text. The history is stored in your Windows profile, **unencrypted** unless you turn encryption on; see [SECURITY.md](SECURITY.md).

## Make it yours

<img src="docs/themes.png" alt="The library in the light and dark themes">

<img src="docs/appearance.png" alt="Theme, glass, tint and accent colour settings">

<details><summary>Dark theme</summary>

<img src="docs/appearance-dark.png" alt="Theme, glass, tint and accent colour settings">

</details>

Settings apply at once. They also live in `%APPDATA%\PasteHistory\settings.json` (beside the program in the portable version), and changes saved there are picked up right away. Recent emoji, Clipboard's last place and the time of the last update check are kept apart in `state.json`. A damaged value keeps its default and never stops the program.

## Install

Releases offer two downloads:

- **Setup** – `Clipboard-Setup-x.y.z.exe` installs for you only, without an administrator. Remove it in Windows Settings › Apps.
- **Portable** – unzip `Clipboard-Portable-x.y.z.zip` and run it; clips and settings stay in that folder.

The setup isn't signed yet, so Windows SmartScreen may ask for confirmation the first time.

### Coming from PasteHistory

Clipboard was called PasteHistory up to version 0.3.1. Your history and settings carry over:

- **Setup** – run the new setup, or let the built-in update do it. It upgrades the existing copy in its folder, replaces `PasteHistory.exe` and its shortcuts with `Clipboard.exe`, and keeps your desktop shortcut and autostart choices. Windows Settings › Apps then lists one entry, Clipboard.
- **Portable** – unzip the new version into the same folder, delete `PasteHistory.exe`, and run `Clipboard.exe`.

The data folder keeps its old name, `%APPDATA%\PasteHistory`, so nothing has to be moved.

## Build

With the usual Rust toolchain for Windows (Rust 1.95 or newer):

```
cd app
cargo build --release --locked
```

Without the Visual C++ tools, the self-contained `x86_64-pc-windows-gnu` toolchain works together with `app/tools/importlib` in place of `dlltool` (`-Cdlltool=…`).

Add `--no-default-features` to leave the setup out. `Clipboard.exe --bench results.txt` measures loading and searching with 20,000 invented clips.

<details>
<summary>Pictures and releases</summary>

`python scripts/pictures.py` redraws the pictures and the GIF on this page (it needs Pillow, NumPy and ffmpeg). It uses the program's `--screenshot` mode, which shows invented clips and never touches your history.

To make a release, set `version` in `app/Cargo.toml`, build once, commit (with `Cargo.lock`), then push a tag with the same version, such as `v0.2.0`. The workflow tests, builds and publishes it. Programs built that way look for updates in the repository they came from and check every download against GitHub's SHA-256 digest. Each release also has `SHA256SUMS.txt` and a build record you can check with `gh attestation verify <file> --repo <owner/name>`.

</details>

## Contributing

Bug reports and ideas are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). Please never attach your own clips. Report security problems as described in [SECURITY.md](SECURITY.md).

## Disclaimer

Clipboard is provided **as is**, without warranty of any kind, and you use it at your own risk. A clipboard history can contain passwords and other private data; you decide what is recorded and who can use your PC. The authors aren't liable for lost, exposed or damaged data. The full terms are in the [licence](LICENSE).

Clipboard isn't affiliated with or endorsed by Microsoft, Google or any other company. Product names belong to their owners.

## Licence

[MIT](LICENSE). Built with [egui](https://github.com/emilk/egui) and other open-source packages, listed with their licences in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
