//! B9: build.sh (and the scripts/ helpers) must carry the executable bit in
//! git — README documents `./build.sh`, and a fresh clone checked out 644,
//! failing with "Permission denied" on every platform.

#[test]
#[cfg(unix)]
fn build_scripts_are_executable() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "build.sh",
        "scripts/build-linux.sh",
        "scripts/build-macos.sh",
        "scripts/package.sh",
    ] {
        let p = root.join(rel);
        let mode = std::fs::metadata(&p)
            .unwrap_or_else(|_| panic!("{rel} must exist"))
            .permissions()
            .mode();
        assert!(
            mode & 0o111 != 0,
            "{rel} must be executable (git mode 100755); got {mode:o}"
        );
    }
}

/// Guard the git index mode itself (a local chmod without
/// `git update-index --chmod=+x` would pass the filesystem test above but
/// still check out 644 on a fresh clone).
#[test]
#[cfg(unix)]
fn build_scripts_executable_in_git_index() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::process::Command::new("git")
        .args(["ls-files", "-s", "build.sh", "scripts/package.sh"])
        .current_dir(root)
        .output()
        .expect("git ls-files");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.lines().all(|l| l.starts_with("100755")),
        "build.sh and scripts/package.sh must be 100755 in the git index:\n{text}"
    );
}
