# vite

[Vite](https://vite.dev) asset tags for server-rendered HTML: the `<script>`, `<link rel="stylesheet">` and `<link rel="modulepreload">` tags for your entry points, as PHP Laravel's `@vite` directive renders them.

```rust
use vite::Vite;

let vite = Vite::with_public_dir("public");
let tags = vite.tags(["resources/css/app.css", "resources/js/app.ts"]);
```

While the Vite dev server runs, it writes its URL to `public/hot` (as the `laravel-vite-plugin` and `@inertiajs/vite` plugins do), and the tags point at it. Otherwise they're resolved from the build manifest, `public/build/.vite/manifest.json`, which is read once per build and cached.

`Vite::react_refresh()` renders React Fast Refresh's preamble in development, and `Vite::manifest_hash()` a hash of the manifest, for asset versioning.

It has no web framework dependencies. The `inertia` and `laravel` crates both use it.
