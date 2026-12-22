use anyhow::Result;
use scraper::{Html, Selector};
use sha2::Digest;
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use sysinfo::System;

use crate::i18n::{format_t, T};
use crate::proxy::build_listing_client;

pub const URI: &str = "https://nodejs.org/dist/";
// npmmirror's registry endpoint (registry.npmmirror.com/-/binary/node/) now
// 302-redirects to this CDN, which serves JSON listings instead of HTML
// autoindex. Point straight at the CDN and parse both formats (see
// parse_listing_body) so `nvm mirror taobao` works again.
pub const MIRROR_URI: &str = "https://cdn.npmmirror.com/binaries/node/";
pub const IOJS_URI: &str = "https://iojs.org/dist/";
/// The npm registry base URL. npm tarballs live here, distinct from the
/// Node.js binary mirror (`config.mirror` only mirrors `nodejs.org/dist/`).
/// The user's npm CLI uses the same registry by default (configurable via
/// `~/.npmrc`); nvm always hits this for the source-build npm fetch.
pub const NPM_REGISTRY: &str = "https://registry.npmjs.org";
pub const R_NVM_PATH: &str = ".nvm.rust";
pub const CONFIG_FILE: &str = "config.json";
pub const ALIAS_FILE: &str = "alias.json";
pub const CACHE_DIR: &str = "cache";

/// The platform PATH separator (`:` on Unix, `;` on Windows).
///
/// Centralised here so all PATH assembly goes through one constant —
/// when Windows support lands, flipping this is a single change.
pub const PATH_SEP: &str = if cfg!(windows) { ";" } else { ":" };

/// Prepend a bin directory to the current `PATH`, returning the new value.
///
/// This replaces the `format!("{}:{}", dir, env::var("PATH"))` pattern that
/// was duplicated across commands.rs and corepack.rs. Centralising it also
/// makes the eventual Windows `;` fix a one-line change.
pub fn prepend_to_path(bin_dir: &std::path::Path) -> String {
    format!(
        "{}{}{}",
        bin_dir.display(),
        PATH_SEP,
        env::var("PATH").unwrap_or_default()
    )
}

/// Resolve the directory holding a version's executables.
///
/// On Unix, Node.js tarballs extract `node`/`npm`/... into a `bin/`
/// subdirectory of the version dir. On Windows, the `.7z`/`.zip` archive
/// extracts `node.exe`/`npm.cmd`/... directly into the version dir root
/// (there is no `bin/` subdirectory). Routing every `version_dir.join("bin")`
/// through this helper makes the same code path work on both layouts —
/// previously ~20 call sites hardcoded `join("bin")`, which silently pointed
/// at a non-existent directory on Windows and broke every `nvm use`/`exec`/
///`which`/`corepack`/`reinstall-packages` invocation.
pub fn version_bin_dir(version_dir: &Path) -> PathBuf {
    if cfg!(windows) {
        version_dir.to_path_buf()
    } else {
        version_dir.join("bin")
    }
}

/// Resolve the on-disk path of an executable named `name` inside `bin_dir`,
/// accounting for Windows executable extensions.
///
/// On Unix this is simply `bin_dir.join(name)`. On Windows, Node.js ships
/// `node` as `node.exe` and `npm`/`npx`/`corepack` (and the corepack shims
/// pnpm/yarn/...) as `.cmd` wrappers — newer Node also ships `corepack.exe`.
/// Because the exact extension varies by tool and Node version, we probe the
/// candidate extensions in order (`.exe`, `.cmd`, then bare) and return the
/// first that exists on disk. If none exists we fall back to `.cmd` for the
/// known shim tools and `.exe` otherwise (the canonical Windows Node layout),
/// so both `Command::new(exe_path(...))` and `exe_path(...).exists()` behave
/// correctly whether the tool is installed or not.
pub fn exe_path(bin_dir: &Path, name: &str) -> PathBuf {
    if cfg!(not(windows)) {
        return bin_dir.join(name);
    }
    // First pass: return the first existing candidate. `.exe` is preferred
    // (the real binary) over `.cmd` (a shim that re-invokes node).
    for ext in &["exe", "cmd"] {
        let p = bin_dir.join(name).with_extension(ext);
        if p.exists() {
            return p;
        }
    }
    let bare = bin_dir.join(name);
    if bare.exists() {
        return bare;
    }
    // Nothing on disk: default to the canonical Windows extension so a
    // not-yet-installed path still carries a sensible filename in errors.
    let is_shim = matches!(
        name,
        "npm" | "npx" | "pnpm" | "pnpx" | "yarn" | "yarnpkg" | "corepack"
    );
    if is_shim {
        bin_dir.join(name).with_extension("cmd")
    } else {
        bin_dir.join(name).with_extension("exe")
    }
}

