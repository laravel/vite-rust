//! [Vite](https://vite.dev) asset tags for server-rendered HTML, as
//! PHP Laravel's `@vite` directive renders them.
//!
//! ```no_run
//! use vite::Vite;
//!
//! let vite = Vite::with_public_dir("public");
//! let tags = vite.tags(["resources/css/app.css", "resources/js/app.ts"]);
//! ```
//!
//! While the Vite dev server runs, with the `laravel-vite-plugin` or
//! `@inertiajs/vite`, the tags point at it. Otherwise they come from the
//! build manifest.

mod files;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};
use std::time::SystemTime;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Chunk {
    file: String,
    #[serde(default)]
    css: Vec<String>,
    #[serde(default)]
    imports: Vec<String>,
}

type Manifest = BTreeMap<String, Chunk>;

/// A parsed manifest, with the time its file was modified.
#[derive(Clone)]
struct Loaded {
    modified: SystemTime,
    manifest: Arc<Manifest>,
    hash: String,
}

/// Manifests by path, so they're read and parsed once per build rather
/// than on every page render.
static MANIFESTS: LazyLock<RwLock<HashMap<PathBuf, Loaded>>> = LazyLock::new(RwLock::default);

/// Renders the `<script>` and `<link>` tags for Vite assets.
///
/// While the Vite dev server is running it writes its URL to a "hot" file
/// (`public/hot` by default), and tags point at the dev server. Otherwise
/// they are resolved from the build manifest: Vite's own,
/// `public/build/.vite/manifest.json`, or `public/build/manifest.json`, where
/// `laravel-vite-plugin` puts it.
#[derive(Debug, Clone)]
pub struct Vite {
    public_dir: PathBuf,
    build_dir: String,
    hot_file: PathBuf,
    watch: bool,
}

impl Default for Vite {
    fn default() -> Self {
        Self::new()
    }
}

impl Vite {
    /// Create a Vite integration with the default `public` directory.
    pub fn new() -> Self {
        Self::with_public_dir("public")
    }

    /// Create a Vite integration for the given public directory.
    pub fn with_public_dir(public_dir: impl Into<PathBuf>) -> Self {
        let public_dir = public_dir.into();

        Self {
            hot_file: public_dir.join("hot"),
            public_dir,
            build_dir: "build".to_owned(),
            watch: true,
        }
    }

    /// Set the build directory, relative to the public directory.
    ///
    /// Leading and trailing slashes are ignored, since the directory is both
    /// a path under the public directory and a URL path from the site's
    /// root. An empty one is the public directory itself.
    #[must_use]
    pub fn build_dir(mut self, build_dir: impl Into<String>) -> Self {
        self.build_dir = build_dir.into().trim_matches('/').to_owned();
        self
    }

    /// Set the path of the hot file.
    #[must_use]
    pub fn hot_file(mut self, hot_file: impl Into<PathBuf>) -> Self {
        self.hot_file = hot_file.into();
        self
    }

    /// Set whether changes to the hot file and the build manifest are picked
    /// up while running.
    ///
    /// On by default: every render checks for the hot file and the manifest's
    /// modified time, so starting the dev server or a new `npm run build`
    /// takes effect without a restart. Turn it off in production, where both
    /// only change with a deploy, to check each once and skip filesystem calls
    /// on every render. Starting Vite or rebuilding then needs a restart, as
    /// with Laravel Octane.
    #[must_use]
    pub fn watch(mut self, watch: bool) -> Self {
        self.watch = watch;
        self
    }

    /// The path of the hot file.
    pub fn hot_file_path(&self) -> &Path {
        &self.hot_file
    }

    /// The path of the build manifest: Vite's own place for it, unless
    /// there's none there but one where `laravel-vite-plugin` puts it.
    pub fn manifest_path(&self) -> PathBuf {
        let [vite, plugin] = self.manifest_paths();

        if !vite.exists() && plugin.exists() {
            plugin
        } else {
            vite
        }
    }

