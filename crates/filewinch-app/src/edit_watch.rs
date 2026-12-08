//! Opening remote files: download to the cache, open in their app (or the chosen editor),
//! and with "Edit", watch the copy and upload each save.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use filewinch_core::{Caps, Entry, Error, ErrorKind, RPath, Remote, WriteSink};

use crate::hub::Inbox;
use crate::pane::Source;
use crate::transfers::engine::{ConflictPolicy, Job, Op};
use crate::transfers::model::Purpose;
use crate::ui::{Tone, Ui};

#[derive(Clone, Debug, PartialEq)]
pub enum EditState {
    Downloading,
    /// Open in its app; saves upload.
    Watching,
    Uploading,
    /// Opened for viewing only.
    Opened,
    Failed(String),
}

pub struct Edit {
    pub id: u64,
    pub session: u64,
    pub label: String,
    pub remote: Arc<dyn Remote>,
    pub path: RPath,
    pub local: PathBuf,
    pub watch: bool,
    pub state: EditState,
    /// A save landed while an upload was running: upload again after it.
    pub dirty: bool,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Edits {
    pub list: Vec<Edit>,
}

impl Edits {
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Edit> {
        self.list.iter_mut().find(|e| e.id == id)
    }
    pub fn watching(&self) -> impl Iterator<Item = &Edit> {
        self.list.iter().filter(|e| e.watch)
    }
}

impl Drop for Edit {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// `<what>` in Filewinch's cache folder: `~/Library/Caches/app.xpdt.filewinch` on macOS,
/// `%LOCALAPPDATA%\Filewinch\Cache` on Windows (the package's `LocalCache\Filewinch` in the Store
/// build), `$XDG_CACHE_HOME/filewinch` on Linux (the
/// system temp folder if there's no home folder at all).
pub fn cache_dir(what: &str) -> PathBuf {
    filewinch_os::dirs::Dirs::current().map_or_else(|| std::env::temp_dir().join(filewinch_os::APP_ID), |d| d.cache).join(what)
}

/// Where `<dir>/<remote path>` is on disk. Each part of the server's path is mapped the way the
/// local backend maps a download's name, so on Windows a name such as `a\b` or `C:` stays one
/// name inside `dir`.
pub fn cache_path(dir: &Path, remote: &RPath) -> PathBuf {
    filewinch_local::local_path(&filewinch_local::rpath(dir).join(remote.as_str().trim_start_matches('/')))
}

/// A name for this launch of Filewinch, random and the same for its whole run. Cache copies
/// kept under it (drag-out staging, previews) are never mistaken for copies an earlier launch
/// made, whose session numbers restart at 1 and may belong to another server.
pub fn launch_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        use std::hash::{BuildHasher, Hasher};
        // A fresh RandomState is keyed from the OS random number generator.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u32(std::process::id());
        format!("{:016x}", h.finish())
    })
}

/// This computer's disk as the source of an edit's upload, reporting no permissions: the
/// cached copy is private (0600), and a save replaces the file's contents on the server while
/// leaving its permissions there as they were.
struct SavedCopy(Arc<dyn Remote>);

impl Remote for SavedCopy {
    fn caps(&self) -> Caps {
        Caps { permissions: false, ..self.0.caps() }
    }
    fn home(&self) -> filewinch_core::Result<RPath> {
        self.0.home()
    }
    fn list(&self, dir: &RPath) -> filewinch_core::Result<Vec<Entry>> {
        self.0.list(dir)
    }
    fn stat(&self, path: &RPath) -> filewinch_core::Result<Entry> {
        self.0.stat(path)
    }
    fn read(&self, path: &RPath, offset: u64) -> filewinch_core::Result<Box<dyn std::io::Read + Send>> {
        self.0.read(path, offset)
    }
    fn write(&self, path: &RPath, offset: u64, size: Option<u64>) -> filewinch_core::Result<Box<dyn WriteSink>> {
        self.0.write(path, offset, size)
    }
    fn mkdir(&self, path: &RPath) -> filewinch_core::Result<()> {
        self.0.mkdir(path)
    }
    fn rename(&self, from: &RPath, to: &RPath) -> filewinch_core::Result<()> {
        self.0.rename(from, to)
    }
    fn remove_file(&self, path: &RPath) -> filewinch_core::Result<()> {
        self.0.remove_file(path)
    }
    fn remove_dir(&self, path: &RPath) -> filewinch_core::Result<()> {
        self.0.remove_dir(path)
    }
    fn is_local_disk(&self) -> bool {
        self.0.is_local_disk()
    }
}

/// Opens `file` in its default app, or in `editor` (the external-editor setting: an app name
/// on macOS, a command or program path on Windows and Linux).
pub fn open_with(file: &Path, editor: Option<&str>) -> filewinch_core::Result<()> {
    filewinch_os::launch::open_file(file, editor).map_err(|e| {
        let name = file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        Error::new(ErrorKind::Other, format!("Couldn't open “{name}”.")).with_detail(e)
    })
}

fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let md = std::fs::metadata(p).ok()?;
    Some((md.modified().ok()?, md.len()))
}