/// True if both paths point at the same file. Canonicalizes both sides
/// first — required on Windows, where `canonicalize()` adds a `\\?\` prefix
/// and casing may differ, so direct `PathBuf ==` never matches even for the
/// same file (that mismatch caused the upgrade self-copy sharing violation,
/// os error 32). Falls back to literal comparison if canonicalization fails.
#[cfg(any(windows, test))]
pub(crate) fn same_file_canonical(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Copy `src` over `dst` only when contents differ; returns true if a copy
/// happened. Size is checked first so an identical 20 MB binary is not
/// re-read byte-for-byte. Used to keep the Windows user-dir copy of
/// nvm.exe in sync without rewriting a file that may be locked.
#[cfg(any(windows, test))]
pub(crate) fn copy_if_different(src: &Path, dst: &Path) -> std::io::Result<bool> {
    let (sm, dm) = (fs::metadata(src)?, fs::metadata(dst)?);
    if sm.len() == dm.len() && fs::read(src)? == fs::read(dst)? {
        return Ok(false);
    }
    fs::copy(src, dst)?;
    Ok(true)
}

/// Get the user home directory cross-platform.
///
/// Windows does not set `HOME`; it uses `USERPROFILE` instead (e.g. `C:\Users\name`).
/// Returns "." as a last resort so callers never panic.
pub fn get_home_dir() -> String {
    for var in &["HOME", "USERPROFILE"] {
        if let Ok(val) = env::var(var) {
            if !val.is_empty() {
                return val;
            }
        }
    }
    ".".to_string()
}

/// Whether nvm-rust supports the given `std::env::consts::OS` value.
///
/// Split out of [`os_check`] because `std::env::consts::OS` is a compile-time
/// constant, so the unsupported branch is otherwise unreachable from a test
/// running on any supported platform.
pub fn is_supported_os(os: &str) -> bool {
    matches!(os, "linux" | "windows" | "macos")
}

/// Reject unsupported operating systems.
///
/// Returns `Result` instead of calling `process::exit(1)`: an early exit skips
/// destructors, which would leak the nvm file lock and any `.swap-pending`
/// recovery marker and leave the next invocation in a stale state.
pub fn os_check() -> Result<()> {
    if is_supported_os(std::env::consts::OS) {
        return Ok(());
    }
    // `std::env::consts::OS` is a compile-time constant ("linux", "windows",
    // "macos") and is stable across distros — unlike `System::name()` which
    // in sysinfo 0.32 returns the distro name ("Ubuntu", "Debian", …) read
    // from /etc/os-release, not the OS family. Use the constant for the
    // support check and `System::name()` only for the error message.
    let os_name = System::name().unwrap_or_default();
    anyhow::bail!(format_t("unsupported_os", std::slice::from_ref(&os_name)))
}

/// Get NVM directory, NVM_DIR env var takes priority
pub fn get_nvm_dir() -> PathBuf {
    if let Ok(dir) = env::var("NVM_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    PathBuf::from(get_home_dir()).join(R_NVM_PATH)
}

pub fn ensure_nvm_dir() -> Result<()> {
    // `create_dir_all` is idempotent: it treats "already exists" as success.
    // The previous `if !dir.exists() { create_dir_all }` guard was both
    // redundant and racy (TOCTOU) — another process could remove the
    // directory between the `exists()` check and the create, or create it
    // between the check succeeding and the create being skipped (harmless).
    // Calling `create_dir_all` unconditionally closes that window.
    fs::create_dir_all(get_nvm_dir())?;
    Ok(())
}

pub fn get_cache_dir() -> PathBuf {
    get_nvm_dir().join(CACHE_DIR)
}

pub fn ensure_cache_dir() -> Result<()> {
    // See `ensure_nvm_dir` for why we don't pre-check `exists()`.
    fs::create_dir_all(get_cache_dir())?;
    Ok(())
}

// Per-process cache of `get_tags` results, keyed by URL. A single
// `nvm install` / `nvm ls-remote` invocation calls `get_tags(base_url)`
// from 4+ different sites (resolve_version, get_latest_version,
// get_latest_lts_version, listing, config alias resolution). Each call
// previously re-fetched the same ~100KB HTML index page and re-parsed it;
// the page does not change mid-process, so caching by URL saves N-1 fetches.
lazy_static::lazy_static! {
    static ref TAGS_CACHE: std::sync::Mutex<std::collections::HashMap<String, Vec<String>>> =
        std::sync::Mutex::new(std::collections::HashMap::new());
}

/// Parse a mirror directory listing. nodejs.org serves nginx-style HTML
/// autoindex (`<pre><a href="v20.0.0/">`); JSON mirrors (npmmirror CDN)
/// serve either an array of release objects (`{"version":"v20.0.0",...}`,
/// the root index) or an array of file entries (`{"name":"node-...tar.xz"}`
/// or plain strings). Support all three so one resolver works everywhere.
pub(crate) fn parse_listing_body(body: &str) -> Vec<String> {
    let trimmed = body.trim_start();
    if trimmed.starts_with('[') {
        if let Ok(serde_json::Value::Array(arr)) =
            serde_json::from_str::<serde_json::Value>(trimmed)
        {
            let mut tags = Vec::new();
            for entry in arr {
                match &entry {
                    serde_json::Value::String(s) => tags.push(s.clone()),
                    serde_json::Value::Object(o) => {
                        if let Some(serde_json::Value::String(name)) = o.get("name") {
                            tags.push(name.clone());
                        } else if let Some(serde_json::Value::String(ver)) = o.get("version") {
                            tags.push(format!("{}/", ver));
                        }
                    }
                    _ => {}
                }
            }
            return tags;
        }
    }
    let fragment = Html::parse_document(body);
    match Selector::parse("body pre a") {
        Ok(selector) => fragment
            .select(&selector)
            .map(|element| element.inner_html())
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Fetch `{u}index.json` as text (mirror-root fallback for JSON CDNs).
fn fetch_index_json_at(u: &str) -> Result<String> {
    let client = build_listing_client();
    let resp = client
        .get(format!("{}index.json", u))
        .send()
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    if !resp.status().is_success() {
        anyhow::bail!(
            "{}",
            format_t("index_http_error", &[resp.status().to_string()])
        );
    }
    resp.text().map_err(|e| anyhow::anyhow!("{}", e))
}

pub fn get_tags(u: &str) -> Result<Vec<String>> {
    // Cache hit: return a clone. The Vec is ~600 short strings; cloning is
    // negligible vs. a network fetch + HTML parse. Only successes are cached
    // (below), so a cache hit is always a previously-verified result.
    if let Ok(guard) = TAGS_CACHE.lock() {
        if let Some(cached) = guard.get(u) {
            return Ok(cached.clone());
        }
    }

    let client = build_listing_client();
    let response = client.get(u).send().map_err(|e| {
        anyhow::anyhow!(
            "{}",
            format_t("fetch_versions_failed", &[format!("{} ({})", u, e)])
        )
    })?;

    let body = if response.status().is_success() {
        response.text_with_charset("utf-8").map_err(|e| {
            anyhow::anyhow!(
                "{}",
                format_t("fetch_versions_failed", &[format!("{} ({})", u, e)])
            )
        })?
    } else {
        String::new()
    };

    let mut tags = parse_listing_body(&body);
    // JSON mirrors (npmmirror CDN) serve no directory listing at all — the
    // root 404s but exposes index.json. Synthesize directory tags from it.
    if tags.is_empty() {
        if let Ok(idx_body) = fetch_index_json_at(u) {
            tags = parse_listing_body(&idx_body);
        }
    }
    if tags.is_empty() {
        anyhow::bail!(
            "{}",
            format_t("fetch_versions_failed", &[format!("{} (no listing)", u)])
        );
    }
    // Cache the successful result (not failures — a transient network error
    // or HTTP non-2xx shouldn't persist for the process lifetime, since the
    // user may retry after fixing connectivity).
    if let Ok(mut guard) = TAGS_CACHE.lock() {
        guard.insert(u.to_string(), tags.clone());
    }
    Ok(tags)
}

// Per-process cache of `fetch_lts_codename_map` results, keyed by
// `base_url`. `lts_codename_to_major_with_remote` is called from listing
// and install paths, and `config` also fetches the map for alias
// resolution — without caching, a single `nvm ls-remote` fetches
// `index.json` twice. The data is immutable for the process lifetime.
lazy_static::lazy_static! {
    static ref LTS_CODENAME_MAP_CACHE: std::sync::Mutex<
        std::collections::HashMap<String, std::collections::BTreeMap<String, u32>>,
    > = std::sync::Mutex::new(std::collections::HashMap::new());
}

/// Fetch `index.json` from the Node.js mirror and extract the LTS
/// codename → major version map.
///
/// `index.json` is an array of release objects; each LTS release has
/// `"lts": "<Codename>"` (capitalised, e.g. `"Krypton"`) while non-LTS
/// releases have `"lts": false`. We walk the array once, recording the
/// highest major seen for each codename (a codename spans a whole major
/// line, so every release in that line reports the same codename; taking
/// the max is defensive in case of malformed entries).
///
/// Returns an empty map on any network/parse failure — callers merge this
/// with the hardcoded fallback in `utils`/`config`, so a fetch error just
/// means "use the shipped table" (which is always correct for past LTS
/// lines and only lags behind a brand-new line until the next release).
pub fn fetch_lts_codename_map(base_url: &str) -> std::collections::BTreeMap<String, u32> {
    if let Ok(guard) = LTS_CODENAME_MAP_CACHE.lock() {
        if let Some(cached) = guard.get(base_url) {
            return cached.clone();
        }
    }

    let index_url = format!("{}index.json", base_url);
    let client = build_listing_client();
    let mut map = std::collections::BTreeMap::new();

    let resp = match client.get(&index_url).send() {
        Ok(r) if r.status().is_success() => r,
        _ => return map,
    };
    let text = match resp.text() {
        Ok(t) => t,
        Err(_) => return map,
    };
    let json = match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(v) => v,
        Err(_) => return map,
    };
    let arr = match json.as_array() {
        Some(a) => a,
        None => return map,
    };

    for entry in arr {
        // `"lts": false` (bool) for non-LTS; `"lts": "Krypton"` (string) for LTS.
        let codename = match entry.get("lts").and_then(|v| v.as_str()) {
            Some(c) => c,
            None => continue, // false or missing
        };
        let ver = match entry.get("version").and_then(|v| v.as_str()) {
            Some(v) => v,
            None => continue,
        };
        // "v24.18.0" → major 24
        let major = ver
            .trim_start_matches('v')
            .split('.')
            .next()
            .and_then(|m| m.parse::<u32>().ok());
        if let Some(maj) = major {
            let key = codename.to_lowercase();
            let entry_major = map.entry(key).or_insert(0);
            if maj > *entry_major {
                *entry_major = maj;
            }
        }
    }
    // Cache only on the success path (all `match` guards above passed). The
    // early `return map` branches return an empty map on failure and skip
    // this insert, so a transient fetch error doesn't persist for the
    // process lifetime.
    if let Ok(mut guard) = LTS_CODENAME_MAP_CACHE.lock() {
        guard.insert(base_url.to_string(), map.clone());
    }
    map
}

/// Fetch the `SHASUMS256.txt` for `version` from `base_url` exactly once as
/// raw bytes.
///
/// Both [`verify_checksum`] and [`verify_gpg_signature`] need this file: the
/// checksum step parses it to find the expected hash, and the GPG step writes
/// it to a temp file to check the detached `.sig` against it. Previously each
/// function fetched its own copy, so a single `nvm install` downloaded
/// `SHASUMS256.txt` twice. Fetching once here and passing the bytes to both
/// halves the metadata requests and guarantees both checks run against the
/// *same* bytes (so a mirror reformatting the file between requests can't
/// cause a checksum-pass / signature-fail mismatch).
///
/// Uses raw `bytes()` (not `text()`) so the GPG path gets the exact octets
/// the `.sig` was produced over — `text()` would UTF-8 decode and could
/// normalise line endings, invalidating the signature.
pub fn fetch_shasums(base_url: &str, version: &str) -> Result<Vec<u8>> {
    let sums_url = format!("{}{}/SHASUMS256.txt", base_url, version);
    let client = build_listing_client();
    let response = client
        .get(&sums_url)
        .send()
        .map_err(|e| anyhow::anyhow!("{}: {}", T("checksum_failed_abort"), e))?;
    if !response.status().is_success() {
        anyhow::bail!("{}: HTTP {}", T("checksum_failed_abort"), response.status());
    }
    response
        .bytes()
        .map_err(|e| anyhow::anyhow!("{}: {}", T("checksum_failed_abort"), e))
        .map(|b| b.to_vec())
}

/// Verify downloaded file against a pre-fetched `SHASUMS256.txt` body.
///
/// `sums_bytes` is the raw body returned by [`fetch_shasums`]; it is shared
/// with [`verify_gpg_signature`] so the file is downloaded only once per
/// install.
///
/// Returns `Ok(())` only when `archive_name` is listed in the sums AND its
/// SHA-256 matches the local file. Any other outcome — malformed body,
/// archive not listed, hash mismatch — is an `Err`. This is a hard security
/// boundary: a previous version returned `Ok(false)` for all of these and
/// the caller merely printed "skipped" before extracting the tarball, which
/// let a MITM drop the SHASUMS256.txt request (404) and ship a tampered
/// tarball unchallenged. Callers that genuinely want to skip must do so
/// explicitly (e.g. `--offline`).
pub fn verify_checksum(
    file_path: &std::path::Path,
    archive_name: &str,
    sums_bytes: &[u8],
) -> Result<()> {
    // SHASUMS256.txt is ASCII; from_utf8 is lossless for well-formed sums
    // files. If a mirror somehow served non-UTF-8, that's itself a red flag
    // we want to surface as an error rather than silently mis-parsing.
    let body = std::str::from_utf8(sums_bytes).map_err(|e| {
        anyhow::anyhow!(
            "{}: SHASUMS256.txt is not valid UTF-8: {e}",
            T("checksum_failed_abort")
        )
    })?;

    for line in body.lines() {
        if line.contains(archive_name) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 && parts[1] == archive_name {
                let expected = parts[0];
                let mut file = fs::File::open(file_path)?;
                let mut hasher = sha2::Sha256::new();
                std::io::copy(&mut file, &mut hasher)?;
                let actual = format!("{:x}", hasher.finalize());
                if actual != expected {
                    anyhow::bail!(
                        "{}: {} (expected {}, got {})",
                        T("checksum_failed_abort"),
                        archive_name,
                        expected,
                        actual
                    );
                }
                return Ok(());
            }
        }
    }

    anyhow::bail!(
        "{}: {} not listed in SHASUMS256.txt",
        T("checksum_failed_abort"),
        archive_name
    );
}

/// Node.js release team GPG key IDs used to verify `SHASUMS256.txt.sig`.
/// Mirrors the list nvm-sh imports; any present key is sufficient to verify
/// a release signature. The list is long on purpose so that older and newer
/// releases alike can be verified without a keyserver round-trip per release.
const NODEJS_RELEASE_KEY_IDS: &[&str] = &[
    "94AE36675C464D64BAFA68DD7434390BDBE9B9C5",
    "74F12602B6F1C4E913FAA37AD3A89613643B6201",
    "71DCFD284A79C3B38668286BC97EC7A07EDE3FC1",
    "8FCCA13FEF1D0C2E91008E09770F7A9A5AE15600",
    "C4F0DFFF4E3C283FDFCDFB08576E6C61A1A1B1FE",
    "DD8F2338BAE7501E3DD5AC78C273792F7D83545D",
    "B9AE9905FFD7803F25714661B63B535A4C206CA9",
    "77984A986EBC2AA786BC0F66B01FBB92821C587A",
    "890C08DB8579162FEE0DF9DB8BEAB4DFCF555EF4",
    "C82FA3AE1CBEDC6BE46B9360C43CEC45C17AB93C",
    // Node.js release key rotation (2026): signs current v20/v22/v24+ lines.
    "CC68F5A3106FF448322E48ED27F5E38D5B0A215F",
];

/// Keyservers tried (in order) when importing the Node.js release keys.
///
/// Uses `hkps://` (OpenPGP over HTTPS, port 443) rather than `hkp://`
/// (plaintext, port 80/11371). A plaintext keyserver fetch lets a network
/// attacker substitute a different key for the Node.js release key, which
/// would then "verify" a tampered SHASUMS256.txt — defeating the whole point
/// of the GPG check. `hkps://` authenticates the keyserver via TLS so the
/// key bytes can't be swapped in transit. Port 443 is also more
/// firewall-friendly than the classic HKP port 11371.
const NODEJS_KEYSERVERS: &[&str] = &[
    "hkps://keyserver.ubuntu.com",
    "hkps://keys.openpgp.org",
    "hkps://keyserver.pgp.com",
];

/// Outcome of a GPG signature verification attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpgStatus {
    Verified,
    SkippedNoGpg,
    SkippedOffline,
    SkippedDisabled,
    SkippedKeyImport,
    Failed,
}

/// Check whether the `gpg` binary is available on PATH and functional.
fn gpg_available() -> bool {
    Command::new("gpg")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Import the Node.js release signing keys into the user's keyring.
/// Returns `true` if the import command reported success (which is also the
/// case when the keys are already present). Best-effort: callers treat a
/// `false` result as "try verifying anyway, the keys may already be there".
/// Extract issuer key ids from `gpg --list-packets` output. Handles both the
/// v4 fingerprint subpacket ("issuer fpr v4 <40 hex>") and the legacy key-id
/// subpacket ("issuer key ID <16 hex>").
fn parse_issuer_key_ids(list_packets_output: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for line in list_packets_output.lines() {
        if let Some(pos) = line.find("issuer fpr v4 ") {
            let rest = &line[pos + "issuer fpr v4 ".len()..];
            let id: String = rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            if id.len() == 40 {
                ids.push(id);
            }
        } else if let Some(pos) = line.find("issuer key ID ") {
            let rest = &line[pos + "issuer key ID ".len()..];
            let id: String = rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            if id.len() == 16 {
                ids.push(id);
            }
        }
    }
    ids.sort();
    ids.dedup();
    ids
}

/// Fetch the exact key(s) that issued a signature, straight from the packet.
/// Survives release-key rotation without a binary update.
fn import_issuer_keys(sig_path: &Path) -> bool {
    let out = match Command::new("gpg")
        .env("LC_ALL", "C")
        .arg("--batch")
        .arg("--list-packets")
        .arg(sig_path)
        .output()
    {
        Ok(o) => o,
        Err(_) => return false,
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let ids = parse_issuer_key_ids(&text);
    if ids.is_empty() {
        return false;
    }
    for keyserver in NODEJS_KEYSERVERS {
        let status = Command::new("gpg")
            .env("LC_ALL", "C")
            .arg("--batch")
            .arg("--keyserver")
            .arg(keyserver)
            .arg("--keyserver-options")
            .arg("timeout=30")
            .arg("--recv-keys")
            .args(&ids)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Ok(s) = status {
            if s.success() {
                return true;
            }
        }
    }
    false
}

fn import_nodejs_release_keys() -> bool {
    for keyserver in NODEJS_KEYSERVERS {
        let status = Command::new("gpg")
            // Force English messages: the missing-key detection below matches
            // "No public key", and a localized gpg (e.g. zh_CN "缺少公钥")
            // would otherwise be misclassified as a tampered signature.
            .env("LC_ALL", "C")
            .arg("--batch")
            .arg("--keyserver")
            .arg(keyserver)
            // Cap each keyserver operation at 30s so an unresponsive
            // keyserver doesn't stall `nvm install` for minutes.
            .arg("--keyserver-options")
            .arg("timeout=30")
            .arg("--recv-keys")
            .args(NODEJS_RELEASE_KEY_IDS)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Ok(s) = status {
            if s.success() {
                return true;
            }
        }
    }
    false
}

/// Verify the GPG signature of `SHASUMS256.txt` for a Node.js release.
///
/// Downloads only `SHASUMS256.txt.sig` — the `SHASUMS256.txt` body itself
/// is passed in via `sums_bytes` (already fetched once by [`fetch_shasums`]
/// and shared with [`verify_checksum`], so a single install no longer
/// downloads the sums file twice). Imports the Node.js release team's
/// public key on demand and runs `gpg --verify`.
///
/// This is an additional trust layer on top of the SHA-256 checksum: it
/// defeats an attacker who replaces both the tarball and `SHASUMS256.txt`.
///
/// Returns `Ok(SkippedNoGpg)` only when the `gpg` binary is missing — the
/// caller may continue in that case (checksum verification still ran). A
/// `SkippedKeyImport` status means the signing key is unavailable (import
/// failed / key rotation): the signature was NOT verified, but the checksum
/// passed, so the caller warns and continues (B7 policy — same treatment as
/// `SkippedNoGpg`). `Failed` means gpg ran and
/// explicitly rejected the signature. Any network/HTTP failure fetching
/// `.sig` is an `Err` — a previous version returned `SkippedNoSig` for
/// those, which let a MITM drop the `.sig` request and ship an unsigned
/// (potentially tampered) `SHASUMS256.txt` unchallenged.
pub fn verify_gpg_signature(
    base_url: &str,
    version: &str,
    sums_bytes: &[u8],
    no_gpg_verify: bool,
    offline: bool,
) -> Result<GpgStatus> {
    if no_gpg_verify {
        return Ok(GpgStatus::SkippedDisabled);
    }
    if offline {
        return Ok(GpgStatus::SkippedOffline);
    }
    if !gpg_available() {
        return Ok(GpgStatus::SkippedNoGpg);
    }

    let sig_url = format!("{}{}/SHASUMS256.txt.sig", base_url, version);
    let client = build_listing_client();

    // Download the detached signature. A missing/unreachable `.sig` is a
    // hard failure — without it we cannot verify the authenticity of
    // SHASUMS256.txt, and silently continuing would let a MITM ship a
    // tampered sums file. Callers must pass `--no-gpg-verify` to bypass.
    let sig_resp = client
        .get(&sig_url)
        .send()
        .map_err(|e| anyhow::anyhow!("{}: {}", T("gpg_failed_abort"), e))?;
    if !sig_resp.status().is_success() {
        anyhow::bail!("{}: .sig HTTP {}", T("gpg_failed_abort"), sig_resp.status());
    }
    let sig_bytes = sig_resp
        .bytes()
        .map_err(|e| anyhow::anyhow!("{}: {}", T("gpg_failed_abort"), e))?
        .to_vec();

    // `sums_bytes` was already fetched once (shared with verify_checksum) —
    // reuse it instead of downloading SHASUMS256.txt a second time. Using
    // the same bytes for both checks also guarantees the checksum that
    // passed matches the file the signature covers.

    // Write both to randomly-named temp files. Using NamedTempFile (rather
    // than a predictable `nvm-rs-{pid}` name) prevents symlink attacks where
    // an attacker pre-creates a symlink at the predictable path pointing at a
    // victim file; our write would otherwise follow the symlink and clobber
    // it. NamedTempFile also removes the file on drop, so we don't need
    // manual cleanup.
    let tmp = std::env::temp_dir();
    let mut sig_file = tempfile::NamedTempFile::new_in(&tmp)?;
    sig_file.write_all(&sig_bytes)?;
    let mut sums_file = tempfile::NamedTempFile::new_in(&tmp)?;
    sums_file.write_all(sums_bytes)?;

    // Keep the temp files alive for the duration of `run_verify` (they're
    // moved in by closure capture and dropped — and thus removed — when
    // `run_verify` goes out of scope below).
    //
    // Pass the paths as `PathBuf` (AsRef<OsStr>) instead of
    // `to_string_lossy().to_string()`. `to_string_lossy` replaces non-UTF-8
    // bytes with U+FFFD, so a `TMPDIR` (or username inside it) containing
    // non-UTF-8 bytes on macOS/Linux would cause `gpg` to be invoked with a
    // wrong path and fail opaquely. `Command::arg` accepts `OsStr` natively.
    let sig_path = sig_file.path().to_path_buf();
    let sums_path = sums_file.path().to_path_buf();
    let run_verify = || {
        Command::new("gpg")
            // English stderr regardless of user locale (see import above).
            .env("LC_ALL", "C")
            .arg("--batch")
            .arg("--verify")
            .arg(&sig_path)
            .arg(&sums_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
    };

    // First attempt: keys may already be present in the keyring from a
    // previous run, avoiding a keyserver round-trip entirely.
    //
    // Spawn errors are propagated as `Err` rather than mapped to
    // `SkippedNoGpg`: we already passed the `gpg_available()` gate above, so
    // a spawn failure here means gpg vanished between the two calls, hit a
    // fork/resource limit, or otherwise failed in a way the user needs to
    // see — silently treating that as "gpg not installed" would mask real
    // failures and could let a tampered tarball through if the caller
    // ignored the returned status.
    let mut output = match run_verify() {
        Ok(o) if o.status.success() => return Ok(GpgStatus::Verified),
        Ok(o) => o,
        Err(e) => anyhow::bail!("{}: {}", T("gpg_failed_abort"), e),
    };

    // If verification failed purely because the public key is missing, try
    // importing the release keys once and retry. Distinguish a missing-key
    // failure from a genuine bad-signature failure so we don't report a
    // security failure for what is really a keyserver/network problem.
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let needs_keys = stderr.contains("No public key") || stderr.contains("public key not found");
    if needs_keys && import_nodejs_release_keys() {
        output = match run_verify() {
            Ok(o) => o,
            Err(e) => anyhow::bail!("{}: {}", T("gpg_failed_abort"), e),
        };
    }

    // Key-list rotation fallback: the hardcoded list can lag behind a new
    // Node.js release signing key. Read the actual issuer fingerprint out of
    // the signature packet and fetch that exact key, then retry once more.
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if (stderr.contains("No public key") || stderr.contains("public key not found"))
        && import_issuer_keys(&sig_path)
    {
        output = match run_verify() {
            Ok(o) => o,
            Err(e) => anyhow::bail!("{}: {}", T("gpg_failed_abort"), e),
        };
    }

    if output.status.success() {
        Ok(GpgStatus::Verified)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if stderr.contains("No public key") || stderr.contains("public key not found") {
            Ok(GpgStatus::SkippedKeyImport)
        } else {
            Ok(GpgStatus::Failed)
        }
    }
}

#[cfg(target_os = "windows")]
pub fn os_suffix() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "win-arm64.7z"
    } else {
        "win-x64.7z"
    }
}

#[cfg(target_os = "linux")]
pub fn os_suffix() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "linux-arm64.tar.xz"
    } else {
        "linux-x64.tar.xz"
    }
}