    fn manifest_paths(&self) -> [PathBuf; 2] {
        let build = self.public_dir.join(&self.build_dir);

        [build.join(".vite").join("manifest.json"), build.join("manifest.json")]
    }

    /// The dev server URL, when it is running.
    pub fn hot_url(&self) -> Option<String> {
        files::read(&self.hot_file, self.watch).map(|url| url.trim().trim_end_matches('/').to_owned())
    }

    /// Determine if the Vite dev server is running.
    pub fn is_running_hot(&self) -> bool {
        files::exists(&self.hot_file, self.watch)
    }

    /// The React Fast Refresh preamble, required in development when the HTML
    /// isn't served by Vite itself. Empty when not running hot.
    #[must_use]
    pub fn react_refresh(&self) -> String {
        let Some(url) = self.hot_url() else {
            return String::new();
        };

        format!(
            r#"<script type="module">
import RefreshRuntime from '{url}/@react-refresh'
RefreshRuntime.injectIntoGlobalHook(window)
window.$RefreshReg$ = () => {{}}
window.$RefreshSig$ = () => (type) => type
window.__vite_plugin_react_preamble_installed__ = true
</script>"#
        )
    }

    /// Render the tags for the given entry points (paths relative to the
    /// project root, e.g. `resources/js/app.tsx`).
    #[must_use]
    pub fn tags<I, S>(&self, entries: I) -> String
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if let Some(url) = self.hot_url() {
            let url = attribute(&url);
            let mut tags = vec![format!(r#"<script type="module" src="{url}/@vite/client"></script>"#)];

            for entry in entries {
                let css = is_css(entry.as_ref());
                let entry = attribute(entry.as_ref());
                tags.push(if css {
                    format!(r#"<link rel="stylesheet" href="{url}/{entry}">"#)
                } else {
                    format!(r#"<script type="module" src="{url}/{entry}"></script>"#)
                });
            }

            return tags.join("\n");
        }

        let manifest = match self.load().map(|loaded| loaded.manifest) {
            Ok(manifest) => manifest,
            Err(error) => {
                tracing::error!(path = %self.manifest_path().display(), %error, "unable to read the Vite manifest; run `npm run build` or `npm run dev`");
                return "<!-- Vite manifest not found -->".to_owned();
            }
        };

        let mut stylesheets = Vec::new();
        let mut preloads = Vec::new();
        let mut scripts = Vec::new();

        for entry in entries {
            let entry = entry.as_ref();
            let Some(chunk) = manifest.get(entry) else {
                tracing::warn!(entry, "Vite entry not found in the manifest");
                continue;
            };

            let mut visited = Vec::new();
            self.collect(&manifest, entry, &mut visited, &mut stylesheets, &mut preloads);

            if is_css(&chunk.file) {
                push_unique(&mut stylesheets, self.asset(&chunk.file));
            } else {
                push_unique(&mut scripts, self.asset(&chunk.file));
            }
        }

        stylesheets
            .iter()
            .map(|href| format!(r#"<link rel="stylesheet" href="{}">"#, attribute(href)))
            .chain(
                preloads
                    .iter()
                    .filter(|href| !scripts.contains(href))
                    .map(|href| format!(r#"<link rel="modulepreload" href="{}">"#, attribute(href))),
            )
            .chain(
                scripts
                    .iter()
                    .map(|src| format!(r#"<script type="module" src="{}"></script>"#, attribute(src))),
            )
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn collect(
        &self,
        manifest: &Manifest,
        key: &str,
        visited: &mut Vec<String>,
        stylesheets: &mut Vec<String>,
        preloads: &mut Vec<String>,
    ) {
        if visited.iter().any(|seen| seen == key) {
            return;
        }
        visited.push(key.to_owned());

        let Some(chunk) = manifest.get(key) else { return };

        for import in &chunk.imports {
            if let Some(imported) = manifest.get(import) {
                push_unique(preloads, self.asset(&imported.file));
            }
            self.collect(manifest, import, visited, stylesheets, preloads);
        }

        // A chunk's own styles come after its imports', at every depth, so they
        // win the cascade over a vendor chunk's. That's the order of Vite's
        // HTML; PHP Laravel orders nested imports pre-order, putting a chunk's
        // styles before those of the chunks it imports.
        for css in &chunk.css {
            push_unique(stylesheets, self.asset(css));
        }
    }

    fn asset(&self, file: &str) -> String {
        // An empty build directory mustn't make `//file`, which browsers read
        // as a protocol-relative URL on another host.
        if self.build_dir.is_empty() {
            format!("/{file}")
        } else {
            format!("/{}/{file}", self.build_dir)
        }
    }

    /// The manifest, from the cache unless it's watched and its file changed.
    fn load(&self) -> Result<Loaded, ManifestError> {
        // Unwatched, a manifest read once is used from then on, wherever
        // it was, without looking at the filesystem again.
        if !self.watch {
            let manifests = MANIFESTS.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(loaded) = self.manifest_paths().iter().find_map(|path| manifests.get(path)) {
                return Ok(loaded.clone());
            }
        }

        let path = self.manifest_path();
        let cached = MANIFESTS
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&path)
            .cloned();

        let modified = std::fs::metadata(&path)?.modified()?;
        if let Some(loaded) = cached.filter(|loaded| loaded.modified == modified) {
            return Ok(loaded);
        }

        let bytes = std::fs::read(&path)?;
        let loaded = Loaded {
            modified,
            manifest: Arc::new(serde_json::from_slice(&bytes)?),
            hash: format!("{:016x}", fnv1a(&bytes)),
        };

        MANIFESTS
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path, loaded.clone());
        Ok(loaded)
    }

    /// A hash of the build manifest, suitable as the Inertia asset version.
    pub fn manifest_hash(&self) -> Option<String> {
        self.load().ok().map(|loaded| loaded.hash)
    }
}

/// Why the build manifest couldn't be loaded.
#[derive(Debug, thiserror::Error)]
enum ManifestError {
    /// It can't be read, usually because there's no build yet.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// It isn't a Vite manifest.
    #[error("it isn't a valid manifest: {0}")]
    Json(#[from] serde_json::Error),
}

fn is_css(path: &str) -> bool {
    [".css", ".scss", ".sass", ".less", ".styl", ".pcss"]
        .iter()
        .any(|extension| path.ends_with(extension))
}

fn push_unique(items: &mut Vec<String>, item: String) {
    if !items.contains(&item) {
        items.push(item);
    }
}

/// A stable 64-bit FNV-1a hash.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A value for a double-quoted attribute. Entries and file names come from
/// the application and its build, but a stray quote mustn't end the tag.
fn attribute(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '"' => escaped.push_str("&quot;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    /// A public directory holding a build manifest with one entry, unique per
    /// test since manifests are cached by path for the whole process.
    fn public_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vite-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("build/.vite")).unwrap();
        build(&dir, "app-1.js", 1);
        dir
    }

    /// Write a manifest, as `npm run build` would, with an explicit modified
    /// time so the change is seen whatever the filesystem's resolution.
    fn build(dir: &Path, file: &str, seconds: u64) {
        let path = dir.join("build/.vite/manifest.json");
        let manifest = format!(r#"{{"resources/js/app.tsx": {{"file": "assets/{file}"}}}}"#);
        std::fs::write(&path, manifest).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    fn tags(vite: &Vite) -> String {
        vite.tags(["resources/js/app.tsx"])
    }

    #[test]
    fn a_watched_manifest_is_reloaded_when_it_changes() {
        let dir = public_dir("watched");
        let vite = Vite::with_public_dir(&dir);
        assert!(tags(&vite).contains("assets/app-1.js"));

        build(&dir, "app-2.js", 2);

        assert!(tags(&vite).contains("assets/app-2.js"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unwatched_manifest_is_read_once() {
        let dir = public_dir("unwatched");
        let vite = Vite::with_public_dir(&dir).watch(false);
        let version = vite.manifest_hash();
        assert!(tags(&vite).contains("assets/app-1.js"));

        build(&dir, "app-2.js", 2);

        assert!(tags(&vite).contains("assets/app-1.js"));
        assert_eq!(vite.manifest_hash(), version);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn manifests_are_found_where_laravel_vite_plugin_writes_them() {
        let dir = std::env::temp_dir().join(format!("vite-plugin-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("build")).unwrap();
        std::fs::write(
            dir.join("build/manifest.json"),
            r#"{"resources/js/app.tsx": {"file": "assets/app-plugin.js"}}"#,
        )
        .unwrap();

        for watch in [true, false] {
            let vite = Vite::with_public_dir(&dir).watch(watch);
            assert_eq!(vite.manifest_path(), dir.join("build/manifest.json"));
            assert!(tags(&vite).contains("assets/app-plugin.js"), "watch: {watch}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn imported_stylesheets_come_before_the_entrys_own() {
        let dir = public_dir("cascade");
        std::fs::write(
            dir.join("build/.vite/manifest.json"),
            r#"{
                "resources/js/app.tsx": {
                    "file": "assets/app.js",
                    "css": ["assets/app.css"],
                    "imports": ["_vendor.js"]
                },
                "_vendor.js": {
                    "file": "assets/vendor.js",
                    "css": ["assets/vendor.css"],
                    "imports": ["_shared.js"]
                },
                "_shared.js": {
                    "file": "assets/shared.js",
                    "css": ["assets/shared.css"],
                    "imports": ["_vendor.js"]
                }
            }"#,
        )
        .unwrap();

        assert_eq!(
            tags(&Vite::with_public_dir(&dir)),
            [
                r#"<link rel="stylesheet" href="/build/assets/shared.css">"#,
                r#"<link rel="stylesheet" href="/build/assets/vendor.css">"#,
                r#"<link rel="stylesheet" href="/build/assets/app.css">"#,
                r#"<link rel="modulepreload" href="/build/assets/vendor.js">"#,
                r#"<link rel="modulepreload" href="/build/assets/shared.js">"#,
                r#"<script type="module" src="/build/assets/app.js"></script>"#,
            ]
            .join("\n"),
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_build_directory_ignores_surrounding_slashes() {
        let dir = public_dir("slashes");
        let vite = Vite::with_public_dir(&dir).build_dir("/build/");

        assert_eq!(vite.manifest_path(), dir.join("build/.vite/manifest.json"));
        assert_eq!(
            tags(&vite),
            r#"<script type="module" src="/build/assets/app-1.js"></script>"#
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_build_directory_may_be_the_public_directory() {
        let dir = std::env::temp_dir().join(format!("vite-root-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".vite")).unwrap();
        let manifest = r#"{"resources/js/app.tsx": {"file": "assets/app.js"}}"#;
        std::fs::write(dir.join(".vite/manifest.json"), manifest).unwrap();
        let vite = Vite::with_public_dir(&dir).build_dir("");

        assert_eq!(tags(&vite), r#"<script type="module" src="/assets/app.js"></script>"#);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tag_attributes_are_escaped() {
        let dir = std::env::temp_dir().join(format!("vite-escaped-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hot"), "http://localhost:5173").unwrap();
        let vite = Vite::with_public_dir(&dir);

        let tags = vite.tags([r#"x"></script><script>alert(1)</script>"#]);

        assert!(!tags.contains("<script>alert"), "{tags}");
        assert!(tags.contains("x&quot;&gt;&lt;/script&gt;"), "{tags}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
