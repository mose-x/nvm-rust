use anyhow::{Context, Result};

use super::{IOJS_VERSION_RE, NODE_VERSION_RE};
use crate::i18n::{format_t, T};
use crate::system::{get_tags, os_suffix};
use crate::utils::{iojs_version_number, normalize_iojs_version, validate_version_name};

pub(crate) fn resolve_version(input: &str, base_url: &str) -> Result<String> {
    // Fully-specified version "vX.Y.Z" / "X.Y.Z" with two dots: use as-is.
    if input.starts_with('v') && input.matches('.').count() >= 2 {
        validate_version_name(input)?;
        return Ok(input.to_string());
    }
    if input.matches('.').count() >= 2 && input.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        let v = format!("v{}", input);
        validate_version_name(&v)?;
        return Ok(v);
    }

    let lower = input.to_lowercase();

    // `node` / `stable` / `latest` → newest release overall; `unstable` →
    // newest non-LTS release. Documented in README; previously fell through
    // to the literal-version fallback and 404'd on `vnode/` etc.
    if lower == "node" || lower == "stable" || lower == "latest" {
        return get_latest_version(base_url);
    }
    if lower == "unstable" {
        return get_latest_unstable_version(base_url);
    }

    // `lts`, `lts/*`, `lts/-1` (bare) → newest LTS across all lines.
    if lower == "lts" || lower == "lts/*" || lower == "lts/-1" {
        return get_latest_lts_version(base_url);
    }

    // `lts/krypton`, `lts/iron`, ... → newest release in that LTS line.
    // nodejs.org exposes `latest-v{major}.x/` for every major, so we can
    // resolve any LTS codename (or any bare major) by listing that dir.
    // Use the remote-augmented alias table so a brand-new LTS line is
    // resolvable even before this binary's hardcoded table is updated.
    if lower.starts_with("lts/") {
        let aliases = crate::config::named_lts_aliases_with_remote(base_url);
        if let Some(prefix) = aliases.get(&lower) {
            let major = prefix.trim_start_matches('v');
            return get_latest_version_in_major(major, base_url);
        }
        anyhow::bail!("{}", format_t("unknown_lts_alias", &[input.to_string()]));
    }

    // Bare major ("20") or major.minor ("20.5") → newest release in that
    // major line. Matches nvm-sh: `nvm install 20` installs the latest v20.x.x.
    if let Some(major) = bare_major_for_install(input) {
        return get_latest_version_in_major(&major, base_url);
    }

    // Fall back to listing `{base_url}v{input}/` — used for partial versions
    // like "20.11" that should match a specific patch release directory.
    let version_num = input.trim_start_matches('v');
    let tags = get_tags(&format!("{}v{}/", base_url, version_num))?;

    if tags.is_empty() {
        anyhow::bail!("{}", T("cannot_fetch_versions"));
    }

    let suffix = os_suffix();
    for tag in tags.iter().rev() {
        if tag.ends_with(suffix) {
            if let Some(caps) = NODE_VERSION_RE.captures(tag) {
                return Ok(caps[1].to_string());
            }
        }
    }

    anyhow::bail!("{}", format_t("cannot_resolve", &[input.to_string()]))
}

/// If `input` is a bare major ("22") or major.minor ("22.5"), optionally with
/// a leading `v` ("v22", "v22.5"), return the major as a string so we can
/// fetch the `latest-v{major}.x/` directory. Returns `None` for full versions
/// ("22.5.1"), aliases, io.js names, `system`, etc.
pub(crate) fn bare_major_for_install(input: &str) -> Option<String> {
    let s = crate::utils::validate_bare_major(input)?;
    s.split('.').next().map(|m| m.to_string())
}

/// Fetch the newest release in a major line by listing nodejs.org's
/// `latest-v{major}.x/` directory. Works for both LTS and non-LTS lines.
pub(crate) fn get_latest_version_in_major(major: &str, base_url: &str) -> Result<String> {
    let dir = format!("latest-v{}.x/", major);
    if let Ok(tags) = get_tags(&format!("{}{}", base_url, dir)) {
        let suffix = os_suffix();
        for tag in tags.iter().rev() {
            if tag.ends_with(suffix) {
                if let Some(caps) = NODE_VERSION_RE.captures(tag) {
                    return Ok(caps[1].to_string());
                }
            }
        }
    }
    // JSON mirrors (npmmirror CDN) have no latest-vXX.x/ directory — resolve
    // from the root index.json instead (newest-first).
    if let Ok(Some(v)) = latest_in_major_from_index(major, base_url) {
        return Ok(v);
    }
    anyhow::bail!("{}", format_t("cannot_resolve", &[format!("v{}.", major)]))
}

