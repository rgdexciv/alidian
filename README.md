# Alidian

A point-cloud workbench that runs in the browser: open large LiDAR scans, view, measure, draw and label them.

The engine is Rust compiled to WebAssembly. The page is a thin Next.js shell that draws panels and forwards input.

## Layout

- `crates/alidian-core` — formats, octree, camera, commands, session state. Pure Rust, tested natively.
- `crates/alidian-render` — WebGL2 renderer.
- `crates/alidian-wasm` — bindings the page calls.
- `apps/web` — Next.js shell.
- `docs/superpowers` — design and build plans.

## Develop

Rust builds inside WSL:

```
bash scripts/wsl-cargo.sh test -p alidian-core
bash scripts/build-wasm.sh
```

The compiled WebAssembly is checked in, so the web app runs without a Rust toolchain:

```
cd apps/web
npm install
npm run dev
```

Then open http://localhost:5190.

All rights reserved.
