# Repository Guidelines

## Project Structure & Module Organization

Mino is an offline-first Markdown editor for Apple Silicon Macs. The React frontend starts in `src/main.tsx`. Keep workspace state and Tauri calls in `src/app/`, feature code in `src/features/`, and reusable parsing logic in `src/core/`. Fonts and paper textures live in `src/assets/`.

The Rust backend lives in `src-tauri/src/`. Register new commands in `lib.rs`. For file operations, resolve access tokens through the existing Rust stores. Never accept arbitrary paths from the webview.

`mobile/` contains Mino Reader for Android. Both apps use `crates/remote-protocol/` for phone viewing.

## Build, Test, and Development Commands

Use arm64 Rust, Xcode Command Line Tools, and the Node version in `.nvmrc`. Run commands from the repository root.

- `npm ci` installs locked dependencies. `npm run archcheck` verifies the arm64 toolchain.
- `./start.sh` launches the desktop app with hot reload on port 1420. For browser preview without Rust commands, use `npm run dev`.
- `npm run typecheck` checks both frontends. `npm run build` also bundles the desktop frontend.
- `./build.sh` clears previous release output, builds Mino.app, and verifies the archive.
- `mobile/build-android.sh` produces an arm64 APK in `mobile/dist-apk/`.

## Coding Style & Naming Conventions

Use strict TypeScript, two-space indentation, single quotes, and no trailing semicolons. Name React components in PascalCase and hooks in camelCase starting with `use`. Follow Rust’s four-space indentation and snake_case function names. No JavaScript linter or formatter is configured.

## Testing Guidelines

Run `npm test` for all Vitest suites or `npx vitest run tests/link-safety.test.ts` for one file. Name suites `tests/<feature-name>.test.ts`. Put shared stubs in `tests/helpers/` and register new fixtures in `tests/fixtures/manifest.json`.

Add regression tests for fixes. Keep Rust tests in inline `#[cfg(test)]` modules. Run `cargo test --lib --manifest-path src-tauri/Cargo.toml` for desktop or substitute `mobile/src-tauri/Cargo.toml` for Android. No percentage threshold is configured. Follow `doc/05-验收与发布.md` for manual checks such as Finder integration and Chinese input.

## Commit & Pull Request Guidelines

Write an imperative English subject describing the outcome. Follow the pattern of `Open a file or folder by pasting its path (T139)` and include a task ID when applicable.

In pull requests, describe the user-visible change, link related issues or tasks, and list automated results separately from manual checks. Include screenshots for visible UI changes.
