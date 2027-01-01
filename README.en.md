<p align="center"><img src="doc/images/readme-icon.png" width="128" height="128" alt="The Mino app icon"></p>

<h1 align="center">Mino</h1>

<p align="center"><a href="README.md">简体中文</a> · <b>English</b></p>

**In the age of AI there is more Markdown than ever. It deserves a good place to be read.**

Plans, reports, reading notes, technical documents: nearly everything an AI writes is Markdown. There is more of it every day, and it keeps getting longer, yet most of the time we read it as source full of symbols in an editor, or as a plain web page in a preview pane. Mino is a local Markdown reader and editor that puts its effort into reading, so these documents read like a typeset book:

- **Typeset for reading**: sixteen reading styles (White, Off-white, High Contrast, Terracotta, Book Page, Xuan Paper, Parchment, Kraft, Bamboo, Peach, Linen, Moonlight, Cotton, and three night styles) with paper texture, and layouts (academic, official, technical, typewriter) that go with any paper; Chinese, Western and code fonts chosen separately, with fourteen bundled fonts such as Source Han Serif and LXGW WenKai that work offline; adjustable line width, paragraph spacing and first-line indent, and Western layout for a mostly-Western document.
- **Diagrams and code get the same care**: Mermaid diagrams in eight looks, including the hand-drawn Marker, Pencil, Chalk and Fountain Pen; code highlighting in seven color schemes, or colors you set role by role.
- **Edit where you read**: press `⌘⇧R` to edit the typeset page itself, WYSIWYG; pasted images go into an `assets/` folder beside the document when you save.
- **More than Markdown**: 67 file extensions in all. Markdown; plain text, with UTF-8, UTF-16, GB18030 and Big5 recognized; 50 kinds of source and configuration files such as JSON, YAML, Python, Rust and Swift, with highlighting and line numbers, and CSV/TSV shown as tables; read-only PDF; and 12 image formats such as PNG, JPG, GIF, WebP and SVG.
- **Keep reading on your phone**: with Phone Viewing on, an Android phone on the same Wi‑Fi reads the folders you share with Mino Reader, laid out as on the Mac, and files read once stay readable offline.
- **Offline by default**: the AI assistant and Phone Viewing are the only features that go online, and both are off until you turn them on. Your documents stay on your own computer.