#[cfg(target_os = "macos")]
pub fn os_suffix() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "darwin-arm64.tar.xz"
    } else {
        "darwin-x64.tar.xz"
    }
}

// ---------------------------------------------------------------------------
// Test-only global mutex serializing all tests that read or write NVM_DIR
// ---------------------------------------------------------------------------

/// Process-global mutex serializing every test that touches the `NVM_DIR`
/// environment variable (reading it via `get_nvm_dir`/`get_cache_dir`, or
/// mutating it via `std::env::set_var`).
///
/// `std::env::set_var` is process-global and not thread-safe: cargo test runs
/// tests in parallel within the same binary, so two tests touching `NVM_DIR`
/// concurrently race — one test's `set_var` can land between another test's
/// `set_var` and its `get_cache_dir()` call, pointing the second test at the
/// wrong directory. The per-module mutexes that existed before
/// (`CACHE_TESTS_MUTEX`, `SHELL_CFG_TESTS_MUTEX`, `LOCK_TESTS_MUTEX`) only
/// serialized tests *within* one module; a download.rs test could still race
/// with a proxy.rs test.
///
/// This single mutex closes the cross-module gap. Every test that reads or
/// writes `NVM_DIR` acquires it for the duration of its env interaction.
#[cfg(test)]
pub(crate) static ENV_TESTS_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    // ---- B3: JSON-aware mirror listing parser ----

    #[test]
    fn parse_listing_html_autoindex() {
        let html = "<html><body><pre><a href=\"v20.20.2/\">v20.20.2/</a><a href=\"v22.0.0/\">v22.0.0/</a></pre></body></html>";
        let tags = super::parse_listing_body(html);
        assert!(tags.contains(&"v20.20.2/".to_string()));
        assert!(tags.contains(&"v22.0.0/".to_string()));
    }

    #[test]
    fn parse_listing_json_release_objects() {
        // npmmirror CDN root index: array of release objects
        let json = r#"[{"version":"v27.0.0","lts":false},{"version":"v24.18.0","lts":"Krypton"}]"#;
        let tags = super::parse_listing_body(json);
        assert_eq!(tags, vec!["v27.0.0/".to_string(), "v24.18.0/".to_string()]);
    }

    #[test]
    fn parse_listing_json_file_objects_and_strings() {
        let json =
            r#"[{"name":"node-v20.20.2-darwin-arm64.tar.xz","type":"file"},"SHASUMS256.txt"]"#;
        let tags = super::parse_listing_body(json);
        assert!(tags.contains(&"node-v20.20.2-darwin-arm64.tar.xz".to_string()));
        assert!(tags.contains(&"SHASUMS256.txt".to_string()));
    }

    #[test]
    fn parse_listing_garbage_is_empty() {
        assert!(super::parse_listing_body("not a listing").is_empty());
        assert!(super::parse_listing_body("[broken json").is_empty());
    }

    // ---- B7: issuer key extraction + rotated key present ----

    #[test]
    fn parse_issuer_fpr_and_keyid() {
        let out = ":signature packet: algo 1, keyid 27F5E38D5B0A215F\n\
                   hashed subpkt 33 len 21 (issuer fpr v4 CC68F5A3106FF448322E48ED27F5E38D5B0A215F)\n\
                   subpkt 16 len 8 (issuer key ID 27F5E38D5B0A215F)\n";
        let ids = super::parse_issuer_key_ids(out);
        assert!(ids.contains(&"CC68F5A3106FF448322E48ED27F5E38D5B0A215F".to_string()));
        assert!(ids.contains(&"27F5E38D5B0A215F".to_string()));
        assert_eq!(ids.len(), 2, "dedup + no junk: {ids:?}");
    }

    #[test]
    fn parse_issuer_empty_output() {
        assert!(super::parse_issuer_key_ids("").is_empty());
        assert!(super::parse_issuer_key_ids("issuer fpr v4 ZZZZ").is_empty());
    }

    #[test]
    fn release_key_list_contains_rotated_2026_key() {
        assert!(
            super::NODEJS_RELEASE_KEY_IDS.contains(&"CC68F5A3106FF448322E48ED27F5E38D5B0A215F"),
            "the 2026 rotated release signing key must be in the list (B7)"
        );
    }

    use super::*;

    #[test]
    fn test_uris_defined() {
        assert!(!URI.is_empty());
        assert!(!MIRROR_URI.is_empty());
        assert!(!IOJS_URI.is_empty());
        assert!(URI.starts_with("https://"));
        assert!(IOJS_URI.starts_with("https://"));
    }

    #[test]
    fn test_os_suffix_not_empty() {
        let suffix = os_suffix();
        assert!(!suffix.is_empty());
        assert!(suffix.contains("linux") || suffix.contains("darwin") || suffix.contains("win"));
    }

    #[test]
    fn test_is_supported_os_accepts_three_targets() {
        assert!(is_supported_os("linux"));
        assert!(is_supported_os("windows"));
        assert!(is_supported_os("macos"));
    }

    #[test]
    fn test_is_supported_os_rejects_other_platforms() {
        // Other values `std::env::consts::OS` can take on tier-3/unsupported
        // targets, plus the empty and mis-cased forms. `os_check` used to
        // `process::exit(1)` on these, skipping destructors entirely.
        for os in [
            "freebsd",
            "netbsd",
            "openbsd",
            "dragonfly",
            "android",
            "ios",
            "solaris",
            "illumos",
            "fuchsia",
            "redox",
            "",
            "Windows",
            "MacOS",
            "LINUX",
        ] {
            assert!(!is_supported_os(os), "{os:?} must not be supported");
        }
    }

    #[test]
    fn test_os_check_succeeds_on_current_platform() {
        // CI runs this on Ubuntu, Windows and macOS, all of which
        // `is_supported_os` accepts, so the call must return Ok rather than
        // aborting the process.
        assert!(is_supported_os(std::env::consts::OS));
        assert!(os_check().is_ok());
    }

    #[test]
    fn test_cache_dir() {
        let cache = get_cache_dir();
        // Should end with cache dir name
        assert!(cache.to_string_lossy().ends_with("cache"));
    }

    #[test]
    fn test_version_bin_dir_platform_layout() {
        // Locks the per-platform Node.js install layout: `bin/` subdir on
        // Unix, version dir root on Windows. A regression here would silently
        // point every Command::new(node_path) at a non-existent directory on
        // the wrong platform.
        let version_dir = Path::new("/tmp/nvm/v20.0.0");
        let bin = version_bin_dir(version_dir);
        if cfg!(windows) {
            assert_eq!(bin, version_dir);
        } else {
            assert_eq!(bin, version_dir.join("bin"));
        }
    }

    #[test]
    fn test_exe_path_unix_is_bare_join() {
        // On Unix, exe_path must return exactly bin_dir.join(name) — no
        // extension probing. This is the contract every Unix call site
        // relied on before the Windows helper was introduced.
        if cfg!(not(windows)) {
            let bin = Path::new("/tmp/nvm/v20.0.0/bin");
            assert_eq!(exe_path(bin, "node"), bin.join("node"));
            assert_eq!(exe_path(bin, "npm"), bin.join("npm"));
            assert_eq!(exe_path(bin, "corepack"), bin.join("corepack"));
        }
    }

    #[test]
    fn test_exe_path_windows_fallback_extensions() {
        // On Windows, when nothing exists on disk, exe_path must default to
        // `.cmd` for the known shim tools and `.exe` otherwise — so error
        // messages and existence checks carry a sensible filename.
        if cfg!(windows) {
            let bin = Path::new("C:\\nonexistent\\nvm\\v20.0.0");
            assert_eq!(exe_path(bin, "npm").file_name().unwrap(), "npm.cmd");
            assert_eq!(exe_path(bin, "pnpm").file_name().unwrap(), "pnpm.cmd");
            assert_eq!(exe_path(bin, "node").file_name().unwrap(), "node.exe");
        }
    }

    // --- verify_checksum -------------------------------------------------
    //
    // `verify_checksum` is the security gate that protects `nvm install`
    // from a tampered/mirrored tarball: it parses nodejs.org's
    // SHASUMS256.txt, locates the line for the downloaded archive, and
    // fails the install when the on-disk SHA-256 does not match. A
    // regression here would either let a malicious archive through (false
    // Ok) or break every install (false Err), so the four paths below are
    // pinned: good match, hash mismatch, archive absent from the sums
    // file, and a malformed (non-UTF-8) sums file.

    fn write_temp_archive(content: &[u8]) -> std::path::PathBuf {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("node-v20.0.0-linux-x64.tar.gz");
        std::fs::write(&path, content).unwrap();
        // `tempdir()` cleans up on drop; we keep the dir alive by leaking it
        // for the test's lifetime. Tests are short-lived, so the leak is
        // acceptable and avoids fighting the borrow checker over a returned
        // TempDir.
        std::mem::forget(dir);
        path
    }

    #[test]
    fn test_verify_checksum_ok() {
        let content = b"hello world\n";
        let path = write_temp_archive(content);
        let expected = format!("{:x}", sha2::Sha256::digest(content));
        let sums = format!("{}  node-v20.0.0-linux-x64.tar.gz\n", expected);
        assert!(verify_checksum(&path, "node-v20.0.0-linux-x64.tar.gz", sums.as_bytes()).is_ok());
    }

    #[test]
    fn test_verify_checksum_mismatch() {
        let path = write_temp_archive(b"hello world\n");
        // A syntactically valid 64-hex digest that does NOT match the file.
        let sums = "0000000000000000000000000000000000000000000000000000000000000000  node-v20.0.0-linux-x64.tar.gz\n";
        let err = verify_checksum(&path, "node-v20.0.0-linux-x64.tar.gz", sums.as_bytes())
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("expected"),
            "mismatch error should mention 'expected': {err}"
        );
    }

    #[test]
    fn test_verify_checksum_not_listed() {
        let path = write_temp_archive(b"hello world\n");
        // Sums file exists but lists a different archive entirely.
        let sums = "abcdef  some-other-archive.tar.gz\n";
        let err = verify_checksum(&path, "node-v20.0.0-linux-x64.tar.gz", sums.as_bytes())
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("not listed"),
            "absent-archive error should say 'not listed': {err}"
        );
    }

    #[test]
    fn test_verify_checksum_rejects_similar_name_substring() {
        // A sums line whose filename merely *contains* the requested archive
        // as a substring (the `.sig` of the same release) must NOT be
        // treated as a match. The parser requires `parts[1] == archive_name`
        // exactly, otherwise `nvm install v20.0.0` could verify against the
        // wrong line and pass on a tampered tarball.
        let path = write_temp_archive(b"hello world\n");
        let sums = "deadbeef  node-v20.0.0-linux-x64.tar.gz.sig\n";
        let err = verify_checksum(&path, "node-v20.0.0-linux-x64.tar.gz", sums.as_bytes())
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("not listed"),
            "substring-only filename must not match: {err}"
        );
    }

    #[test]
    fn test_verify_checksum_non_utf8_sums() {
        let path = write_temp_archive(b"hello world\n");
        // 0xFF is invalid as the first byte of a UTF-8 sequence.
        let err = verify_checksum(&path, "node-v20.0.0-linux-x64.tar.gz", &[0xFF, 0xFE])
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("UTF-8"),
            "non-UTF-8 sums should be rejected as such: {err}"
        );
    }

    // --- verify_gpg_signature (skip-path branches) -----------------------
    //
    // `verify_gpg_signature` is the security gate that protects `nvm install`
    // from a tampered SHASUMS256.txt. The function has several short-circuit
    // branches that must return the documented `GpgStatus` without touching
    // the network or invoking gpg; the three branches below are pure logic
    // and can be tested with zero external dependencies. The
    // network-dependent paths (download .sig, invoke gpg, import keys) are
    // not covered here because they require either a live mirror or a gpg
    // keyring, neither of which is safe to assume in CI.

    #[test]
    fn test_verify_gpg_signature_disabled_short_circuit() {
        // --no-gpg-verify must skip without inspecting any other input.
        let status = verify_gpg_signature("https://nodejs.org/dist/", "v20.0.0", b"", true, false)
            .expect("disabled path never errors");
        assert_eq!(status, GpgStatus::SkippedDisabled);
    }

    #[test]
    fn test_verify_gpg_signature_offline_short_circuit() {
        // --offline must skip without inspecting any other input. The
        // `no_gpg_verify=false` arg ensures the disabled branch is NOT the
        // one that short-circuits.
        let status = verify_gpg_signature("https://nodejs.org/dist/", "v20.0.0", b"", false, true)
            .expect("offline path never errors");
        assert_eq!(status, GpgStatus::SkippedOffline);
    }

    #[test]
    fn test_verify_gpg_signature_no_gpg_binary_short_circuit() {
        // When gpg is not on PATH, the function must return SkippedNoGpg
        // rather than Err — callers rely on this to continue with
        // checksum-only verification. gpg IS installed in most dev/CI
        // environments, so this test only asserts the documented behaviour
        // when gpg is actually absent; otherwise it's a no-op.
        if gpg_available() {
            // gpg is installed here; SkippedNoGpg can't be exercised
            // without mocking PATH. Skip rather than assert a false negative.
            return;
        }
        let status = verify_gpg_signature("https://nodejs.org/dist/", "v20.0.0", b"", false, false)
            .expect("no-gpg path never errors");
        assert_eq!(status, GpgStatus::SkippedNoGpg);
    }

    #[test]
    fn same_file_canonical_matches_same_and_different_files() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bin");
        let b = dir.path().join("b.bin");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"x").unwrap();

        // Same file, one side canonicalized (on Windows that adds a \\?\
        // prefix — the exact shape that broke direct PathBuf equality).
        assert!(same_file_canonical(&a, &a));
        assert!(same_file_canonical(&a.canonicalize().unwrap(), &a));
        // Different files with identical content are still different files.
        assert!(!same_file_canonical(&a, &b));
        // Missing file: falls back to literal comparison (not equal).
        assert!(!same_file_canonical(&a, &dir.path().join("missing.bin")));
    }

    #[test]
    fn copy_if_different_skips_identical_and_copies_changed() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.bin");
        let dst = dir.path().join("dst.bin");

        std::fs::write(&src, b"same-content").unwrap();
        std::fs::write(&dst, b"same-content").unwrap();
        assert!(
            !copy_if_different(&src, &dst).unwrap(),
            "identical = no copy"
        );

        std::fs::write(&src, b"new-content!").unwrap();
        assert!(copy_if_different(&src, &dst).unwrap(), "changed = copy");
        assert_eq!(std::fs::read(&dst).unwrap(), b"new-content!");

        // Same length, different bytes — must still copy.
        std::fs::write(&src, b"old-content?").unwrap();
        assert!(copy_if_different(&src, &dst).unwrap());
        assert_eq!(std::fs::read(&dst).unwrap(), b"old-content?");
    }

    // --- U-13: the GPG signature path over a real HTTP round-trip ------------
    //
    // The short-circuits above (`--no-gpg-verify`, `--offline`, no gpg binary)
    // all return before any I/O, so they say nothing about the part that
    // matters: fetching `SHASUMS256.txt.sig` and interpreting what
    // `gpg --verify` reports about it. These run against `crate::test_http` on
    // loopback with a stub `gpg` on PATH — no network, no keyring, no real
    // signatures.

    use crate::test_http::{Mode, RangeMode, TestServer};

    /// Isolates `NVM_DIR` so `build_listing_client()` cannot read the real
    /// `~/.nvm.rust/config.json`. Were the user running `nvm proxy on`, the
    /// client would otherwise try to route a loopback request through their
    /// proxy.
    ///
    /// Declare after the `ENV_TESTS_MUTEX` lock: construction mutates env, and
    /// locals drop in reverse declaration order, so lock-first is what restores
    /// `NVM_DIR` while the lock is still held.
    struct NvmDirGuard {
        saved: Option<std::ffi::OsString>,
        // Never read: held so its `Drop` does not delete the dir mid-test.
        _dir: tempfile::TempDir,
    }

    impl NvmDirGuard {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let saved = std::env::var_os("NVM_DIR");
            std::env::set_var("NVM_DIR", dir.path());
            Self { saved, _dir: dir }
        }
    }

    impl Drop for NvmDirGuard {
        fn drop(&mut self) {
            match self.saved.take() {
                Some(v) => std::env::set_var("NVM_DIR", v),
                None => std::env::remove_var("NVM_DIR"),
            }
        }
    }

    /// A stub `gpg` prepended to `PATH`.
    ///
    /// One script body serves every scenario: exit codes and the stderr text are
    /// read from files in the stub's own directory, so a test selects a
    /// behaviour by writing a file instead of generating a new script. stderr
    /// matters because the production code distinguishes "no public key" from
    /// "bad signature" by matching on it.
    ///
    /// `PATH` is *prepended to*, never cleared or filtered: blanking it would
    /// break every concurrently running test that spawns a process, and those
    /// tests have no reason to hold `ENV_TESTS_MUTEX` — the same process-global
    /// hazard that made `copy_if_different_…` flaky.
    struct GpgStub {
        dir: tempfile::TempDir,
        saved_path: Option<std::ffi::OsString>,
        saved_stub_dir: Option<std::ffi::OsString>,
    }

    impl GpgStub {
        #[cfg(unix)]
        const UNIX_BODY: &str = r#"D="$NVM_GPG_STUB_DIR"
printf '%s\n' "$*" >> "$D/calls.log"
case "$1" in
  --version) exit 0 ;;