/// Newest release of a major line, from `{base}index.json`.
fn latest_in_major_from_index(major: &str, base_url: &str) -> Result<Option<String>> {
    let prefix = format!("v{}.", major);
    for entry in fetch_index_entries(base_url)? {
        if let Some(ver) = entry.get("version").and_then(|v| v.as_str()) {
            if ver.starts_with(&prefix) {
                return Ok(Some(ver.to_string()));
            }
        }
    }
    Ok(None)
}

/// Newest non-LTS release (`nvm install unstable`).
pub(crate) fn get_latest_unstable_version(base_url: &str) -> Result<String> {
    if let Some(v) = newest_from_index(&fetch_index_entries(base_url)?, true) {
        return Ok(v);
    }
    anyhow::bail!("{}", T("cannot_determine_latest"))
}

/// First stable (non-prerelease) version in newest-first index entries;
/// `exclude_lts` additionally skips LTS-tagged lines (for `unstable`).
fn newest_from_index(entries: &[serde_json::Value], exclude_lts: bool) -> Option<String> {
    for entry in entries {
        let ver = entry.get("version").and_then(|v| v.as_str())?;
        if ver.contains('-') {
            continue;
        }
        if exclude_lts && entry.get("lts").and_then(|v| v.as_str()).is_some() {
            continue;
        }
        return Some(ver.to_string());
    }
    None
}

/// Fetch and parse `{base}index.json` into its release-object array.
fn fetch_index_entries(base_url: &str) -> Result<Vec<serde_json::Value>> {
    let index_url = format!("{}index.json", base_url);
    let client = crate::proxy::build_http_client();
    let resp = client
        .get(&index_url)
        .send()
        .with_context(|| format_t("index_fetch_failed", std::slice::from_ref(&index_url)))?;
    if !resp.status().is_success() {
        anyhow::bail!(
            "{}",
            format_t(
                "index_http_error",
                std::slice::from_ref(&resp.status().to_string())
            )
        );
    }
    let text = resp.text().context(T("index_read_failed"))?;
    let json: serde_json::Value = serde_json::from_str(&text).context(T("index_parse_failed"))?;
    json.as_array()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("{}", T("index_not_array")))
}

pub(crate) fn get_latest_lts_version(base_url: &str) -> Result<String> {
    // Prefer the official `index.json` manifest — it explicitly tags each
    // release with its LTS codename, which is far more reliable than scraping
    // the `latest-vXX.x/` directory links (those exist for every major,
    // including non-LTS odd ones, and the "highest even" heuristic breaks
    // when a newer non-LTS even major ships before the LTS line bumps).
    //
    // Network/parse failures bubble up as Err (so the user sees the real
    // cause); a successfully-fetched index with no LTS entry falls through
    // to the bail below.
    match latest_lts_from_index(base_url)? {
        Some(v) => Ok(v),
        None => anyhow::bail!("{}", T("cannot_determine_lts")),
    }
}

/// Walk `index.json` (newest-first) and return the first release tagged with
/// an LTS codename.
///
/// Returns `Ok(None)` when the index was fetched and parsed successfully but
/// contained no LTS release (a legitimate "no LTS right now" state).
/// Returns `Err` on network/HTTP/parse failure so the caller can surface
/// the real cause instead of a misleading "cannot determine LTS".
fn latest_lts_from_index(base_url: &str) -> Result<Option<String>> {
    let index_url = format!("{}index.json", base_url);
    let client = crate::proxy::build_http_client();
    let resp = client.get(&index_url).send().with_context(|| {
        format_t(
            "index_fetch_failed",
            std::slice::from_ref(&index_url.to_string()),
        )
    })?;
    if !resp.status().is_success() {
        anyhow::bail!(
            "{}",
            format_t(
                "index_http_error",
                std::slice::from_ref(&resp.status().to_string())
            )
        );
    }
    let text = resp.text().context(T("index_read_failed"))?;
    let json: serde_json::Value = serde_json::from_str(&text).context(T("index_parse_failed"))?;
    let arr = json
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("{}", T("index_not_array")))?;
    for entry in arr {
        // Each entry: { "version": "v24.18.0", "lts": "Krypton", ... }
        // Non-LTS releases have `"lts": false`.
        let is_lts = entry.get("lts").and_then(|v| v.as_str()).is_some();
        if is_lts {
            if let Some(ver) = entry.get("version").and_then(|v| v.as_str()) {
                return Ok(Some(ver.to_string()));
            }
        }
    }
    Ok(None)
}

