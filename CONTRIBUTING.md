# Contributing

Bug reports, ideas and pull requests are welcome.

## Reporting a bug

Open an issue with your Windows version, the Clipboard version (Settings › About), what you did, what you expected and what happened.

**Never attach your own clips.** `clips.db`, backups, and screenshots of your history can hold passwords and private messages. Reproduce the problem with invented text. Security problems go through [SECURITY.md](SECURITY.md), not a public issue.

## Changing the code

1. For anything larger than a small fix, open an issue first so we can agree on the approach.
2. Build and test with the usual Rust toolchain for Windows:

   ```
   cd app
   cargo fmt --check
   cargo clippy --locked --all-targets -- -D warnings
   cargo test --locked
   ```

3. Add a test beside the code where one is possible.
4. If the interface changed, rebuild the pictures: `python scripts/pictures.py` (needs Pillow, NumPy, ffmpeg and a release build).
5. Keep pull requests to one subject and say what changed for the person using the app.

| File | Job |
| --- | --- |
| `app/src/engine/store.rs`, `sql.rs` | The clip database |
| `app/src/engine/vault.rs` | Encryption of saved clips |
| `app/src/engine/secrets.rs` | Finding passwords and keys, to hide them |
| `app/src/engine/syntax.rs` | Recognising JSON, XML and code, and its parts |
| `app/src/ui/code.rs` | Showing them in colours |
| `app/src/engine/listing.rs`, `categories.rs` | Search, filters and the order of the categories |
| `app/src/engine/config.rs`, `settings_file.rs` | Settings |
| `app/src/engine/clipboard.rs`, `update.rs` | The Windows clipboard, updates |
| `app/src/win.rs` | Windows: tray, windows, pasting, glass |
| `app/src/ocr.rs` | Reading the words in pictures, with Windows |
| `app/src/win/keys.rs` | Global shortcuts and the keyboard hook |
| `app/src/snip.rs` | The screen snip |
| `app/src/ui/` | The screens |
| `app/src/ui.rs` | Colours, icons and shared controls |
| `app/src/install.rs` | Installing and removing |

`app/target` grows with every build setting it has seen. `python scripts/tidy.py` removes the leftovers (`--dry-run` to look first).

After changing dependencies, run `python ../app-standards/scripts/appkit.py notices` to renew [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

## Licence

By contributing you agree that your work is released under the [MIT License](LICENSE).

## Conduct

Be kind and assume good intent. Harassment and personal attacks aren't welcome; maintainers may remove such content and block whoever posts it.