esac
case "$2" in
  --verify)
    n=0
    [ -f "$D/verify.count" ] && n=$(cat "$D/verify.count")
    n=$((n+1))
    printf '%s' "$n" > "$D/verify.count"
    rc=$(cat "$D/verify.rc")
    if [ -f "$D/succeed_after_import" ] && [ "$n" -gt 1 ]; then rc=0; fi
    cat "$3" >> "$D/sig.txt" 2>/dev/null
    cat "$D/verify.err" >&2 2>/dev/null
    exit "$rc"
    ;;
  --keyserver)
    exit "$(cat "$D/recv.rc")"
    ;;
esac
exit 0
"#;

        /// Install the stub, or `None` where a stub cannot work.
        ///
        /// Returns `None` on Windows. Rust resolves a bare program name by
        /// walking `PATHEXT` on the **outside** and `PATH` on the inside, so
        /// `.EXE` is tried in every directory before `.CMD` is tried in any: a
        /// real `gpg.exe` further down `PATH` beats a `gpg.cmd` in the directory
        /// we prepended. Verified directly — with `probe.cmd` in the first
        /// `PATH` entry and `probe.exe` in the second, `Command::new("probe")`
        /// ran the `.exe`. Windows runners ship `gpg.exe` with Git for Windows,
        /// so the stub would never be reached and these tests would quietly run
        /// the real gpg against fabricated signatures.
        ///
        /// `verify_gpg_signature` has no `#[cfg(windows)]` branch, so the logic
        /// under test is identical on both; the Ubuntu and macOS legs cover it.
        fn install(verify_rc: u8, verify_stderr: &str, recv_rc: u8) -> Option<Self> {
            if cfg!(windows) {
                return None;
            }
            let dir = tempfile::tempdir().expect("tempdir");

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let path = dir.path().join("gpg");
                std::fs::write(&path, format!("#!/bin/sh\n{}", Self::UNIX_BODY))
                    .expect("write stub");
                // Without 0755 the spawn fails, `gpg_available()` reports "no
                // gpg", and every test below would silently exercise the
                // SkippedNoGpg short-circuit instead of the real path.
                let mut perms = std::fs::metadata(&path)
                    .expect("stub metadata")
                    .permissions();
                perms.set_mode(0o755);
                std::fs::set_permissions(&path, perms).expect("chmod stub");
            }

            for (name, contents) in [
                ("verify.rc", verify_rc.to_string()),
                ("recv.rc", recv_rc.to_string()),
                ("verify.err", verify_stderr.to_string()),
            ] {
                std::fs::write(dir.path().join(name), contents).expect("write control file");
            }

            let saved_path = std::env::var_os("PATH");
            let saved_stub_dir = std::env::var_os("NVM_GPG_STUB_DIR");
            let joined = std::env::join_paths(
                std::iter::once(std::ffi::OsString::from(dir.path())).chain(
                    std::env::split_paths(&saved_path.clone().unwrap_or_default())
                        .map(std::ffi::OsString::from),
                ),
            )
            .expect("join PATH");
            std::env::set_var("PATH", joined);
            std::env::set_var("NVM_GPG_STUB_DIR", dir.path());

            Some(Self {
                dir,
                saved_path,
                saved_stub_dir,
            })
        }

        /// Make the second `--verify` succeed, modelling "the keys are in the
        /// keyring now".
        fn succeed_after_import(&self) {
            std::fs::write(self.dir.path().join("succeed_after_import"), b"").expect("marker");
        }

        /// Every gpg invocation, one line of arguments each.
        fn calls(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.path().join("calls.log"))
                .unwrap_or_default()
                .lines()
                .map(String::from)
                .collect()
        }

        fn verify_calls(&self) -> usize {
            self.calls()
                .iter()
                .filter(|c| c.contains("--verify"))
                .count()
        }

        fn keyserver_calls(&self) -> usize {
            self.calls()
                .iter()
                .filter(|c| c.contains("--keyserver"))
                .count()
        }

        /// The bytes gpg was handed as the detached signature.
        fn captured_sig(&self) -> Vec<u8> {
            std::fs::read(self.dir.path().join("sig.txt")).unwrap_or_default()
        }
    }

    impl Drop for GpgStub {
        fn drop(&mut self) {
            match self.saved_path.take() {
                Some(v) => std::env::set_var("PATH", v),
                None => std::env::remove_var("PATH"),
            }
            match self.saved_stub_dir.take() {
                Some(v) => std::env::set_var("NVM_GPG_STUB_DIR", v),
                None => std::env::remove_var("NVM_GPG_STUB_DIR"),
            }
        }
    }

    #[test]
    fn verify_gpg_signature_fetches_the_detached_sig_and_verifies() {
        let _lock = ENV_TESTS_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let _nvm = NvmDirGuard::new();
        let Some(stub) = GpgStub::install(0, "", 0) else {
            return;
        };
        let server = TestServer::start(
            b"SIG-BYTES-FROM-SERVER",
            "\"sig\"",
            Mode::Range(RangeMode::Honor),
        );

        let status =
            verify_gpg_signature(&server.url("/"), "v20.0.0", b"shasums-body", false, false)
                .expect("a successful verify is not an error");
        assert_eq!(status, GpgStatus::Verified);

        // The `.sig` URL is assembled by hand in production code; pin the path.
        let seen = server.requests();
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(seen[0].path, "/v20.0.0/SHASUMS256.txt.sig");

        // And prove the bytes gpg saw are the ones the server sent — without
        // this the test would still pass if the fetch were stubbed away.
        assert_eq!(stub.captured_sig(), b"SIG-BYTES-FROM-SERVER");
        assert_eq!(stub.verify_calls(), 1);
        assert_eq!(
            stub.keyserver_calls(),
            0,
            "a signature that verifies must not touch a keyserver"
        );
    }

    #[test]
    fn verify_gpg_signature_reports_a_rejected_signature_as_failed() {
        let _lock = ENV_TESTS_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let _nvm = NvmDirGuard::new();
        // gpg exits non-zero for a bad signature. The wording deliberately
        // contains neither missing-key phrase, so this must classify as a
        // genuine verification failure rather than a keyserver problem.
        let Some(stub) = GpgStub::install(
            2,
            "gpg: BAD signature from \"Node.js Release Signing <release@nodejs.org>\"",
            0,
        ) else {
            return;
        };
        let server = TestServer::start(b"SIG", "\"sig\"", Mode::Range(RangeMode::Honor));

        let status = verify_gpg_signature(&server.url("/"), "v20.0.0", b"shasums", false, false)
            .expect("a rejected signature is a status, not an Err");
        assert_eq!(status, GpgStatus::Failed);
        assert_eq!(
            stub.keyserver_calls(),
            0,
            "a bad signature must not trigger a keyserver round-trip"
        );
    }

    #[test]
    fn verify_gpg_signature_reports_failed_key_import_as_not_verified() {
        let _lock = ENV_TESTS_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let _nvm = NvmDirGuard::new();
        // gpg cannot check the signature, and every keyserver import fails.
        let Some(stub) = GpgStub::install(2, "gpg: Can't check signature: No public key", 1) else {
            return;
        };
        let server = TestServer::start(b"SIG", "\"sig\"", Mode::Range(RangeMode::Honor));

        let status = verify_gpg_signature(&server.url("/"), "v20.0.0", b"shasums", false, false)
            .expect("an unavailable key is a status, not an Err");

        // The signature was NOT verified, and callers must abort on this.
        // Treating it like SkippedNoGpg would let an attacker who can block the
        // keyserver ship a tampered SHASUMS256.txt with no signature check.
        assert_eq!(status, GpgStatus::SkippedKeyImport);
        assert_ne!(status, GpgStatus::Verified);
        assert_eq!(
            stub.keyserver_calls(),
            NODEJS_KEYSERVERS.len(),
            "every keyserver must be tried before giving up"
        );
        assert_eq!(
            stub.verify_calls(),
            1,
            "a failed import must not trigger a retry: without new keys the \
             second verify can only fail the same way"
        );
    }

    #[test]
    fn verify_gpg_signature_retries_once_after_a_successful_key_import() {
        let _lock = ENV_TESTS_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let _nvm = NvmDirGuard::new();
        let Some(stub) = GpgStub::install(2, "gpg: No public key", 0) else {
            return;
        };
        stub.succeed_after_import();
        let server = TestServer::start(b"SIG", "\"sig\"", Mode::Range(RangeMode::Honor));

        let status = verify_gpg_signature(&server.url("/"), "v20.0.0", b"shasums", false, false)
            .expect("the retry succeeds");
        assert_eq!(status, GpgStatus::Verified);
        assert_eq!(
            stub.keyserver_calls(),
            1,
            "the first keyserver that succeeds must stop the loop"
        );
        assert_eq!(stub.verify_calls(), 2, "one failed attempt plus one retry");
    }

    /// The one test here that needs no stub: `verify_gpg_signature` bails on the
    /// HTTP error *before* it ever spawns gpg, so the real `gpg` on `PATH` is
    /// enough to get past the `SkippedNoGpg` short-circuit. That makes this the
    /// security-critical assertion, and it runs on all three platforms.
    #[test]
    fn verify_gpg_signature_errors_when_the_detached_sig_is_unreachable() {
        let _lock = ENV_TESTS_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let _nvm = NvmDirGuard::new();
        if !gpg_available() {
            return; // no gpg at all: the short-circuit returns before any fetch
        }
        let server = TestServer::start(b"never-served", "\"sig\"", Mode::NotFound);

        let err = verify_gpg_signature(&server.url("/"), "v20.0.0", b"shasums", false, false)
            .expect_err("a missing .sig must be a hard error, never a skip");

        // Asserted on the status code, not on message wording: the surrounding
        // text is translated, "404" is not.
        assert!(
            format!("{err}").contains("404"),
            "the error should name the HTTP status, got: {err}"
        );
        // The fetch was genuinely attempted. A previous version returned a
        // Skipped* status for an unreachable `.sig`, which let a MITM drop that
        // request and ship a tampered SHASUMS256.txt unchallenged.
        let seen = server.requests();
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(seen[0].path, "/v20.0.0/SHASUMS256.txt.sig");
    }
}