> **Platforms**: Mino is developed and used mainly on macOS on Apple Silicon. It can be built from source for Windows 10/11 (x64), where the core works (opening, editing, saving, folders, drafts, HTML export, the AI assistant); PDF export, printing, Phone Viewing and command-line export are [not available there yet](#build-on-windows). It has never been compiled for Linux.

![A document read in the Parchment style: the file sidebar on the left, tabs above, and the outline, font, AI, day/night and edit buttons on the right](doc/images/readme-reading.jpg)

> **Current version: v1.1.0** (2026-11-21, [changelog](CHANGELOG.en.md)). The features are complete, the automated tests pass and the author uses it daily. Native behavior (opening from Finder, Chinese input methods, PDF export and printing, performance) has not yet been checked item by item on a device. There is no download: you build it from source, and the resulting `.app` is unsigned and not notarized. Keep a copy of important documents.

[Features](#what-it-does) · [Diagrams](#diagrams) · [Safety and privacy](#your-documents-are-safe) · [Build and run](#build-and-run-from-source) · [Shortcuts](#shortcuts) · [Limits](#limits) · [Development](#development)

The interface is available in Simplified Chinese and English; the screenshots show the Chinese one.

## What it does

**Writing**
- WYSIWYG editing (built on Milkdown/Crepe): headings, lists, tasks, quotes, tables, code blocks, links and images. You can switch to the source at any time.
- An image you paste or drop is written to an `assets/` folder beside the document when you save, and the Markdown holds only the relative path.
- Text transforms: spaces between Chinese and Western text, full-width or half-width punctuation, letter case.
- Content that cannot be edited visually without risk, such as math and directives, opens in a source-protected mode: a sanitized preview is shown and the file is saved exactly as it was.

**Reading**
- A document opened from Finder or the sidebar starts in reading mode: the editing controls are hidden, progress is shown, Space turns the page, and a click enlarges an image.
- Sixteen reading styles: White, Off-white, High Contrast, Terracotta, Book Page, Xuan Paper, Parchment, Kraft, Bamboo, Peach, Linen, Moonlight, Cotton, and three night styles (Night Blossom, Indigo, and Warm Gray). They can follow the system appearance.
- Five layouts (standard, academic, official, technical, typewriter) chosen apart from the paper; `> [!NOTE]` alerts, a `[TOC]` table of contents, quote styles, rounded tables and focus mode.
- Chinese, Western and code fonts are chosen separately. Bundled and usable offline: Source Han Serif, LXGW WenKai, Source Han Sans, Zhuque Fangsong, ChillKai, Long Cang and Ma Shan Zheng; Source Serif, Literata, EB Garamond and Inter; JetBrains Mono, Fira Code and Source Code Pro. Fonts installed on your Mac can be used too.
- Line width, paragraph spacing, first-line indent and table style are adjustable; number columns align right, and a mostly-Western document gets Western layout.
- Code highlighting comes in seven color schemes, or in colors you set role by role, kept separately for day and night.
- Pinch on the trackpad to zoom the page. The settings are a window of their own, so they can sit on another display while you watch the document change.

![The appearance panel: twelve reading styles, line spacing and page width, font size, and the Chinese, Western, code and system fonts](doc/images/readme-appearance.jpg)

### Diagrams

A Mermaid code block is drawn as a diagram, in one of eight looks: On the Page, Architecture, Marker, Pencil, Chalk, Sci-fi, Fountain Pen and Colorful. Within a look you can change the color scheme, the label font, and the pattern and routing of the edges. Exported HTML and PDF use the same choices.

- In the hand-drawn looks (Marker, Pencil, Chalk, Fountain Pen) lines waver and overshoot their corners, and a redraw is always identical. Labels can be set in a running or a brush-written regular script.
- `:name:` in a label inserts an icon; cloud, burst and bare-text nodes are drawn as remarks.
- A diagram always fits the page width and never scrolls sideways. In reading mode a click opens it in a viewer, fitted to the window.

| Chalk | Fountain Pen |
| --- | --- |
| ![The Chalk look in the diagram settings: colored chalk lines on a blackboard](doc/images/readme-diagram-chalk.png) | ![The Fountain Pen look in the diagram settings: ink lines on squared paper, with the color schemes below](doc/images/readme-diagram-pen.png) |

**Managing files**
- The sidebar holds several folders at once, with full-text search, new file, rename, move by dragging, and move to Trash. Moving a Markdown file takes the images it refers to along.
- Tabs and windows: drag a tab out of the window to give it a window of its own.
- Documents, tabs and the sidebar have context menus. With text selected, the menu offers formatting, Copy as Markdown, Find and the AI actions.

**More than Markdown**
- Plain text (`.txt`, `.log` and others): UTF-8, UTF-16, GB18030 and Big5 are recognized, and the file is saved in the encoding it had.
- Source and configuration files (JSON, YAML, TOML, Python, Rust, Swift, Go, Shell and dozens more): syntax highlighting and line numbers; CSV and TSV can be shown as tables.
- PDF: read-only, with zoom, text selection, the bookmark outline, find, and the page you were on remembered.
- Images (PNG, JPG, GIF, WebP, BMP, SVG, ICO, TIFF, HEIC, AVIF): shown as they are; pinch to zoom, drag to pan, and double-click to switch between fitting the window and actual size.

**Export and print**
- Markdown with its image folder, Markdown text only, or self-contained HTML that carries the export style and the fonts it needs and loads nothing remote.
- Export PDF: every page is filled with the paper color of the export style, night styles included; text can be selected and links work. The export style is "current style" or "plain white", chosen in the settings.
- Print (`⌘P`) uses the system print panel. It is print-friendly (white, to save ink) by default and can be set to match the screen.

**Export from the command line**

```sh
/Applications/Mino.app/Contents/Resources/bin/mino export notes.md --to pdf
mino export notes.md --to html --style kraft -o out.html
```

- Exports one Markdown, text or source file to PDF or HTML: the same page the window exports, in Mino's current settings; `--style` changes the style for that export only. No window, no Dock icon, no network, and it works while Mino is open.
- Without `-o` the file is written beside the source; an existing file is replaced only with `--force`. It reads what is saved on disk, and only local images in the document's folder.
- On success it prints the path of the output and exits with 0; a failed export is 1, a wrong command 2. `mino --help` lists every option and style.
- To type just `mino`, link it once (use a folder in your `PATH`): `ln -s /Applications/Mino.app/Contents/Resources/bin/mino /opt/homebrew/bin/mino`

**AI assistant (optional, off by default)**
- For the whole document: summary, key points, key concepts, background, or a question of your own.
- For selected text: explain, translate, rewrite, continue.
- Works with DeepSeek, OpenAI and other OpenAI-compatible services, with your own API key.

**Phone Viewing (optional, off by default)**
- While the Mac is busy, read its documents on an Android phone with Mino Reader, on the same Wi‑Fi. Delete what you no longer need from the phone, and the file goes to the Mac's Trash.
- In Settings › Phone Viewing, turn it on and set a password. Folders open in Mino are shared with phones automatically (this can be turned off), and other folders can be added. The phone lists the Macs on the Wi‑Fi: tap one and enter the password once, with nothing to do on the Mac; after that the app connects by itself.
- Pages look as on the Mac: 16 styles, layouts, alerts, contents, code colors, Mermaid, math and images; text and source files are highlighted, PDFs page and zoom. The "Aa" panel changes style, size, line spacing, alignment and day/night on the phone alone; by default it follows the Mac. A folder is a full tree that opens in place; while reading, the bars slide away, with progress and the previous and next file at hand, and diagrams and images open full screen to zoom.
- The phone remembers where you left each file, keeps an offline copy of what you read (marked as such when the Mac is away), offers a refresh when the Mac's file changes, and searches a shared folder. Offline Documents deletes copies kept on the phone one at a time, several at once, or all.
- An option keeps the Mac from idle sleep while Phone Viewing is on; it is off by default.

## Your documents are safe

- **Offline by default.** With AI off, the app sends no network requests. Fonts, paper textures and highlighting data are installed with it.
- **Saving keeps the previous version.** Mino writes files atomically and flags conflicts with external edits. It keeps one previous version per file in `~/Library/Application Support/app.mino.markdown/backups/`. To recover it, press `⌘⇧G` in Finder, open that folder, find the backup by its original name, copy it elsewhere and restore the original filename. Mino leaves any `.mino-backup-*.bak` files from older releases untouched.
- **An unexpected quit is recoverable.** Unsaved edits are written to a draft, and the next launch offers to restore it.
- **The interface has no file or network access.** All disk access goes through the Rust side, and only to files you granted through a dialog, a drop or Finder.
- **A phone reads only the folders you share.** Phone Viewing is off by default and, when on, listens on LAN addresses only. A phone connects only with the password you set on the Mac (the Mac keeps a salted hash of it, and ten wrong tries lock it for ten minutes); every request then carries the key it was given. The connection is encrypted with the Mac's own certificate, which the phone records on first connection and trusts from then on. Devices on the local network are trusted by default and the password is the only gate, so choose one others cannot guess. Paths outside a shared folder, symbolic links and hidden files are refused, and a phone cannot edit anything. The one change it can make is moving a file or folder to the Mac's Trash; turn off Let Phones Delete Files in the settings to stop that (it is on by default). A phone removed in the settings can no longer connect.
- **AI goes online only after you agree.** Once you turn it on and consent in the settings, the text you submit is sent to the service you configured. The key is kept in the macOS Keychain and only the Rust process makes the request. Your key pays for the usage, and an answer may be wrong.

## Build and run from source

You need:

- A Mac with Apple Silicon. The bundle declares macOS 12.0 as its minimum, but it has only been built and used on macOS 27; earlier versions are unverified.
- arm64 builds of Node.js ≥ 22 (`.nvmrc` pins 22.23.2) and Rust, and the Xcode Command Line Tools.

```sh
git clone https://github.com/bobby5688/MinoMarkdown.git
cd MinoMarkdown
npm ci --no-audit --no-fund
npm run archcheck   # confirms Node, Rust and the Tauri CLI are arm64
./install.sh        # builds the release, installs it to /Applications and opens it, then removes build output
```

Mino Reader for Android also needs the Android SDK, an NDK, Java 17 and `rustup target add aarch64-linux-android`. `mobile/build-android.sh` builds it into `mobile/dist-apk/` (a release APK signed with the key in `MINO_ANDROID_SIGNING_DIR` when that is set, a debug APK otherwise); install it with `adb install`.

`./install.sh` first runs `./build.sh` for a clean release build, then installs `Mino.app` to `/Applications` (replacing an installed copy; a running Mino is asked to quit, and you can save in its prompt), opens it, and finally runs `./clean.sh` to remove all build output. It changes no version, and does not commit or push. To get the package without installing it, run `./build.sh`: the output is `src-tauri/target/release/bundle/macos/Mino.app` and a ZIP in `dist-package/`.

### Build on Windows

You need Windows 10/11 (x64), Node.js ≥ 22, Rust with the MSVC toolchain, the "Desktop development with C++" workload of the Visual Studio 2022 Build Tools, and the WebView2 runtime (part of Windows 11). In PowerShell:

```powershell
.\install.bat                                       # build, install for this user, launch Mino and clean build output
powershell -ExecutionPolicy Bypass -File build.ps1   # makes src-tauri\target\release\bundle\nsis\Mino_<version>_x64-setup.exe
npm run tauri -- dev                                 # development
```

You can also double-click `install.bat` at the repository root. It builds a fresh installer, asks the installed Mino to close and waits up to 120 seconds while you handle unsaved documents. It uses `%LOCALAPPDATA%\Mino` or the existing installation directory, updates even the same version, and checks the installed executable's SHA-256 before launching it.

Cleanup removes the desktop `dist`, `src-tauri\target` (including the installer and Rust build cache), generated schemas and Vite caches. It keeps npm dependencies. Use `.\install.bat --keep-build` to retain the installer and caches or `.\install.bat --dry-run` to preview the steps.

The installer is not signed, so SmartScreen may warn about an unknown publisher. What differs from macOS:

- Shortcuts use `Ctrl` for `⌘` and `Alt` for `⌥`. API keys are kept in the Windows Credential Manager, deleted files go to the Recycle Bin, and previous versions are in `%APPDATA%\app.mino.markdown\backups\`.
- PDF export, printing, Phone Viewing, command-line export and Open Path… are not available yet. For a PDF, export HTML and print it from a browser.
- Only `.md` and `.markdown` are associated with Mino; making it the default app is done in the system's settings.

### First use

1. The app starts with an empty untitled document. Type, then press `⌘S` and choose where to save.
2. Press `⌘O` to open a `.md` file, or drag a file or folder in from Finder: a document opens in reading mode, and a folder appears in the sidebar.
3. Press `⌘⇧R` to edit, and `⌘S` to save. Images in the text are saved in `assets/` beside the document.
4. Choose a reading style and fonts in Settings… (`⌘,`) in the app menu. A change shows at once.

## Shortcuts

| Action | Shortcut |
| --- | --- |
| New document / new window | `⌘N` / `⌘⇧N` |
| Open file / open folder | `⌘O` / `⌘⇧O` |
| Save / Save As / close tab | `⌘S` / `⌘⇧S` / `⌘W` |
| Switch between reading and editing | `⌘⇧R` |
| Find and replace | `⌘F` |
| Body text / heading 1–6 | `⌘⌥0` / `⌘⌥1`–`⌘⌥6` |
| Bold / italic / strikethrough / inline code / link | `⌘B` / `⌘I` / `⌘⌥X` / `⌘E` / `⌘K` |
| Bullet list / numbered list / quote / code block | `⌘⌥8` / `⌘⌥7` / `⌘⇧B` / `⌘⌥C` |
| Larger / smaller / reset text size | `⌘=` / `⌘-` / `⌘0` |
| Print / settings | `⌘P` / `⌘,` |

Export (Markdown, plain text, HTML, PDF), source mode, and the toolbar, sidebar and outline switches are in the menu bar and have no default shortcut.

## Limits

- A document may be up to 20 MiB, a PDF up to 200 MiB, and an image up to 20 MiB or 40 million pixels. Markdown over 2 MiB opens source-protected.
- A document of 200,000 characters or more that opens in reading mode shows its beginning first, and is loaded into the editor only when you start editing.
- Images can only be viewed, not edited or converted; whether HEIC and AVIF can be shown depends on the system. Phone Viewing does not list image files.
- PDFs are read-only; scripts in them do not run, and there is no OCR. An exported PDF has no header or page numbers, and the paper texture is not exported (only its color).
- The sidebar has no permanent delete, and cannot rename or delete a folder that is not empty.
- Drafts are saved at intervals, so the last few seconds of typing may be lost in a sudden power cut.
- A local build is unsigned, so macOS may ask for Keychain access again after a rebuild.
- Phone Viewing exists for Android only, cannot edit, and works only on the same local network. The phone keeps no offline copy of PDFs, and offline it cannot open a file it has not read. The phone's look and the whole flow on a real phone are not yet verified by hand.

The fuller account of risks and the verification state of each feature is in the [progress record](doc/06-开发进度.md) and the [acceptance steps](doc/05-验收与发布.md) (both in Chinese). What changed in each version is in the [changelog](CHANGELOG.en.md).

## Development

```sh
npm run typecheck                                       # TypeScript check
npm run test                                            # Vitest tests
cargo test --lib --manifest-path src-tauri/Cargo.toml   # Rust tests
mobile/build-android.sh                                 # Mino Reader for Android (arm64 APK)
./start.sh                                              # development: Vite hot reload and a debug build of the app (Ctrl-C to stop)
./build.sh                                              # clean release build and ZIP; never changes the version
./install.sh                                            # build.sh, install to /Applications, open, then clean.sh
npm run dev                                             # the interface alone in a browser (no Rust commands)
./clean.sh                                              # remove debug and release output, packages and leftover test folders; keeps node_modules (--deps removes it, --dry-run only lists)
```

Built with Tauri 2 (Rust), React 19, TypeScript, Milkdown/Crepe, CodeMirror, PDF.js and Mermaid. [CLAUDE.md](CLAUDE.md) describes the code structure, the module boundaries and the conventions, including which shared functions to look for before writing a new one. The product plan, technical design and development plan are in Chinese and start at the [document index](doc/README.md).

## License

Mino is released under the [MIT License](LICENSE). The bundled fonts and third-party dependencies keep their own licenses (for the fonts, e.g. the SIL OFL 1.1) and are not covered by it. The licenses of third-party dependencies are listed for [npm packages](doc/licenses/dependency-licenses.tsv), [Rust crates](doc/licenses/rust-dependency-licenses.tsv) and the [bundled fonts](doc/licenses/bundled-font-licenses.tsv); the check of the license texts is recorded in the [license text audit](doc/licenses/license-text-audit.md).

## AI models used in development

The code was written with the help of AI coding assistants, using these models: Claude Fable 5.2, Claude Opus 5.5, GPT SOL 6.1 and Astra 6.2.
