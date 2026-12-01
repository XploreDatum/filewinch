//! A server chooses the names in its listings. One that isn't a single path component ("..",
//! "a/b", "/abs", "") must never lead a download or a sync outside its destination folder: the
//! item fails (or becomes a sync conflict) and its siblings still transfer.

mod common;

use common::*;
use filewinch_core::{Caps, Entry, EntryKind, ErrorKind, RPath, Remote, Result, WriteSink};
use filewinch_engine::*;
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Arc, Mutex};

/// A remote whose listings also hold `extra` entries, as a malicious server would send them:
/// the name is whatever it likes, the path is what an unchecked join makes of it.
struct Hostile {
    inner: MemRemote,
    extra: Mutex<BTreeMap<RPath, Vec<Entry>>>,
}

impl Hostile {
    fn new(m: &Arc<Mem>) -> Hostile {
        Hostile { inner: MemRemote(m.clone()), extra: Mutex::new(BTreeMap::new()) }
    }

    /// Lists `name` in `dir`, standing for the existing item at `path`.
    fn add(&self, dir: &str, name: &str, kind: EntryKind, path: &str) {
        let mut e = self.inner.stat(&RPath::new(path)).unwrap();
        e.name = name.into();
        if kind == EntryKind::Symlink {
            e.link_target = Some(path.into());
        }
        e.kind = kind;
        self.extra.lock().unwrap().entry(RPath::new(dir)).or_default().push(e);
    }
}

impl Remote for Hostile {
    fn caps(&self) -> Caps {
        self.inner.caps()
    }
    fn home(&self) -> Result<RPath> {
        self.inner.home()
    }
    fn list(&self, dir: &RPath) -> Result<Vec<Entry>> {
        let mut out = self.inner.list(dir)?;
        out.extend(self.extra.lock().unwrap().get(dir).cloned().unwrap_or_default());
        Ok(out)
    }
    fn stat(&self, path: &RPath) -> Result<Entry> {
        self.inner.stat(path)
    }
    fn read(&self, path: &RPath, offset: u64) -> Result<Box<dyn Read + Send>> {
        self.inner.read(path, offset)
    }
    fn write(&self, path: &RPath, offset: u64, size: Option<u64>) -> Result<Box<dyn WriteSink>> {
        self.inner.write(path, offset, size)
    }
    fn mkdir(&self, path: &RPath) -> Result<()> {
        self.inner.mkdir(path)
    }
    fn rename(&self, from: &RPath, to: &RPath) -> Result<()> {
        self.inner.rename(from, to)
    }
    fn remove_file(&self, path: &RPath) -> Result<()> {
        self.inner.remove_file(path)
    }
    fn remove_dir(&self, path: &RPath) -> Result<()> {
        self.inner.remove_dir(path)
    }
}

/// The names a hostile listing of `dir` carries, each standing for a real item outside `dir`
/// (so an unchecked engine would read it and write it somewhere outside the destination).
const HOSTILE: &[(&str, EntryKind)] = &[
    ("../escape", EntryKind::File),
    ("a/../../escape2", EntryKind::File),
    ("..", EntryKind::File),
    (".", EntryKind::File),
    ("/abs", EntryKind::File),
    ("", EntryKind::File),
    ("bad\0name", EntryKind::File),
    ("../evil", EntryKind::Dir),
    ("../link", EntryKind::Symlink),
];

/// A server folder `<dir>` with two ordinary items and every [`HOSTILE`] name.
fn hostile_server(dir: &str) -> (Arc<Mem>, Arc<Hostile>) {
    let m = Mem::new(full_caps());
    m.put(&format!("{dir}/ok.txt"), b"fine");
    m.put(&format!("{dir}/sub/inner.txt"), b"also fine");
    m.put("/outside/escape", b"payload");
    m.put("/outside/evil/payload.txt", b"payload");
    let h = Arc::new(Hostile::new(&m));
    for (name, kind) in HOSTILE {
        let target = if *kind == EntryKind::Dir { "/outside/evil" } else { "/outside/escape" };
        h.add(dir, name, *kind, target);
    }
    (m, h)
}

fn paths(tree: Vec<(String, Option<Vec<u8>>)>) -> Vec<String> {
    tree.into_iter().map(|(p, _)| p).collect()
}

