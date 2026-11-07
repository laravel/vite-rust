# Laravel for Rust Vite

[Vite](https://vite.dev) asset tags for server-rendered HTML, with no web framework dependencies. The crate generates script, stylesheet, and module-preload tags for your entry points. It does not build assets or start the Vite dev server.

```rust
use vite::Vite;

let vite = Vite::with_public_dir("public");
let tags = vite.tags(["resources/css/app.css", "resources/js/app.ts"]);
```

The Cargo package is `laravel-vite-rust`. Rust code imports it as `vite`.

## Development

When `public/hot` contains the dev server's URL, `tags` points the entry points at that server and includes the Vite client. A Vite plugin such as `laravel-vite-plugin` writes this file.

For React, `react_refresh()` returns the Fast Refresh initialization script. Include it before the asset tags. Without a readable hot file, it returns an empty string.

## Production

Without a readable hot file, `tags` resolves entry points from `public/build/.vite/manifest.json`. It falls back to `public/build/manifest.json` if the first path does not exist.

The generated tags reference the built filenames, include CSS from imported chunks, and preload imported JavaScript modules. Asset URLs are relative to the site's root, such as `/build/assets/app-a1b2c3.js`.

`manifest_hash()` returns `Some(hash)` for a readable, valid manifest, or `None` otherwise. The hash can be used as an Inertia asset version.

## Paths and caching

`with_public_dir` sets the public directory. The `build_dir` builder sets the build directory within it, which defaults to `build`. The `hot_file` builder sets the hot file's path. Relative paths resolve from the process's working directory.

Parsed manifests are cached by path. By default, each render reads the hot file and checks the manifest's modification time when it needs the manifest. Changes take effect on subsequent renders.

With `watch(false)`, hot-file reads and existence checks keep their first result for the life of the process. Successfully loaded manifests also remain cached. Starting Vite or replacing a cached build then requires an application restart.

## Missing assets

If the manifest cannot be read or parsed, `tags` logs an error and returns `<!-- Vite manifest not found -->`. If an entry is absent from the manifest, it logs a warning and omits that entry.

## Laravel for Rust integration

Laravel configures this crate through its view helpers and uses the manifest hash for default Inertia asset versioning. Applications using those helpers do not need to configure `Vite` directly. The `inertia-laravel-rust` crate has no dependency on Vite.
