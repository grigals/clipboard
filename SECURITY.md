# Security

## Reporting a problem

Please don't open a public issue for a security problem. Use **Security › Report a vulnerability** on this repository's GitHub page. Describe the problem with invented data, never with your own clips.

Only the newest release gets fixes. This is a spare-time project, so there is no guaranteed response time.

## What to know

- The history is **not encrypted unless you turn that on**. It lives in `%APPDATA%\PasteHistory\clips.db` (beside the program in the portable version), and any program running as you can read it.
- Settings › Lock and encryption encrypts the text, titles, pictures and program names of saved clips. With **Windows account**, the file is useless on another PC or to another user, but programs running as you can still open it. With **Password**, clips can't be read while Clipboard is locked; a forgotten password can't be recovered.
- Dots in place of passwords and keys hide them **on screen only**, and only those Clipboard recognises. Turn on encryption to protect the file.
- Folder names, dates and the kind of each clip stay readable, and backups you export are always plain text.
- Copies that password managers mark as private are skipped by default. Programs that don't mark them can be excluded in Settings › Privacy, or use Incognito.
- Incognito only stops Clipboard from saving. Windows' own clipboard history and other clipboard programs aren't affected.
- **Translate** opens Google Translate in your browser with the clip's text in the address.
- Updates come from GitHub releases over HTTPS and are installed only if their SHA-256 digest matches. The setup isn't code-signed yet.