#[test]
fn a_download_never_writes_outside_its_folder() {
    let (_srv, src) = hostile_server("/site/folder");
    let src: Arc<dyn Remote> = src;
    let dst_mem = Mem::new(full_caps());
    dst_mem.mkdirs("/dst");
    let dst: Arc<dyn Remote> = Arc::new(MemRemote(dst_mem.clone()));

    let mut h = Harness::new(cfg());
    let job = Job {
        op: Op::Copy,
        src: src.clone(),
        src_paths: vec![RPath::new("/site/folder")],
        dst: Some(dst),
        dst_dir: Some(RPath::new("/dst")),
        conflict: ConflictPolicy::Overwrite,
        label: "test".into(),
        delete_shared_contents: false,
    };
    let id = h.engine.enqueue(job);
    let st = h.wait(id);

    // Only the ordinary items arrived, all inside the destination folder.
    assert_eq!(paths(dst_mem.tree("/")), ["dst", "dst/folder", "dst/folder/ok.txt", "dst/folder/sub", "dst/folder/sub/inner.txt"]);
    assert_eq!(dst_mem.get("/dst/folder/sub/inner.txt").as_deref(), Some(&b"also fine"[..]));

    // Each hostile item failed with a clear reason; nothing else did.
    let failures = h.failures(id);
    assert_eq!(failures.len(), HOSTILE.len(), "{failures:#?}");
    for (path, err) in &failures {
        assert_eq!(err.kind, ErrorKind::InvalidPath, "{path}: {err}");
        assert!(err.message.contains("isn't a valid name"), "{err}");
    }
    assert!(matches!(st, JobState::Failed(_)), "{st:?}");
}

#[test]
fn sync_never_plans_or_applies_anything_outside_the_synced_folders() {
    let (_srv, a) = hostile_server("/A");
    let a: Arc<dyn Remote> = a;
    let b_mem = Mem::new(full_caps());
    b_mem.mkdirs("/B");
    let b: Arc<dyn Remote> = Arc::new(MemRemote(b_mem.clone()));

    let plan = compare(&*a, &RPath::new("/A"), &*b, &RPath::new("/B"), &SyncOptions::default()).unwrap();
    let rels: Vec<&str> = plan.actions.iter().map(|x| x.rel.as_str()).collect();
    assert_eq!(rels, ["ok.txt", "sub"]);
    assert_eq!(plan.conflicts.len(), HOSTILE.len(), "{:#?}", plan.conflicts);
    assert!(plan.conflicts.iter().all(|c| c.reason.contains("isn't a valid name")), "{:#?}", plan.conflicts);

    let mut h = Harness::new(cfg());
    for job in apply(&plan, a.clone(), b.clone()) {
        let id = h.engine.enqueue(job);
        assert_done(&h.wait(id));
    }
    assert_eq!(paths(b_mem.tree("/")), ["B", "B/ok.txt", "B/sub", "B/sub/inner.txt"]);
}

#[test]
fn sync_never_deletes_outside_the_synced_folders() {
    // Deleting orphans on a server whose listing names items outside the synced folder.
    let a_mem = Mem::new(full_caps());
    a_mem.mkdirs("/A");
    let a: Arc<dyn Remote> = Arc::new(MemRemote(a_mem.clone()));
    let (b_mem, b) = hostile_server("/B");
    let b: Arc<dyn Remote> = b;
    b_mem.put("/B/orphan.txt", b"o");

    let opts = SyncOptions { delete_orphans: true, ..SyncOptions::default() };
    let plan = compare(&*a, &RPath::new("/A"), &*b, &RPath::new("/B"), &opts).unwrap();
    let deletes: Vec<&str> = plan.actions.iter().filter(|x| x.kind == SyncActionKind::DeleteInB).map(|x| x.rel.as_str()).collect();
    assert_eq!(deletes, ["ok.txt", "orphan.txt", "sub"]);

    let mut h = Harness::new(cfg());
    for job in apply(&plan, a.clone(), b.clone()) {
        let id = h.engine.enqueue(job);
        assert_done(&h.wait(id));
    }
    assert!(b_mem.exists("/outside/escape") && b_mem.exists("/outside/evil/payload.txt"));
    assert_eq!(paths(b_mem.tree("/B")), Vec::<String>::new());
}

#[test]
fn apply_drops_a_relative_path_that_leaves_the_synced_folders() {
    let (a_mem, b_mem) = (Mem::new(full_caps()), Mem::new(full_caps()));
    let (a, b): (Arc<dyn Remote>, Arc<dyn Remote>) = (Arc::new(MemRemote(a_mem)), Arc::new(MemRemote(b_mem)));
    let act = |kind, rel: &str| SyncAction { kind, rel: rel.into(), is_dir: false, size: Some(1) };
    let plan = SyncPlan {
        a_dir: RPath::new("/A"),
        b_dir: RPath::new("/B"),
        actions: vec![
            act(SyncActionKind::CopyBToA, "../../etc/x"),
            act(SyncActionKind::CopyBToA, "sub/../../x"),
            act(SyncActionKind::DeleteInA, ".."),
            act(SyncActionKind::CopyBToA, "sub/fine.txt"),
        ],
        conflicts: Vec::new(),
    };
    let jobs = apply(&plan, a, b);
    assert_eq!(jobs.len(), 1, "{jobs:#?}");
    assert_eq!(jobs[0].src_paths, [RPath::new("/B/sub/fine.txt")]);
    assert_eq!(jobs[0].dst_dir, Some(RPath::new("/A/sub")));
}
