# Contributing

Bug reports, ideas and pull requests are welcome.

## Reporting a bug

Open an issue with your Windows version, the PasteHistory version (Settings › About), what you did, what you expected and what happened.

**Never attach your own clips.** `clips.db`, backups, and screenshots of your history can hold passwords and private messages. Reproduce the problem with invented text. Security problems go through [SECURITY.md](SECURITY.md), not a public issue.

## Changing the code

1. For anything larger than a small fix, open an issue first so we can agree on the approach.
2. Build and test with the usual Rust toolchain for Windows:

   ```
   cargo build --locked
   cargo test --locked
   ```

3. Add a test beside the code where one is possible.
4. If the interface changed, rebuild the pictures: `python scripts/pictures.py` (needs Pillow, NumPy, ffmpeg and a release build).
5. Keep pull requests to one subject and say what changed for the person using the app.

| File | Job |
| --- | --- |
| `src/clipboard.rs` | Reading and writing the Windows clipboard |
| `src/store.rs`, `src/sql.rs` | The clip database |
| `src/win.rs` | Windows: shortcuts, tray, pasting, glass |
| `src/library.rs`, `src/popup.rs`, `src/settings.rs`, `src/traymenu.rs` | The screens |
| `src/theme.rs` | Colours, icons and shared controls |
| `src/install.rs`, `src/setup.rs`, `src/update.rs` | Setup and updates |

After changing dependencies, run `python scripts/licenses.py` to renew [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

## Licence

By contributing you agree that your work is released under the [MIT License](LICENSE).

## Conduct

Be kind and assume good intent. Harassment and personal attacks aren't welcome; maintainers may remove such content and block whoever posts it.