pub(crate) fn get_latest_version(base_url: &str) -> Result<String> {
    if let Ok(tags) = get_tags(base_url) {
        for tag in tags {
            if tag == "latest/" {
                if let Ok(sub_tags) = get_tags(&format!("{}{}", base_url, tag)) {
                    let suffix = os_suffix();
                    for sub_tag in sub_tags {
                        if sub_tag.ends_with(suffix) {
                            if let Some(caps) = NODE_VERSION_RE.captures(&sub_tag) {
                                return Ok(caps[1].to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    // JSON mirrors have no latest/ symlink dir — index.json is newest-first.
    if let Some(v) = newest_from_index(&fetch_index_entries(base_url)?, false) {
        return Ok(v);
    }
    anyhow::bail!("{}", T("cannot_determine_latest"))
}

pub(crate) fn get_download_url(version: &str, base_url: &str) -> Result<String> {
    let suffix = os_suffix();
    let version_dir = format!("{}{}/", base_url, version);

    if let Ok(tags) = get_tags(&version_dir) {
        for tag in tags {
            if tag.ends_with(suffix) {
                return Ok(format!("{}{}", version_dir, tag));
            }
        }
    }

    // Canonical nodejs.org filename — works on mirrors whose directory
    // listing is unavailable/unparseable; the download itself 404s if wrong.
    let canonical = format!("node-{}-{}", version, suffix);
    Ok(format!("{}{}", version_dir, canonical))
}

/// Build source tarball URL: {base_url}/v{version}/node-v{version}.tar.gz
pub(crate) fn get_source_url(version: &str, base_url: &str) -> Result<String> {
    let url = format!(
        "{}/v{}/node-v{}.tar.gz",
        base_url.trim_end_matches('/'),
        version,
        version
    );
    Ok(url)
}

/// Resolve an io.js version string (e.g., "iojs-3.3.1", "io.js-v2.5.0", "1.0.0")
/// Returns canonical "iojs-vX.Y.Z"
pub(crate) fn resolve_iojs_version(input: &str, iojs_base_url: &str) -> Result<String> {
    let mut ver = input.trim().to_lowercase();

    // Normalize prefix variations — only at the start of the string. The
    // previous `ver.replace("io.js", "iojs")` was global and would also
    // rewrite any later "io.js" substring (e.g. inside a pre-release tag),
    // so strip the prefix explicitly instead of replacing across the whole
    // string.
    if let Some(rest) = ver.strip_prefix("io.js-v") {
        ver = format!("iojs-v{}", rest);
    } else if let Some(rest) = ver.strip_prefix("io.js-") {
        ver = format!("iojs-{}", rest);
    } else if let Some(rest) = ver.strip_prefix("io.js") {
        ver = format!("iojs{}", rest);
    }

    if !ver.starts_with("iojs") {
        ver = format!("iojs-v{}", ver);
    }
    if !ver.starts_with("iojs-v") {
        ver = ver.replace("iojs-", "iojs-v");
    }

    // If already fully specified (three parts), use as-is
    if ver.matches('.').count() >= 2 {
        let normalized = normalize_iojs_version(&ver);
        validate_version_name(&normalized)?;
        return Ok(normalized);
    }

    // Partial version, fetch from remote
    let v_num = ver.trim_start_matches("iojs-v").trim_start_matches("iojs-");
    let tags = get_tags(&format!("{}v{}/", iojs_base_url, v_num))?;
    if tags.is_empty() {
        anyhow::bail!("{}", format_t("no_iojs_match", &[input.to_string()]));
    }

    let suffix = os_suffix();
    for tag in tags.iter().rev() {
        if tag.ends_with(&suffix) {
            if let Some(caps) = IOJS_VERSION_RE.captures(tag) {
                return Ok(format!("iojs-{}", &caps[1]));
            }
        }
    }

    anyhow::bail!("{}", format_t("cannot_resolve_iojs", &[input.to_string()]))
}

/// Build the download URL for an io.js binary tarball.
pub(crate) fn get_iojs_download_url(version: &str, iojs_base_url: &str) -> Result<String> {
    let ver_num = iojs_version_number(version).unwrap_or_else(|| version.to_string());
    let suffix = os_suffix();
    let version_dir = format!("{}v{}/", iojs_base_url, ver_num);
    let filename = format!("iojs-v{}-{}", ver_num, suffix);
    Ok(format!("{}{}", version_dir, filename))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    // ---- canonical download URL keeps the dash before the os suffix ----

    #[test]
    fn download_url_canonical_fallback_has_dash() {
        let url = super::get_download_url("v20.20.2", "http://127.0.0.1:1/").expect("canonical");
        assert!(
            url.contains("node-v20.20.2-"),
            "canonical filename must be node-<ver>-<os-suffix>: {url}"
        );
        assert!(url.ends_with(crate::system::os_suffix()));
    }

    // ---- index fallback skips prereleases / LTS as requested ----

    #[test]
    fn newest_from_index_skips_prereleases() {
        let entries: Vec<serde_json::Value> = serde_json::from_str(
            r#"[{"version":"v27.0.0-alpha.0.4.0","lts":false},
                {"version":"v26.15.1","lts":"Krypton"},
                {"version":"v25.9.0","lts":false}]"#,
        )
        .unwrap();
        assert_eq!(
            super::newest_from_index(&entries, false).as_deref(),
            Some("v26.15.1")
        );
        assert_eq!(
            super::newest_from_index(&entries, true).as_deref(),
            Some("v25.9.0")
        );
    }

    // ---- B5: install aliases resolve via latest/unstable, not literal dirs ----
    // Unroutable base URL: the alias branches must fail with an index/latest
    // fetch error, NEVER the old literal `vnode/` 404 path.

    #[test]
    fn install_alias_node_does_not_use_literal_vnode_dir() {
        let err = super::resolve_version("node", "http://127.0.0.1:1/").unwrap_err();
        let msg = format!("{err:#}");
        assert!(
            !msg.contains("vnode"),
            "node alias fell through to literal dir: {msg}"
        );
    }

    #[test]
    fn install_alias_stable_and_unstable_do_not_use_literal_dirs() {
        for alias in ["stable", "unstable", "latest"] {
            let err = super::resolve_version(alias, "http://127.0.0.1:1/").unwrap_err();
            let msg = format!("{err:#}");
            assert!(
                !msg.contains(&format!("v{alias}")),
                "{alias} alias fell through to literal dir: {msg}"
            );
        }
    }

    use super::*;

    // Fully-specified versions (>= 2 dots) short-circuit before any network
    // fetch, so resolve_iojs_version is deterministic for these inputs and
    // the `base_url` argument is never used.
    #[test]
    fn resolve_iojs_version_normalizes_prefixes() {
        let base = "https://example.com/";
        assert_eq!(
            resolve_iojs_version("io.js-v3.3.1", base).unwrap(),
            "iojs-v3.3.1"
        );
        assert_eq!(
            resolve_iojs_version("io.js-3.3.1", base).unwrap(),
            "iojs-v3.3.1"
        );
        assert_eq!(
            resolve_iojs_version("iojs-3.3.1", base).unwrap(),
            "iojs-v3.3.1"
        );
        assert_eq!(
            resolve_iojs_version("iojs-v3.3.1", base).unwrap(),
            "iojs-v3.3.1"
        );
        assert_eq!(resolve_iojs_version("3.3.1", base).unwrap(), "iojs-v3.3.1");
    }

    #[test]
    fn resolve_iojs_version_only_rewrites_leading_iojs_prefix() {
        // Regression: the old `ver.replace("io.js", "iojs")` was global and
        // would rewrite a non-prefix "io.js" substring. Only the leading
        // prefix should be normalized; a trailing "io.js" (e.g. in a
        // pre-release tag) must be preserved.
        let base = "https://example.com/";
        assert_eq!(
            resolve_iojs_version("iojs-3.3.1-io.js", base).unwrap(),
            "iojs-v3.3.1-io.js"
        );
    }
}
