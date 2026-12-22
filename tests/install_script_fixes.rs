//! Regression guards for the installer-script defects found in the
//! 2026-12-21/22 four-VM lifecycle test round (notes/ report B1/B2/B10/B12/O4).
//! Content-verification pattern per AGENTS.md (shell scripts are tested by
//! asserting the fixed strings are present).

use std::fs;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(name: &str) -> String {
    fs::read_to_string(root().join(name)).unwrap_or_else(|_| panic!("{name} must exist"))
}

/// B1: the EXIT trap runs in global scope where the function-local `tmp_dir`
/// does not exist; under `set -u` the unguarded expansion aborted every
/// online install with exit 1 AFTER a successful install.
#[test]
fn b1_exit_trap_tolerates_unset_tmp_dir() {
    let s = read("install.sh");
    assert!(
        s.contains("trap 'rm -rf \"${tmp_dir:-}\"' EXIT"),
        "install.sh EXIT trap must use ${{tmp_dir:-}} (B1: unbound variable abort)"
    );
    assert!(
        !s.contains("trap 'rm -rf \"$tmp_dir\"' EXIT"),
        "the unguarded trap form must not come back"
    );
}

/// B2: macOS 15+ AMFI SIGKILLs downloaded linker-signed binaries even after
/// quarantine is cleared; install.sh must re-sign adhoc after installing.
#[test]
fn b2_install_resigns_macos_binary() {
    let s = read("install.sh");
    assert!(
        s.contains("resign_macos_binary()"),
        "install.sh must define resign_macos_binary (B2)"
    );
    assert!(
        s.contains("codesign --force --sign -"),
        "resign must use codesign --force --sign -"
    );
    assert!(
        s.contains("resign_macos_binary \"/usr/local/bin/${BINARY_NAME}\" \"${INSTALL_DIR}/${BINARY_NAME}\""),
        "resign must run on both install targets after clear_quarantine"
    );
}

/// B2: refresh failure during install must be surfaced, not swallowed
/// (it was the silent symptom of the AMFI kill).
#[test]
fn b2_refresh_failure_is_surfaced() {
    let s = read("install.sh");
    assert!(
        !s.contains("\"$nvm_bin\" refresh >/dev/null 2>&1 || true"),
        "refresh failure must not be silently swallowed"
    );
    assert!(
        s.contains("nvm refresh failed"),
        "install.sh must warn when nvm refresh fails"
    );
}

/// B10: uninstall rc-cleanup must also remove the completion fragments that
/// carry no nvm.rust path (`autoload -Uz _nvm`, `# NVM Rust`, `# nvm-rs`).
#[test]
fn b10_shell_cleanup_covers_completion_fragments() {
    let sh = read("install.sh");
    assert!(
        sh.contains("nvm\\.rust|nvm\\.sh|nvm-rs|NVM_HOME|_nvm|NVM Rust"),
        "install.sh clean_shell_config must strip _nvm / NVM Rust fragments"
    );
    let ps = read("install.ps1");
    assert!(
        ps.contains("nvm\\.rust|nvm\\.sh|nvm-rs|NVM_HOME|_nvm|NVM Rust"),
        "install.ps1 Clean-ShellConfig must strip the same fragments"
    );
}

/// O4: reinstall must not append duplicate completion blocks when an older
/// uninstall left marker/autoload fragments behind.
#[test]
fn o4_completion_install_strips_stale_fragments() {
    let s = read("install.sh");
    assert!(
        s.contains("grep -Ev '^# nvm-rs completion|^autoload -Uz _nvm'"),
        "install_completion must strip stale fragments before appending (O4)"
    );
}

/// B12 (ps1 side): both uninstall paths must clean nvm entries from the
/// user PATH, not just the profile.
#[test]
fn b12_ps1_uninstall_cleans_user_path() {
    // install.ps1 checks out CRLF on Windows — normalize before counting.
    let s = read("install.ps1").replace(char::from(13), "");
    assert!(
        s.contains("function Clean-UserPath"),
        "install.ps1 must define Clean-UserPath (B12)"
    );
    assert_eq!(
        s.matches("    Clean-UserPath\n").count(),
        2,
        "Clean-UserPath must be called from both Uninstall-Self and Uninstall-All"
    );
    assert!(
        s.contains("[Environment]::SetEnvironmentVariable('PATH',$np,'User')"),
        "Clean-UserPath must write the filtered user PATH back"
    );
}