/// Polls `file` once a second; posts `changed(id)` when a save settles (same stamp twice).
fn watch(file: PathBuf, id: u64, inbox: Inbox, stop: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("filewinch-edit-watch".into())
        .spawn(move || {
            let mut last = stamp(&file);
            let mut pending: Option<(SystemTime, u64)> = None;
            while !stop.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(800));
                let now = stamp(&file);
                if now.is_none() {
                    continue; // editors that save by replacing the file leave a gap
                }
                match pending {
                    Some(p) if Some(p) == now => {
                        pending = None;
                        last = now;
                        inbox.post(move |ui| ui.edit_saved(id));
                    }
                    _ if now != last => pending = now,
                    _ => pending = None,
                }
            }
        })
        .ok();
}

impl Ui {
    pub fn start_remote_open(&mut self, src: &Source, path: &RPath, watch: bool) {
        let id = self.next_id();
        let dir = cache_dir("open").join(format!("{}-{id}", src.session));
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.notify(Tone::Error, "Couldn't make room in the cache to open the file.", Some(format!("{}: {e}", dir.display())));
            return;
        }
        // Where the local backend saves it: on Windows a name it refuses gets its substitute.
        let local = filewinch_local::local_path(&filewinch_local::rpath(&dir).join(path.name()));
        self.edits.list.push(Edit {
            id,
            session: src.session,
            label: src.label.clone(),
            remote: src.remote.clone(),
            path: path.clone(),
            local,
            watch,
            state: EditState::Downloading,
            dirty: false,
            stop: Arc::new(AtomicBool::new(false)),
        });
        let job = Job {
            op: Op::Copy,
            src: src.remote.clone(),
            src_paths: vec![path.clone()],
            dst: Some(Source::local().remote),
            dst_dir: Some(filewinch_local::rpath(&dir)),
            conflict: ConflictPolicy::Overwrite,
            label: format!("Opening “{}”", path.name()),
            delete_shared_contents: false,
        };
        self.enqueue(job, Purpose::Open { edit: id }, Vec::new());
    }

    pub fn edit_downloaded(&mut self, id: u64, ok: bool) {
        let editor = self.prefs.editor.clone();
        let inbox = self.inbox.clone();
        let Some(e) = self.edits.get_mut(id) else { return };
        if !ok {
            e.state = EditState::Failed("The download failed; see Transfers.".into());
            return;
        }
        e.state = if e.watch { EditState::Watching } else { EditState::Opened };
        let (file, watch_it, stop) = (e.local.clone(), e.watch, e.stop.clone());
        let editor = if watch_it { editor } else { None };
        let opened = file.clone();
        // The server's permissions never reach the opened copy: a copy that stayed executable
        // would run as a program when opened.
        let open = move || -> filewinch_core::Result<()> {
            filewinch_local::make_private(&opened).map_err(|e| {
                let name = opened.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                Error::new(ErrorKind::Other, format!("Couldn't open “{name}”: its copy in the cache couldn't be made private.")).with_detail(e)
            })?;
            open_with(&opened, editor.as_deref())
        };
        self.run(open, move |ui, res| match res {
            Ok(()) if watch_it => watch(file, id, inbox, stop),
            Ok(()) => {}
            Err(err) => {
                if let Some(e) = ui.edits.get_mut(id) {
                    e.state = EditState::Failed(err.message.clone());
                }
                ui.notify_error(&err);
            }
        });
    }

    /// The watched copy was saved: upload it (or queue another upload after the running one).
    pub fn edit_saved(&mut self, id: u64) {
        let Some(e) = self.edits.get_mut(id) else { return };
        match e.state {
            EditState::Uploading => {
                e.dirty = true;
                return;
            }
            EditState::Watching | EditState::Failed(_) => {}
            _ => return,
        }
        e.state = EditState::Uploading;
        e.dirty = false;
        let (remote, path, local, label) = (e.remote.clone(), e.path.clone(), e.local.clone(), e.label.clone());
        let Some(dir) = path.parent() else { return };
        let session = e.session;
        let job = Job {
            op: Op::Copy,
            src: Arc::new(SavedCopy(Source::local().remote)),
            src_paths: vec![filewinch_local::rpath(&local)],
            dst: Some(remote),
            dst_dir: Some(dir.clone()),
            conflict: ConflictPolicy::Overwrite,
            label: format!("Saving “{}” to {label}", path.name()),
            delete_shared_contents: false,
        };
        self.enqueue(job, Purpose::EditUpload { edit: id }, vec![(session, dir)]);
    }

    pub fn edit_uploaded(&mut self, id: u64, ok: bool) {
        let Some(e) = self.edits.get_mut(id) else { return };
        let name = e.path.name().to_owned();
        if ok {
            e.state = EditState::Watching;
            if std::mem::take(&mut e.dirty) {
                self.edit_saved(id);
            }
        } else {
            e.state = EditState::Failed(format!("“{name}” wasn't saved to the server. Save again to retry."));
            self.notify(Tone::Error, format!("Your changes to “{name}” weren't uploaded."), Some("Save the file again to retry, or see Transfers.".into()));
        }
    }

    pub fn stop_edit(&mut self, id: u64) {
        self.edits.list.retain(|e| e.id != id);
    }
}
