//! Clips and folders, kept in a SQLite file.

use crate::engine::secrets;
use crate::engine::sql::{Db, Error, Result as R, Row, Val};
use crate::engine::vault::{self, ClipKey, Cost, Method, PasswordLock, VaultError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Text,
    Link,
    Color,
    Image,
    Files,
}

impl Kind {
    fn num(self) -> i64 {
        self as i64
    }
    fn from_num(n: i64) -> Kind {
        [
            Kind::Text,
            Kind::Link,
            Kind::Color,
            Kind::Image,
            Kind::Files,
        ]
        .get(n as usize)
        .copied()
        .unwrap_or(Kind::Text)
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Text => "Text",
            Kind::Link => "Link",
            Kind::Color => "Colour",
            Kind::Image => "Image",
            Kind::Files => "Files",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub id: i64,
    pub kind: Kind,
    pub title: String,
    pub text: String,
    pub app: String,
    /// Seconds.
    pub created: i64,
    /// Milliseconds; the list is sorted by it.
    pub used: i64,
    pub uses: i64,
    pub pinned: bool,
    pub folder: Option<i64>,
    pub w: u32,
    pub h: u32,
    pub size: i64,
    pub rich: bool,
    /// Its quick slot, counted from 0.
    pub slot: Option<usize>,
}

/// More than fits on a line in any window.
const HEADLINE_CHARS: usize = 400;

impl Clip {
    /// One line that stands for the clip in a list, its secrets hidden when `hide` is on.
    pub fn headline(&self, hide: bool) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        match self.kind {
            Kind::Image => format!("Image {} × {}", self.w, self.h),
            Kind::Files => {
                let mut it = self.text.lines();
                let first = it.next().unwrap_or("");
                let name = Path::new(first)
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| first.to_string());
                match it.count() {
                    0 => name,
                    n => format!("{name} and {n} more"),
                }
            }
            _ => {
                let s = secrets::start(&self.text, HEADLINE_CHARS, hide);
                s.split_whitespace().collect::<Vec<_>>().join(" ")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    pub color: String,
}

/// What came off the clipboard, or goes back onto it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    pub text: String,
    pub html: Option<Vec<u8>>,
    pub rtf: Option<Vec<u8>>,
    pub png: Option<Vec<u8>>,
    pub files: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct BackupClip {
    kind: Kind,
    title: String,
    text: String,
    app: String,
    created: i64,
    pinned: bool,
    folder: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Backup {
    format: String,
    folders: Vec<Folder>,
    clips: Vec<BackupClip>,
}

pub fn now() -> i64 {
    now_ms() / 1000
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn detect(text: &str) -> Kind {
    let t = text.trim();
    let low = t.to_ascii_lowercase();
    let schemes = ["http://", "https://", "ftp://", "mailto:"];
    if !t.contains(char::is_whitespace)
        && t.len() < 2048
        && schemes
            .iter()
            .any(|p| low.starts_with(p) && low.len() > p.len())
    {
        return Kind::Link;
    }
    if parse_color(t).is_some() {
        return Kind::Color;
    }
    Kind::Text
}

/// `#rgb`, `#rrggbb`, `#rrggbbaa` and `rgb(r, g, b)`.
pub fn parse_color(t: &str) -> Option<[u8; 3]> {
    if let Some(h) = t.strip_prefix('#') {
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = |s: &str| u8::from_str_radix(s, 16).ok();
        return match h.len() {
            3 => Some([v(&h[0..1])? * 17, v(&h[1..2])? * 17, v(&h[2..3])? * 17]),
            6 | 8 => Some([v(&h[0..2])?, v(&h[2..4])?, v(&h[4..6])?]),
            _ => None,
        };
    }
    let low = t.to_ascii_lowercase();
    let inner = low
        .strip_prefix("rgb(")
        .or_else(|| low.strip_prefix("rgba("))?
        .strip_suffix(')')?;
    let p: Vec<&str> = inner.split(',').map(str::trim).collect();
    if p.len() < 3 {
        return None;
    }
    Some([p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?])
}

/// Tells equal clips apart. With encryption on, the clip key goes in first, so the hash
/// says nothing about the words to someone who has only the file.
fn hash_of(kind: Kind, c: &Content, salt: Option<&[u8]>) -> String {
    let mut h = Sha256::new();
    if let Some(s) = salt {
        h.update(s);
    }
    h.update([kind.num() as u8]);
    match kind {
        Kind::Image => h.update(c.png.as_deref().unwrap_or(&[])),
        _ => h.update(c.text.as_bytes()),
    }
    h.finalize()
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// An invented clip for pictures and tests.
struct Sample {
    text: &'static str,
    app: &'static str,
    /// Seconds.
    ago: i64,
    pinned: bool,
    folder: Option<i64>,
    title: &'static str,
}

pub struct Store {
    db: Db,
    method: Method,
    /// Present while unlocked; always `None` with encryption off.
    key: Option<ClipKey>,
    /// What was copied while locked; saved once unlocked, never written in plain text.
    waiting: RefCell<Vec<(Content, String)>>,
}

/// A value to save: plain text, or sealed bytes when encryption is on.
enum Cell {
    Null,
    Text(String),
    Blob(Vec<u8>),
}
impl<'a> From<&'a Cell> for Val<'a> {
    fn from(c: &'a Cell) -> Self {
        match c {
            Cell::Null => Val::Null,
            Cell::Text(t) => Val::Text(t),
            Cell::Blob(b) => Val::Blob(b),
        }
    }
}

/// The plain clip fields that are sealed with encryption on.
struct Secret {
    id: i64,
    kind: Kind,
    title: String,
    text: String,
    app: String,
    html: Option<Vec<u8>>,
    rtf: Option<Vec<u8>>,
    png: Option<Vec<u8>>,
    thumb: Option<Vec<u8>>,
}

impl Store {
    pub fn open(path: &Path) -> R<Store> {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        Self::init(Db::open(path)?)
    }

    pub fn memory() -> R<Store> {
        Self::init(Db::memory()?)
    }

    fn init(db: Db) -> R<Store> {
        db.batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA secure_delete=ON;
             CREATE TABLE IF NOT EXISTS folders(id INTEGER PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL, sort INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS clips(
               id INTEGER PRIMARY KEY, kind INTEGER NOT NULL, title TEXT NOT NULL DEFAULT '', text TEXT NOT NULL DEFAULT '',
               html BLOB, rtf BLOB, png BLOB, thumb BLOB, w INTEGER NOT NULL DEFAULT 0, h INTEGER NOT NULL DEFAULT 0,
               app TEXT NOT NULL DEFAULT '', created INTEGER NOT NULL, used INTEGER NOT NULL, uses INTEGER NOT NULL DEFAULT 0,
               pinned INTEGER NOT NULL DEFAULT 0, folder INTEGER, hash TEXT NOT NULL, size INTEGER NOT NULL DEFAULT 0);
             CREATE INDEX IF NOT EXISTS clips_hash ON clips(hash);
             CREATE INDEX IF NOT EXISTS clips_used ON clips(used);
             CREATE TABLE IF NOT EXISTS slots(n INTEGER PRIMARY KEY, clip INTEGER NOT NULL UNIQUE);
             CREATE TRIGGER IF NOT EXISTS slots_follow AFTER DELETE ON clips BEGIN DELETE FROM slots WHERE clip=OLD.id; END;
             CREATE TABLE IF NOT EXISTS vault(id INTEGER PRIMARY KEY CHECK(id=1), method INTEGER NOT NULL,
               windows BLOB, salt BLOB, mem INTEGER, passes INTEGER, sealed BLOB);",
        )?;
        let method = db
            .one("SELECT method FROM vault WHERE id=1", &[], |r| r.int(0))?
            .map_or(Method::Off, Method::from_num);
        let mut st = Store {
            db,
            method,
            key: None,
            waiting: RefCell::new(vec![]),
        };
        // The Windows account unlocks by itself: being signed in is the key.
        if method == Method::Windows {
            let sealed = st.vault_blob("windows")?.unwrap_or_default();
            st.key = vault::open_with_windows(&sealed).ok();
        }
        Ok(st)
    }

    fn vault_blob(&self, col: &str) -> R<Option<Vec<u8>>> {
        Ok(self
            .db
            .one(&format!("SELECT {col} FROM vault WHERE id=1"), &[], |r| {
                r.blob(0)
            })?
            .flatten())
    }

    /// How saved clips are protected.
    pub fn method(&self) -> Method {
        self.method
    }

    /// Encryption is on and the clip key isn't in memory: nothing can be read or saved.
    pub fn locked(&self) -> bool {
        self.method != Method::Off && self.key.is_none()
    }

    /// Opens the history with the password, then saves what was copied meanwhile.
    pub fn unlock(&mut self, password: &str) -> Result<(), VaultError> {
        if !self.locked() {
            return Ok(());
        }
        let lock = self.password_lock().map_err(|e| VaultError::System(e.0))?;
        let lock = lock.ok_or(VaultError::WrongKey)?;
        self.key = Some(vault::open_with_password(&lock, password)?);
        self.save_waiting();
        Ok(())
    }

    /// Opens the history with a key the Windows account locked earlier this session.
    pub fn unlock_remembered(&mut self, sealed: &[u8]) -> Result<(), VaultError> {
        if !self.locked() {
            return Ok(());
        }
        self.key = Some(vault::open_with_windows(sealed)?);
        self.save_waiting();
        Ok(())
    }

    /// The clip key locked with the Windows account, so a restart in the same Windows
    /// session needn't ask for the password. `None` while locked or with encryption off.
    pub fn remember(&self) -> Option<Vec<u8>> {
        vault::lock_with_windows(self.key.as_ref()?).ok()
    }

    /// Forgets the clip key. Only a password lock can be locked; the Windows one has no
    /// password to unlock it again.
    pub fn lock(&mut self) {
        if self.method == Method::Password {
            self.key = None;
        }
    }

    fn save_waiting(&self) {
        let waiting = std::mem::take(&mut *self.waiting.borrow_mut());
        for (c, app) in waiting {
            let _ = self.add(&c, &app);
        }
    }

    fn password_lock(&self) -> R<Option<PasswordLock>> {
        self.db.one(
            "SELECT salt,mem,passes,sealed FROM vault WHERE id=1 AND method=2",
            &[],
            |r| PasswordLock {
                salt: r.blob(0).unwrap_or_default(),
                cost: Cost {
                    mem_kib: r.int(1) as u32,
                    passes: r.int(2) as u32,
                },
                sealed: r.blob(3).unwrap_or_default(),
            },
        )
    }

    /// Turns encryption on, changes how it is locked, or turns it off; every clip is
    /// rewritten in one go. `password` is needed for `Method::Password`.
    pub fn protect(&mut self, method: Method, password: Option<&str>) -> Result<(), String> {
        self.protect_with_cost(method, password, vault::DEFAULT_COST)
    }

    fn protect_with_cost(
        &mut self,
        method: Method,
        password: Option<&str>,
        cost: Cost,
    ) -> Result<(), String> {
        if self.locked() {
            return Err("Unlock Clipboard first".into());
        }
        let key = match method {
            Method::Off => None,
            _ => Some(ClipKey::new().map_err(|e| e.to_string())?),
        };
        let row = match (&key, method) {
            (None, _) => None,
            (Some(k), Method::Windows) => Some((
                Some(vault::lock_with_windows(k).map_err(|e| e.to_string())?),
                None,
            )),
            (Some(k), _) => {
                let pw = password
                    .filter(|p| !p.is_empty())
                    .ok_or("Type a password")?;
                Some((
                    None,
                    Some(vault::lock_with_password(k, pw, cost).map_err(|e| e.to_string())?),
                ))
            }
        };
        let secrets = self.secrets().map_err(|e| e.0)?;
        let old_key = std::mem::replace(&mut self.key, key);
        let done = self.transaction(|st| {
            for x in &secrets {
                st.write_secret(x)?;
            }
            st.db.run("DELETE FROM vault", &[])?;
            if let Some((windows, pw)) = &row {
                let (salt, mem, passes, sealed) = match pw {
                    Some(l) => (
                        Some(l.salt.clone()),
                        Some(l.cost.mem_kib as i64),
                        Some(l.cost.passes as i64),
                        Some(l.sealed.clone()),
                    ),
                    None => (None, None, None, None),
                };
                st.db.run(
                    "INSERT INTO vault(id,method,windows,salt,mem,passes,sealed) VALUES(1,?1,?2,?3,?4,?5,?6)",
                    vals![method.num(), windows, &salt, mem, passes, &sealed],
                )?;
            }
            Ok(())
        });
        if let Err(e) = done {
            self.key = old_key;
            return Err(e.0);
        }
        self.method = method;
        // Rewritten rows can leave their old plain bytes in free pages and the log.
        let _ = self
            .db
            .batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(())
    }

    /// Every clip's sealed fields, read with the current key.
    fn secrets(&self) -> R<Vec<Secret>> {
        self.db.rows(
            "SELECT id,kind,title,text,app,html,rtf,png,thumb FROM clips",
            &[],
            |r| Secret {
                id: r.int(0),
                kind: Kind::from_num(r.int(1)),
                title: self.get_text(r, 2),
                text: self.get_text(r, 3),
                app: self.get_text(r, 4),
                html: self.get_blob(r, 5),
                rtf: self.get_blob(r, 6),
                png: self.get_blob(r, 7),
                thumb: self.get_blob(r, 8),
            },
        )
    }

    /// Saves the fields again with the current key, and the hash that goes with it.
    fn write_secret(&self, x: &Secret) -> R<()> {
        let hash = hash_of(
            x.kind,
            &Content {
                text: x.text.clone(),
                png: x.png.clone(),
                ..Default::default()
            },
            self.salt(),
        );
        self.db.run(
            "UPDATE clips SET title=?2,text=?3,app=?4,html=?5,rtf=?6,png=?7,thumb=?8,hash=?9 WHERE id=?1",
            vals![
                x.id,
                &self.put_text(&x.title),
                &self.put_text(&x.text),
                &self.put_text(&x.app),
                &self.put_blob(&x.html),
                &self.put_blob(&x.rtf),
                &self.put_blob(&x.png),
                &self.put_blob(&x.thumb),
                &hash
            ],
        )?;
        Ok(())
    }

    fn salt(&self) -> Option<&[u8]> {
        self.key.as_ref().map(ClipKey::hash_salt)
    }

    fn put_text(&self, t: &str) -> Cell {
        match &self.key {
            Some(k) => Cell::Blob(k.seal(t.as_bytes())),
            None => Cell::Text(t.to_string()),
        }
    }

    fn put_blob(&self, b: &Option<Vec<u8>>) -> Cell {
        match (b, &self.key) {
            (None, _) => Cell::Null,
            (Some(b), Some(k)) => Cell::Blob(k.seal(b)),
            (Some(b), None) => Cell::Blob(b.clone()),
        }
    }

    /// Plain text either way; sealed text that can't be opened reads as nothing.
    fn get_text(&self, r: &Row, i: i32) -> String {
        match r.blob(i) {
            Some(b) if vault::is_sealed(&b) => self
                .key
                .as_ref()
                .and_then(|k| k.open(&b))
                .map(|p| String::from_utf8_lossy(&p).into_owned())
                .unwrap_or_default(),
            _ => r.text(i),
        }
    }

    fn get_blob(&self, r: &Row, i: i32) -> Option<Vec<u8>> {
        let b = r.blob(i)?;
        if vault::is_sealed(&b) {
            self.key.as_ref()?.open(&b)
        } else {
            Some(b)
        }
    }

    fn check_open(&self) -> R<()> {
        if self.locked() {
            return Err(Error("Clipboard is locked".into()));
        }
        Ok(())
    }

    /// All or nothing.
    pub fn transaction<T>(&self, f: impl FnOnce(&Store) -> R<T>) -> R<T> {
        self.db.batch("BEGIN")?;
        match f(self) {
            Ok(v) => self.db.batch("COMMIT").map(|_| v),
            Err(e) => {
                let _ = self.db.batch("ROLLBACK");
                Err(e)
            }
        }
    }

    /// Always later than every stamp handed out before, so the order is never a tie.
    fn stamp(&self) -> R<i64> {
        let last = self
            .db
            .one("SELECT COALESCE(MAX(used),0) FROM clips", &[], |r| r.int(0))?
            .unwrap_or(0);
        Ok(now_ms().max(last + 1))
    }

    /// Adds what was copied; the same content again only moves to the top.
    /// While locked it is kept in memory and saved after unlocking; the id is then 0.
    pub fn add(&self, c: &Content, app: &str) -> R<i64> {
        if self.locked() {
            self.waiting.borrow_mut().push((c.clone(), app.to_string()));
            return Ok(0);
        }
        let kind = if c.png.is_some() {
            Kind::Image
        } else if !c.files.is_empty() {
            Kind::Files
        } else {
            detect(&c.text)
        };
        let text = if kind == Kind::Files {
            c.files.join("\n")
        } else {
            c.text.clone()
        };
        let c = Content { text, ..c.clone() };
        let hash = hash_of(kind, &c, self.salt());
        if let Some(id) = self.db.one(
            "SELECT id FROM clips WHERE hash=?1 ORDER BY used DESC LIMIT 1",
            vals![&hash],
            |r| r.int(0),
        )? {
            self.touch(id)?;
            return Ok(id);
        }
        let (mut w, mut h, mut thumb) = (0u32, 0u32, None);
        if let Some(png) = &c.png
            && let Ok(img) = image::load_from_memory(png)
        {
            w = img.width();
            h = img.height();
            let mut out = std::io::Cursor::new(Vec::new());
            if img
                .thumbnail(320, 320)
                .write_to(&mut out, image::ImageFormat::Png)
                .is_ok()
            {
                thumb = Some(out.into_inner());
            }
        }
        let size = c.png.as_ref().map_or(c.text.len(), Vec::len) as i64;
        let stamp = self.stamp()?;
        self.db.run(
            "INSERT INTO clips(kind,text,html,rtf,png,thumb,w,h,app,created,used,hash,size) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            vals![
                kind.num(),
                &self.put_text(&c.text),
                &self.put_blob(&c.html),
                &self.put_blob(&c.rtf),
                &self.put_blob(&c.png),
                &self.put_blob(&thumb),
                w,
                h,
                &self.put_text(app),
                now(),
                stamp,
                &hash,
                size
            ],
        )?;
        Ok(self.db.last_id())
    }

    /// Moves a clip to the top.
    pub fn touch(&self, id: i64) -> R<()> {
        let stamp = self.stamp()?;
        self.db
            .run("UPDATE clips SET used=?2 WHERE id=?1", vals![id, stamp])
            .map(|_| ())
    }

    pub fn count_use(&self, id: i64) -> R<()> {
        self.db
            .run("UPDATE clips SET uses=uses+1 WHERE id=?1", vals![id])?;
        self.touch(id)
    }

    pub fn list(&self) -> R<Vec<Clip>> {
        self.check_open()?;
        self.db.rows(
            "SELECT id,kind,title,text,app,created,used,uses,pinned,folder,w,h,size,(html IS NOT NULL OR rtf IS NOT NULL),(SELECT n FROM slots WHERE clip=clips.id) FROM clips ORDER BY used DESC, id DESC",
            &[],
            |r| Clip {
                id: r.int(0),
                kind: Kind::from_num(r.int(1)),
                title: self.get_text(r, 2),
                text: self.get_text(r, 3),
                app: self.get_text(r, 4),
                created: r.int(5),
                used: r.int(6),
                uses: r.int(7),
                pinned: r.int(8) != 0,
                folder: r.opt_int(9),
                w: r.int(10) as u32,
                h: r.int(11) as u32,
                size: r.int(12),
                rich: r.int(13) != 0,
                slot: r.opt_int(14).and_then(|n| usize::try_from(n).ok()),
            },
        )
    }

    pub fn content(&self, id: i64) -> R<Option<Content>> {
        self.check_open()?;
        self.db.one(
            "SELECT kind,text,html,rtf,png FROM clips WHERE id=?1",
            vals![id],
            |r| {
                let text = self.get_text(r, 1);
                let files = if Kind::from_num(r.int(0)) == Kind::Files {
                    text.lines().map(String::from).collect()
                } else {
                    vec![]
                };
                Content {
                    text,
                    html: self.get_blob(r, 2),
                    rtf: self.get_blob(r, 3),
                    png: self.get_blob(r, 4),
                    files,
                }
            },
        )
    }

    pub fn thumb(&self, id: i64) -> Option<Vec<u8>> {
        self.db
            .one("SELECT thumb FROM clips WHERE id=?1", vals![id], |r| {
                self.get_blob(r, 0)
            })
            .ok()
            .flatten()
            .flatten()
    }

    pub fn png(&self, id: i64) -> Option<Vec<u8>> {
        self.db
            .one("SELECT png FROM clips WHERE id=?1", vals![id], |r| {
                self.get_blob(r, 0)
            })
            .ok()
            .flatten()
            .flatten()
    }

    pub fn set_pinned(&self, id: i64, on: bool) -> R<()> {
        self.db
            .run("UPDATE clips SET pinned=?2 WHERE id=?1", vals![id, on])
            .map(|_| ())
    }

    pub fn set_title(&self, id: i64, t: &str) -> R<()> {
        self.check_open()?;
        self.db
            .run(
                "UPDATE clips SET title=?2 WHERE id=?1",
                vals![id, &self.put_text(t)],
            )
            .map(|_| ())
    }

    /// Changing the words drops the old formatting, which no longer matches.
    pub fn set_text(&self, id: i64, t: &str) -> R<()> {
        self.check_open()?;
        let kind = detect(t);
        let hash = hash_of(
            kind,
            &Content {
                text: t.into(),
                ..Default::default()
            },
            self.salt(),
        );
        self.db
            .run(
                "UPDATE clips SET text=?2,kind=?3,hash=?4,size=?5,html=NULL,rtf=NULL WHERE id=?1",
                vals![id, &self.put_text(t), kind.num(), &hash, t.len() as i64],
            )
            .map(|_| ())
    }

    /// Keeps the words found in a picture, so a search finds it. The picture stays as it is.
    pub fn set_picture_text(&self, id: i64, t: &str) -> R<()> {
        self.check_open()?;
        self.db
            .run(
                "UPDATE clips SET text=?2 WHERE id=?1 AND kind=?3",
                vals![id, &self.put_text(t), Kind::Image.num()],
            )
            .map(|_| ())
    }

    pub fn set_folder(&self, id: i64, f: Option<i64>) -> R<()> {
        self.db
            .run("UPDATE clips SET folder=?2 WHERE id=?1", vals![id, f])
            .map(|_| ())
    }

    /// Puts a clip in a quick slot, in place of the one there, or takes it out of its slot.
    pub fn set_slot(&self, id: i64, slot: Option<usize>) -> R<()> {
        self.transaction(|st| {
            st.db.run("DELETE FROM slots WHERE clip=?1", vals![id])?;
            if let Some(n) = slot {
                st.db.run(
                    "INSERT OR REPLACE INTO slots(n,clip) VALUES(?1,?2)",
                    vals![n as i64, id],
                )?;
            }
            Ok(())
        })
    }

    pub fn delete(&self, id: i64) -> R<()> {
        self.db
            .run("DELETE FROM clips WHERE id=?1", vals![id])
            .map(|_| ())
    }

    /// Deletes the history; pinned clips, clips in folders and quick slots stay.
    pub fn clear_history(&self) -> R<usize> {
        self.db
            .run("DELETE FROM clips WHERE pinned=0 AND folder IS NULL AND id NOT IN (SELECT clip FROM slots)", &[])
    }

    pub fn trim(&self, max_items: u32, keep_days: u32) -> R<()> {
        if keep_days > 0 {
            let oldest = now_ms() - keep_days as i64 * 86_400_000;
            self.db.run(
                "DELETE FROM clips WHERE pinned=0 AND folder IS NULL AND id NOT IN (SELECT clip FROM slots) AND used<?1",
                vals![oldest],
            )?;
        }
        self.db.run(
            "DELETE FROM clips WHERE pinned=0 AND folder IS NULL AND id NOT IN (SELECT clip FROM slots) AND id NOT IN (SELECT id FROM clips WHERE pinned=0 AND folder IS NULL AND id NOT IN (SELECT clip FROM slots) ORDER BY used DESC LIMIT ?1)",
            vals![max_items],
        )?;
        Ok(())
    }

    pub fn folders(&self) -> R<Vec<Folder>> {
        self.db.rows(
            "SELECT id,name,color FROM folders ORDER BY sort,id",
            &[],
            |r| Folder {
                id: r.int(0),
                name: r.text(1),
                color: r.text(2),
            },
        )
    }

    pub fn add_folder(&self, name: &str, color: &str) -> R<i64> {
        self.db.run("INSERT INTO folders(name,color,sort) VALUES(?1,?2,(SELECT COALESCE(MAX(sort),0)+1 FROM folders))", vals![name, color])?;
        Ok(self.db.last_id())
    }

    pub fn edit_folder(&self, f: &Folder) -> R<()> {
        self.db
            .run(
                "UPDATE folders SET name=?2,color=?3 WHERE id=?1",
                vals![f.id, &f.name, &f.color],
            )
            .map(|_| ())
    }

    /// The clips inside go back to the history.
    pub fn delete_folder(&self, id: i64) -> R<()> {
        self.db
            .run("UPDATE clips SET folder=NULL WHERE folder=?1", vals![id])?;
        self.db
            .run("DELETE FROM folders WHERE id=?1", vals![id])
            .map(|_| ())
    }

    /// Text clips and folders as JSON (pictures stay out to keep the file small).
    pub fn export(&self) -> R<String> {
        let folders = self.folders()?;
        let clips = self
            .list()?
            .into_iter()
            .filter(|c| c.kind != Kind::Image)
            .map(|c| BackupClip {
                kind: c.kind,
                folder: c
                    .folder
                    .and_then(|id| folders.iter().find(|f| f.id == id))
                    .map(|f| f.name.clone()),
                title: c.title,
                text: c.text,
                app: c.app,
                created: c.created,
                pinned: c.pinned,
            })
            .collect();
        Ok(serde_json::to_string_pretty(&Backup {
            format: "pastehistory-backup-1".into(),
            folders,
            clips,
        })
        .unwrap_or_default())
    }

    pub fn import(&self, json: &str) -> Result<usize, String> {
        let b: Backup = serde_json::from_str(json)
            .map_err(|_| "That file isn't a Clipboard backup".to_string())?;
        if b.format != "pastehistory-backup-1" {
            return Err("That backup comes from a newer version".into());
        }
        self.transaction(|_| {
            let mut n = 0;
            let mut have = self.folders()?;
            for f in &b.folders {
                if !have.iter().any(|x| x.name == f.name) {
                    let id = self.add_folder(&f.name, &f.color)?;
                    have.push(Folder { id, ..f.clone() });
                }
            }
            for c in b.clips.iter().rev() {
                let files = if c.kind == Kind::Files {
                    c.text.lines().map(String::from).collect()
                } else {
                    vec![]
                };
                let id = self.add(
                    &Content {
                        text: c.text.clone(),
                        files,
                        ..Default::default()
                    },
                    &c.app,
                )?;
                if !c.title.is_empty() {
                    self.set_title(id, &c.title)?;
                }
                if c.pinned {
                    self.set_pinned(id, true)?;
                }
                if let Some(f) = c
                    .folder
                    .as_ref()
                    .and_then(|n| have.iter().find(|x| &x.name == n))
                {
                    self.set_folder(id, Some(f.id))?;
                }
                n += 1;
            }
            Ok(n)
        })
        .map_err(|e| e.to_string())
    }

    /// Sample clips for the preview picture; never touches the real history.
    pub fn fill_sample(&self) {
        let t = now();
        let place = |id: i64, ago: i64, pin: bool, folder: Option<i64>, title: &str| {
            let _ = self.db.run(
                "UPDATE clips SET used=?2*1000,created=?2,pinned=?3,folder=?4,title=?5 WHERE id=?1",
                vals![id, t - ago, pin, folder, title],
            );
        };
        let work = self.add_folder("Work replies", "#5B8CFF").ok();
        let code = self.add_folder("Code snippets", "#3CCB9B").ok();
        let _ = self.add_folder("Addresses", "#F2A65A");
        let items = [
            Sample {
                text: "Test server\nuser: demo\npassword: not-a-real-one-42",
                app: "Notepad",
                ago: 6400,
                pinned: false,
                folder: None,
                title: "",
            },
            Sample {
                text: "cargo build --release && cargo test",
                app: "Terminal",
                ago: 5200,
                pinned: false,
                folder: code,
                title: "",
            },
            Sample {
                text: "SELECT name, total\nFROM invoices\nWHERE paid = 0\nORDER BY total DESC;",
                app: "Code",
                ago: 4100,
                pinned: false,
                folder: code,
                title: "Unpaid invoices",
            },
            Sample {
                text: "Hi,\n\nthank you for your message. I have received the files and will come back to you by Friday.\n\nKind regards",
                app: "Outlook",
                ago: 3600,
                pinned: true,
                folder: work,
                title: "Received, reply by Friday",
            },
            Sample {
                text: "{\n  \"city\": \"Example Town\",\n  \"population\": 48200,\n  \"twinned\": true,\n  \"parks\": [\"North\", \"Riverside\"]\n}",
                app: "Code",
                ago: 2900,
                pinned: false,
                folder: None,
                title: "",
            },
            Sample {
                text: "#E8618C",
                app: "Figma",
                ago: 2400,
                pinned: false,
                folder: None,
                title: "",
            },
            Sample {
                text: "Room 4.12, second floor, entrance from the courtyard",
                app: "Teams",
                ago: 1900,
                pinned: false,
                folder: None,
                title: "",
            },
            Sample {
                text: "https://www.rust-lang.org/learn",
                app: "Firefox",
                ago: 1260,
                pinned: false,
                folder: None,
                title: "",
            },
            Sample {
                text: "fn greet(name: &str) -> String {\n    format!(\"Hello, {name}!\")\n}",
                app: "Code",
                ago: 780,
                pinned: false,
                folder: None,
                title: "",
            },
            Sample {
                text: "#3CCB9B",
                app: "Figma",
                ago: 500,
                pinned: false,
                folder: None,
                title: "",
            },
            Sample {
                text: "Meeting notes\n• Move the launch to the 14th\n• Ask for the new contract\n• Book the large room",
                app: "OneNote",
                ago: 200,
                pinned: true,
                folder: None,
                title: "",
            },
            Sample {
                text: "The quarterly report is ready for review. Please add your comments before Thursday noon so the final version can go out on time.",
                app: "Word",
                ago: 40,
                pinned: false,
                folder: None,
                title: "",
            },
        ];
        for x in items {
            if let Ok(id) = self.add(
                &Content {
                    text: x.text.into(),
                    ..Default::default()
                },
                x.app,
            ) {
                place(id, x.ago, x.pinned, x.folder, x.title);
            }
        }
        let img = image::RgbImage::from_fn(960, 540, |x, y| {
            let (u, v) = (x as f32 / 960.0, y as f32 / 540.0);
            let hill = 0.62 + 0.10 * (u * 7.0).sin() + 0.04 * (u * 17.0).sin();
            let sun = (((u - 0.72) * 1.78).powi(2) + (v - 0.32).powi(2)).sqrt();
            if v > hill {
                image::Rgb([
                    (24.0 + 30.0 * u) as u8,
                    (50.0 + 40.0 * (1.0 - v)) as u8,
                    (92.0 + 30.0 * u) as u8,
                ])
            } else if sun < 0.09 {
                image::Rgb([255, 226, 170])
            } else {
                let g = (1.0 - (sun * 1.6).min(1.0)) * 70.0;
                image::Rgb([
                    (70.0 + 150.0 * v + g).min(255.0) as u8,
                    (90.0 + 70.0 * v + g * 0.6).min(255.0) as u8,
                    (170.0 - 10.0 * v) as u8,
                ])
            }
        });
        let mut out = std::io::Cursor::new(Vec::new());
        if img.write_to(&mut out, image::ImageFormat::Png).is_ok()
            && let Ok(id) = self.add(
                &Content {
                    png: Some(out.into_inner()),
                    ..Default::default()
                },
                "Snipping Tool",
            )
        {
            place(id, 320, false, None, "");
        }
        let files = vec![
            "D:\\Reports\\Budget 2026.xlsx".to_string(),
            "D:\\Reports\\Summary.docx".to_string(),
        ];
        if let Ok(id) = self.add(
            &Content {
                files,
                ..Default::default()
            },
            "Explorer",
        ) {
            place(id, 3000, false, None, "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Content {
        Content {
            text: s.into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_kind_is_recognised_from_the_text() {
        assert_eq!(detect("https://example.com/a"), Kind::Link);
        assert_eq!(detect("see https://example.com"), Kind::Text);
        assert_eq!(detect("#abc"), Kind::Color);
        assert_eq!(detect("rgb(1, 2, 3)"), Kind::Color);
        assert_eq!(detect("#hello"), Kind::Text);
        assert_eq!(detect("#é1"), Kind::Text);
        assert_eq!(parse_color("#FF0080"), Some([255, 0, 128]));
    }

    #[test]
    fn the_same_content_moves_up_and_edits_stay() {
        let s = Store::memory().unwrap();
        let a = s.add(&text("one"), "x").unwrap();
        let b = s.add(&text("two"), "x").unwrap();
        assert_eq!(s.list().unwrap()[0].id, b);
        assert_eq!(s.add(&text("one"), "x").unwrap(), a);
        let l = s.list().unwrap();
        assert_eq!((l.len(), l[0].id), (2, a));
        s.set_text(b, "https://x.y").unwrap();
        assert_eq!(
            s.list().unwrap().iter().find(|c| c.id == b).unwrap().kind,
            Kind::Link
        );
    }

    #[test]
    fn the_words_in_a_picture_are_kept_with_it_and_leave_it_a_picture() {
        let s = Store::memory().unwrap();
        s.fill_sample();
        let pic = |s: &Store| {
            let l = s.list().unwrap();
            l.into_iter().find(|c| c.kind == Kind::Image).unwrap()
        };
        let before = pic(&s);
        s.set_picture_text(before.id, "Invoice 42").unwrap();
        let after = pic(&s);
        assert_eq!(after.text, "Invoice 42");
        assert_eq!(after.headline(true), before.headline(true));
        let c = s.content(before.id).unwrap().unwrap();
        assert!(c.png.is_some());
        // Copying the same picture again finds the clip it already has.
        let again = Content {
            png: c.png,
            ..Default::default()
        };
        assert_eq!(s.add(&again, "x").unwrap(), before.id);
        // Only pictures take such words.
        let t = s.add(&text("one"), "x").unwrap();
        s.set_picture_text(t, "two").unwrap();
        assert_eq!(s.list().unwrap()[0].text, "one");
    }

    #[test]
    fn trimming_keeps_saved_clips() {
        let s = Store::memory().unwrap();
        let f = s.add_folder("F", "#fff").unwrap();
        let a = s.add(&text("keep pinned"), "").unwrap();
        let b = s.add(&text("keep folder"), "").unwrap();
        s.set_pinned(a, true).unwrap();
        s.set_folder(b, Some(f)).unwrap();
        for i in 0..30 {
            s.add(&text(&format!("n{i}")), "").unwrap();
        }
        s.trim(20, 0).unwrap();
        let l = s.list().unwrap();
        assert_eq!(l.len(), 22);
        assert_eq!(l[0].text, "n29");
        assert!(l.iter().any(|c| c.id == a) && l.iter().any(|c| c.id == b));
        assert_eq!(s.clear_history().unwrap(), 20);
        s.delete_folder(f).unwrap();
        assert_eq!(
            s.list().unwrap().iter().find(|c| c.id == b).unwrap().folder,
            None
        );
    }

    #[test]
    fn a_quick_slot_holds_one_clip_and_keeps_it_from_being_trimmed() {
        let s = Store::memory().unwrap();
        let a = s.add(&text("a"), "").unwrap();
        let b = s.add(&text("b"), "").unwrap();
        let slot = |id| {
            let l = s.list().unwrap();
            l.into_iter().find(|c| c.id == id).and_then(|c| c.slot)
        };
        s.set_slot(a, Some(0)).unwrap();
        s.set_slot(a, Some(3)).unwrap();
        assert_eq!((slot(a), slot(b)), (Some(3), None));
        s.set_slot(b, Some(3)).unwrap();
        assert_eq!((slot(a), slot(b)), (None, Some(3)));
        s.trim(0, 0).unwrap();
        assert_eq!(s.list().unwrap().len(), 1);
        assert_eq!(s.clear_history().unwrap(), 0);
        // SQLite hands the number of a deleted clip out again; its slot must not go with it.
        s.delete(b).unwrap();
        s.add(&text("c"), "").unwrap();
        let c = s.add(&text("d"), "").unwrap();
        assert_eq!((c, slot(c)), (b, None));
        s.set_slot(c, Some(1)).unwrap();
        s.set_slot(c, None).unwrap();
        assert_eq!(slot(c), None);
    }

    #[test]
    fn a_backup_restores_what_it_saved() {
        let s = Store::memory().unwrap();
        s.fill_sample();
        let j = s.export().unwrap();
        let d = Store::memory().unwrap();
        assert!(d.import(&j).unwrap() > 8);
        assert_eq!(d.folders().unwrap().len(), 3);
        let f = d.folders().unwrap()[0].id;
        assert!(
            d.list()
                .unwrap()
                .iter()
                .any(|c| c.folder == Some(f) && c.pinned)
        );
        assert!(d.import("{}").is_err());
    }

    /// A store in its own file, so the bytes on disk can be checked.
    fn on_disk(name: &str) -> (Store, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("pastehistory-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("clips.db");
        (Store::open(&path).unwrap(), path)
    }

    /// Everything SQLite has written: the file and its log.
    fn raw(path: &Path) -> Vec<u8> {
        let mut all = std::fs::read(path).unwrap_or_default();
        all.extend(std::fs::read(path.with_extension("db-wal")).unwrap_or_default());
        all
    }

    fn has(hay: &[u8], needle: &str) -> bool {
        hay.windows(needle.len()).any(|w| w == needle.as_bytes())
    }

    fn with_password(s: &mut Store, pw: &str) {
        s.protect_with_cost(Method::Password, Some(pw), vault::TEST_COST)
            .unwrap();
    }

    #[test]
    fn encrypted_clips_never_reach_the_file_in_plain_text() {
        let (mut s, path) = on_disk("plain");
        s.add(&text("before: hunter2-secret"), "KeePass.exe")
            .unwrap();
        with_password(&mut s, "pw");
        s.add(&text("after: swordfish-secret"), "Notepad.exe")
            .unwrap();
        let id = s.list().unwrap()[0].id;
        s.set_title(id, "title-secret").unwrap();
        drop(s);
        let bytes = raw(&path);
        for secret in [
            "hunter2-secret",
            "swordfish-secret",
            "title-secret",
            "KeePass",
            "Notepad",
        ] {
            assert!(!has(&bytes, secret), "{secret} is in the file");
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_password_store_opens_only_with_its_password() {
        let (mut s, path) = on_disk("reopen");
        let a = s.add(&text("alpha"), "app").unwrap();
        s.set_pinned(a, true).unwrap();
        with_password(&mut s, "right");
        drop(s);

        let mut s = Store::open(&path).unwrap();
        assert!(s.locked());
        assert!(s.list().is_err());
        assert_eq!(s.unlock("wrong"), Err(VaultError::WrongKey));
        assert!(s.locked());
        s.unlock("right").unwrap();
        let l = s.list().unwrap();
        assert_eq!(
            (l[0].text.as_str(), l[0].app.as_str(), l[0].pinned),
            ("alpha", "app", true)
        );
        drop(s);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn clips_copied_while_locked_wait_for_the_unlock() {
        let mut s = Store::memory().unwrap();
        with_password(&mut s, "pw");
        s.lock();
        assert_eq!(s.add(&text("while locked"), "x").unwrap(), 0);
        s.unlock("pw").unwrap();
        assert_eq!(s.list().unwrap()[0].text, "while locked");
    }

    #[test]
    fn duplicates_are_still_found_when_encrypted() {
        let mut s = Store::memory().unwrap();
        with_password(&mut s, "pw");
        let a = s.add(&text("same"), "x").unwrap();
        s.add(&text("other"), "x").unwrap();
        assert_eq!(s.add(&text("same"), "x").unwrap(), a);
        assert_eq!(s.list().unwrap().len(), 2);
    }

    #[test]
    fn turning_encryption_on_and_off_keeps_every_clip() {
        let mut s = Store::memory().unwrap();
        s.fill_sample();
        let before: Vec<_> = s
            .list()
            .unwrap()
            .iter()
            .map(|c| (c.id, c.text.clone(), c.title.clone()))
            .collect();
        let pics: Vec<_> = before.iter().map(|c| s.png(c.0)).collect();
        with_password(&mut s, "one");
        with_password(&mut s, "two");
        s.protect(Method::Windows, None).unwrap();
        s.protect(Method::Off, None).unwrap();
        let after: Vec<_> = s
            .list()
            .unwrap()
            .iter()
            .map(|c| (c.id, c.text.clone(), c.title.clone()))
            .collect();
        assert_eq!(before, after);
        let pics_after: Vec<_> = after.iter().map(|c| s.png(c.0)).collect();
        assert_eq!(pics, pics_after);
        assert_eq!(s.method(), Method::Off);
    }

    #[test]
    fn the_windows_account_unlocks_by_itself() {
        let (mut s, path) = on_disk("windows");
        s.add(&text("beta"), "").unwrap();
        s.protect(Method::Windows, None).unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert!(!s.locked());
        assert_eq!(s.list().unwrap()[0].text, "beta");
        drop(s);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_remembered_key_unlocks_without_the_password() {
        let mut s = Store::memory().unwrap();
        with_password(&mut s, "pw");
        s.add(&text("gamma"), "").unwrap();
        let kept = s.remember().unwrap();
        s.lock();
        s.unlock_remembered(&kept).unwrap();
        assert_eq!(s.list().unwrap()[0].text, "gamma");
    }
}
