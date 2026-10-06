# Laravel Omega Vite

[Vite](https://vite.dev) asset tags for server-rendered HTML: the `<script>`, `<link rel="stylesheet">` and `<link rel="modulepreload">` tags for your entry points, as PHP Laravel's `@vite` directive renders them.

```rust
use vite::Vite;

let vite = Vite::with_public_dir("public");
let tags = vite.tags(["resources/css/app.css", "resources/js/app.ts"]);
```

When a Vite plugin writes the dev server's URL to `public/hot`, the tags point at that server. `laravel-vite-plugin` does this; the [demo app](../axum-inertia-app/vite.config.ts) includes a small plugin for it. Otherwise they're resolved from `public/build/.vite/manifest.json`, with `public/build/manifest.json` as a fallback. Parsed manifests are cached; by default, changes to the manifest and hot file are picked up on subsequent renders. Use `.watch(false)` in production to read each once per process.

`Vite::react_refresh()` renders React Fast Refresh's preamble in development, and `Vite::manifest_hash()` a hash of the manifest, for asset versioning.

It has no web framework dependencies. Laravel Omega and the [Axum Inertia demo](../axum-inertia-app) use it; `inertia-omega` itself has no dependency on Vite.
