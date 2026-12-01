//! What a server's file becomes on this computer: never setuid, setgid or sticky, never
//! writable by the group or others, and marked as downloaded. Uploads and copies between two
//! places on this computer keep their permissions as before.

mod common;

use common::*;
use filewinch_core::{RPath, Remote};
use filewinch_engine::*;
use std::sync::Arc;
use std::time::SystemTime;

fn copy(src: &Arc<dyn Remote>, paths: &[&str], dst: &Arc<dyn Remote>, dir: &str) -> Job {
    Job {
        op: Op::Copy,
        src: src.clone(),
        src_paths: paths.iter().map(|p| RPath::new(p)).collect(),
        dst: Some(dst.clone()),
        dst_dir: Some(RPath::new(dir)),
        conflict: ConflictPolicy::Overwrite,
        label: "test".into(),
        delete_shared_contents: false,
    }
}

/// A server holding `files` (name, mode) under `/srv`.
fn server(files: &[(&str, u32)]) -> Arc<dyn Remote> {
    let m = Mem::new(full_caps());
    m.mkdirs("/srv");
    for (name, mode) in files {
        let node = Node::File { data: name.as_bytes().to_vec(), mtime: SystemTime::now(), mode: *mode };
        m.nodes.lock().unwrap().insert(RPath::new(&format!("/srv/{name}")), node);
    }
    Arc::new(MemRemote(m))
}

fn local_disk(name: &str) -> (std::path::PathBuf, Arc<Disk>) {
    let dir = scratch(name);
    let mut disk = Disk::new(&dir);
    disk.local_disk = true;
    (dir, Arc::new(disk))
}

#[cfg(unix)]
fn mode_of(p: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o7777
}

#[cfg(unix)]
#[test]
fn downloads_drop_special_bits_and_write_for_others() {
    let src = server(&[("setuid", 0o4755), ("setgid", 0o2777), ("shared", 0o0666), ("sticky", 0o1775), ("script", 0o755)]);
    let (dir, disk) = local_disk("download-modes");
    let dst: Arc<dyn Remote> = disk.clone();
    let mut h = Harness::new(cfg());
    let paths = ["/srv/setuid", "/srv/setgid", "/srv/shared", "/srv/sticky", "/srv/script"];
    let id = h.engine.enqueue(copy(&src, &paths, &dst, "/"));
    assert_done(&h.wait(id));
    for (name, want) in [("setuid", 0o755), ("setgid", 0o755), ("shared", 0o644), ("sticky", 0o755), ("script", 0o755)] {
        assert_eq!(mode_of(&dir.join(name)), want, "{name}: {:o}", mode_of(&dir.join(name)));
    }
}

#[cfg(unix)]
#[test]
fn uploads_and_local_copies_keep_their_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, disk) = local_disk("upload-modes");
    std::fs::write(dir.join("shared.sh"), b"#!/bin/sh\n").unwrap();
    std::fs::set_permissions(dir.join("shared.sh"), std::fs::Permissions::from_mode(0o4775)).unwrap();
    let local: Arc<dyn Remote> = disk.clone();

    // Upload: the server gets the file's own bits, as before.
    let m = Mem::new(full_caps());
    m.mkdirs("/up");
    let srv: Arc<dyn Remote> = Arc::new(MemRemote(m.clone()));
    let mut h = Harness::new(cfg());
    let id = h.engine.enqueue(copy(&local, &["/shared.sh"], &srv, "/up"));
    assert_done(&h.wait(id));
    assert_eq!(srv.stat(&RPath::new("/up/shared.sh")).unwrap().mode, Some(0o4775));

    // Between two places on this computer: unchanged, and not marked as downloaded.
    let (dir2, disk2) = local_disk("local-copy-modes");
    let other: Arc<dyn Remote> = disk2.clone();
    let id = h.engine.enqueue(copy(&local, &["/shared.sh"], &other, "/"));
    assert_done(&h.wait(id));
    assert_eq!(mode_of(&dir2.join("shared.sh")), 0o4775);
    assert!(disk2.marked.lock().unwrap().is_empty());
}

#[test]
fn downloads_are_marked_and_local_copies_are_not() {
    let src = server(&[("a.txt", 0o644), ("b.txt", 0o644)]);
    let (dir, disk) = local_disk("download-marks");
    let dst: Arc<dyn Remote> = disk.clone();
    let mut h = Harness::new(cfg());
    let id = h.engine.enqueue(copy(&src, &["/srv/a.txt", "/srv/b.txt"], &dst, "/"));
    assert_done(&h.wait(id));
    let mut marked = disk.marked.lock().unwrap().clone();
    marked.sort();
    assert_eq!(marked, [RPath::new("/a.txt"), RPath::new("/b.txt")]);
    assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"a.txt");

    // A copy from this computer to this computer isn't a download.
    let (_dir2, disk2) = local_disk("local-marks");
    let other: Arc<dyn Remote> = disk2.clone();
    let id = h.engine.enqueue(copy(&dst, &["/a.txt"], &other, "/"));
    assert_done(&h.wait(id));
    assert!(disk2.marked.lock().unwrap().is_empty());
}
