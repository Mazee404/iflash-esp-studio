# iFlash ESP Studio

A lightweight **ESP32 / ESP-IDF flasher** written in **Rust** with a modern dark GUI (egui/eframe) and a blue/azure theme. It compiles a project from source or flashes a prebuilt `.bin` file, detects ESP32 boards on USB/serial ports, flashes them **natively** with [`espflash`](https://crates.io/crates/espflash) compiled into the binary (no Python and no `esptool` needed for flashing), streams all output into a built-in terminal and can update itself from GitHub Releases.

**Dev by Maze404 & Opencode.**

![iFlash ESP Studio screenshot](docs/Screenshot_3.png)

## Features

- **1 · Firmware source** — choose between:

  - **Build from source**: pick an ESP-IDF project folder (built-in picker, no GTK/portal dependency) and run `idf.py build`; while compiling the button becomes **Cancel**, which terminates the whole process group (`idf.py`, CMake, Ninja, the compiler). Building still needs a local ESP-IDF installation and its Python environment.
  
  - **Prebuilt .bin**: load an already compiled firmware `.bin` and flash it **without compiling** — pick the file with the built-in picker, type its path or drag & drop it onto the window. The flash offset is configurable (hex `0x…` or decimal, default `0x0`, must be a multiple of 4). This mode needs **no Python, no ESP-IDF and no `esptool`**: everything is handled natively by `espflash` inside the app.
  
- **2 · Device & flash** — automatic scan every 2 seconds (or manual) with port classification by USB VID: Espressif `303A` (native USB/JTAG), CP210x, CH340/CH9102, FTDI, PL2303. The best port is selected automatically and ports are sorted by compatibility. The **Flash to device** panel (section **3**) now lives on the right side of the same card to save vertical space:

![iFlash ESP Studio screenshot](docs/Screenshot_4.png)

  - **Build from source**: writes the images listed in `build/flasher_args.json` (`bootloader`, partition table, application) using the native `espflash` engine. If there is no build output yet, the panel tells you to press **Compile** first.
  
  - **Prebuilt .bin**: writes the selected `.bin` at the chosen offset with `espflash` (`write_bin_to_flash`), including the flasher stub, verification and a hard reset of the board at the end. The serial port is opened directly (460800 baud) — no subprocess, no Python.
  - Native flashing runs on a background thread and streams connection, chip, write progress, verification and result lines into the terminal. A flash write cannot be interrupted safely mid-way, so **Cancel** is shown only for cancellable subprocess jobs (Build).
  
- **Terminal** — real-time stdout/stderr, ANSI sequences stripped, colour-coded lines (errors red, warnings yellow, successes green, app messages blue), auto-scroll, **Copy** to clipboard and **Clear**. After a failed command or flash a practical hint is shown (port permissions, BOOT mode, compile errors, Python environment, ...).

- **Terms of Use & Disclaimer** — shown on first start and must be explicitly accepted (with a **Quit** button to decline). It can be reopened at any time from **Settings → Terms & License**. Acceptance is saved in the configuration file.

![iFlash ESP Studio screenshot](docs/Screenshot_1.png)

![iFlash ESP Studio screenshot](docs/Screenshot_2.png)

- **Settings** — detects ESP-IDF and the Python environment, with overridable paths, and contains the update panel: current version, **Check now**, **Install update**, automatic startup check toggle and download progress.

- **History** — accessible from the **History** button in the header: a persistent log of completed builds, prebuilt `.bin` flashes and source-image flashes, showing date/time, project or firmware file (with flash offset), serial port, duration and outcome (**Success**, **Failed** or **Cancelled**). Entries are kept newest first (up to 200) in `history.tsv` and can be cleared from the window.

![iFlash ESP Studio screenshot](docs/Screenshot_5.png)

- **Automatic updates** — background check of GitHub Releases at startup (configurable with `auto_update`), version comparison, download with progress and atomic replacement of the running AppImage (or executable), applied on the next start. When a new version is found the header shows an **Update vX.Y.Z** button.

![iFlash ESP Studio screenshot](docs/Screenshot_6.png)


- **Dark blue theme** with an eye-friendly azure accent, laid out to stay usable on small screens (resizable terminal panel, two compact cards instead of three).

- **Application icon** — the blue chip logo in the header is also the window/taskbar icon and the AppImage/desktop icon (`packaging/iflash-esp-studio.png`).

- **Self-contained AppImage** for Linux x86_64 with desktop entry and icon, built by `scripts/build-appimage.sh`.

## License

Released under the **MIT License** — see [LICENSE](LICENSE). The software is provided “as is”, without warranty of any kind; use it at your own risk. Flashing firmware can damage hardware or corrupt data; the authors are not liable for any damage or data loss.

## Requirements

- **Rust** stable (edition 2021, `rust-version = "1.95"`), installable from <https://rustup.rs>.
- **Flashing** (both `.bin` and source builds): only a serial port with permission to access it. No Python, no `esptool`, no ESP-IDF required. `espflash` and `serialport` are compiled into the binary.
- **Building from source**: **ESP-IDF v5.x** installed (with `export.sh` on Linux/macOS or `export.bat` on Windows) and its tools (`idf.py` and the ESP-IDF Python environment).
- **Linux**: graphics libraries needed at build time (X11/Wayland, OpenGL/EGL, `libxkbcommon`, etc. — usually already present on a desktop; on Debian/Ubuntu: `libgl1-mesa-dev libx11-dev libxkbcommon-dev libwayland-dev`). No `libudev`, `pkg-config`, GTK or portal required: ports are read directly from `/sys/class/tty`.
- Serial port access: your user must be able to read/write `/dev/ttyACM0`, `/dev/ttyUSB0`, etc. (usually the `dialout` group).

## Build and run

```bash
cargo run --release
```

or, to produce just the binary:

```bash
cargo build --release
./target/release/iflash-esp-studio
```

The release binary is size-optimised (`opt-level = "z"`, LTO, strip).

### AppImage (Linux x86_64)

```bash
scripts/build-appimage.sh
```

The script builds the release binary, stages an AppDir (`usr/bin`, desktop file, 256×256 icon, AppRun, metainfo), downloads `appimagetool` once into `~/.cache/iflash-esp-studio-tools` and writes:

```
dist/iFlash-ESP-Studio-x86_64.AppImage
```

`dist/` is ignored by git. Run the AppImage with:

```bash
chmod +x dist/iFlash-ESP-Studio-x86_64.AppImage
./dist/iFlash-ESP-Studio-x86_64.AppImage
```

On systems without FUSE (e.g. minimal containers) run it with `APPIMAGE_EXTRACT_AND_RUN=1 ./dist/iFlash-ESP-Studio-x86_64.AppImage`. The AppImage bundles the binary and its desktop entry/icon; it still uses the system ESP-IDF when you choose to build from source. When running from an AppImage, the updater replaces the `.AppImage` file itself (`$APPIMAGE`) atomically, so it must be in a writable directory (for example `~/Applications` or `~/bin`).

## Quick start

0. **First start** — read the Terms of Use & Disclaimer, tick the confirmation checkbox and press **I understand and accept** (or **Quit** to exit).
1. **Firmware source** — on first start the project folder is empty: type the path (e.g. `~/esp/my-project`) or press **Browse…** and select the folder containing `CMakeLists.txt`. If the file has `project(name)`, the card shows “Project valid · name — ready to build”. Press **Compile**.
   To flash without compiling, switch to **Prebuilt .bin**, choose the `.bin` file (or drop it onto the window) and set the flash offset (`0x0` for a merged image with bootloader + partition table + app, `0x10000` for a standalone app `.bin`).
2. **Device & flash** — plug in the board with a data cable. Within a couple of seconds it appears in the list; click a row to select it (the recommended one is already selected). **Scan** forces an immediate refresh; the **Auto** checkbox toggles periodic scanning.
3. **Flash** — press **Flash** in the right-hand panel of card 2. The terminal shows the native `espflash` progress and the outcome; at the end of flashing the board reboots.
4. **Terminal** — resize it by dragging its top edge, copy all text with **Copy** or clear it with **Clear**.

## Native flashing (espflash)

Flashing is implemented in `src/flash.rs` using the `espflash` crate (`default-features = false`, feature `serialport`) and runs in-process on a background thread:

1. `serialport::new(port, 115_200).flow_control(FlowControl::None).open_native()` opens the port.
2. `Connection::new(..., ResetAfterOperation::HardReset, ResetBeforeOperation::DefaultReset, 460800)` + `Flasher::connect(..., use_stub = true, verify = true, skip = false, baud = Some(460800))` synchronises with the ROM bootloader, uploads the flasher stub, detects the chip and switches to 460800 baud.
3. `.bin` mode calls `write_bin_to_flash(offset, &data, &mut progress)`.
   Build mode reads `build/flasher_args.json`, loads every file from `flash_files`, sorts by offset and calls `write_bins_to_flash(&segments, &mut progress)`.
4. Progress callbacks report writing percentage, verification and completion on the terminal; the stub hard-resets the board when done.

Errors are mapped to readable messages and the existing failure hints (port permissions, BOOT mode, cable, connection) cover the native engine too (e.g. `Could not open serial port`). The side effect is that the app binary is bigger (several MB) than a pure `esptool` wrapper, but it has no external Python dependency.

## ESP-IDF environment detection (only needed for Build)

The app looks for `export.sh` (or `export.bat` on Windows) in this order:

1. the path set in **Settings** (if filled in);
2. the `IDF_PATH` environment variable;
3. `~/esp/esp-idf`, `~/esp-idf`, `~/.espressif/esp-idf`;
4. `/opt/esp-idf`, `/usr/local/esp-idf` (on Windows `C:\Espressif\frameworks\esp-idf`).

The version is read from `tools/cmake/version.cmake` and shown in the pill at the top.

For the Python environment: if a path is set in **Settings** it is used; otherwise `IDF_PYTHON_ENV_PATH`, otherwise the app looks in `~/.espressif/python_env/` for an environment that can import `idf_component_manager` and `click` (avoiding half-installed venvs). The selected path is passed to `export.sh` via `IDF_PYTHON_ENV_PATH`. `esptool` is **not** required by the app anymore.

Build commands are executed as:

```bash
# Linux / macOS, inside the project folder
bash -c '. "$1" >/dev/null 2>&1 || { echo "Failed to load ESP-IDF environment: $1"; . "$1"; exit 1; }; shift; exec "$@"' \
     iflash-esp-studio /path/to/esp-idf/export.sh idf.py build
```

```bat
:: Windows
call "C:\Espressif\frameworks\esp-idf\export.bat" && idf.py build
```

Flashing does not spawn any subprocess. The **Settings** window lets you override **ESP-IDF path** and **Python environment**, re-run detection with **Detect now**, manage updates and view the **Terms & License**.

## Automatic updates

- On startup (when `auto_update` is enabled, true by default) and when pressing **Check now**, the app queries the GitHub Releases API configured in `src/updater.rs` (`https://api.github.com/repos/mazee404/iflash-esp-studio/releases/latest`). The endpoint is configurable: set **Settings → Updates → Update feed URL** (saved as `update_api` in the config file), or set the `IFLASH_UPDATE_API` environment variable, which takes precedence over the Settings field. For example, launch from a terminal with `IFLASH_UPDATE_API="https://api.github.com/repos/OWNER/REPOSITORY/releases/latest" ./iFlash-ESP-Studio-x86_64.AppImage`. Leave both empty to use the built-in default shown above. The feed must be publicly reachable and contain at least one published release; **Use default** clears the Settings field.
- The latest `tag_name` is compared numerically (semver-style) with the running version (`CARGO_PKG_VERSION`, currently `0.3.0`). If it is newer, the header shows **Update vX.Y.Z** and the Settings panel shows the release version and asset.
- **Install update** downloads the matching asset (`.AppImage` with the current architecture on Linux, otherwise a raw executable asset) into a temporary file next to the target, reports progress, sets mode `755` and atomically renames it over the current AppImage (`$APPIMAGE`) or executable. The panel then shows “Restart the app to use it”.
- Network errors, missing releases (HTTP 404) and unwritable install paths are reported gracefully in the update panel and terminal; a failed automatic check never interrupts startup.

## History

Every build and flash that actually runs is recorded when it finishes (`src/history.rs`):

- **Build** — project name and folder, outcome and duration;
- **Flash .bin** — firmware file name and offset (e.g. `pocketos.bin @ 0x10000`) and serial port;
- **Flash images** — project name (for source builds) and serial port.

Each row shows the timestamp, duration and a coloured outcome pill (**Success**, **Failed**, **Cancelled**). The log is stored in `history.tsv` next to the configuration file, newest first, capped at 200 entries; **Clear history** removes all entries. Builds or flashes rejected before starting (invalid project, invalid `.bin`, no port selected) are not added.

## Configuration

Settings are stored in a plain `key=value` file:

| System | Path |
|---|---|
| Linux | `$XDG_CONFIG_HOME/iflash-esp-studio/config.txt` (usually `~/.config/iflash-esp-studio/config.txt`) |
| macOS | `~/Library/Application Support/iflash-esp-studio/config.txt` |
| Windows | `%APPDATA%\iflash-esp-studio\config.txt` |

On first start the old `esp-flash-studio/config.txt` (from the previous name *ESP Flash Studio*) is migrated automatically if the new file does not exist yet.

Keys: `project_dir`, `idf_path`, `python_env`, `auto_scan`, `terms_accepted`, `use_bin`, `bin_path`, `bin_offset`, `auto_update`, `update_api`.

The operation history is stored alongside the config file as `history.tsv` in the same directory (e.g. `~/.config/iflash-esp-studio/history.tsv`).

## Cross-platform notes

- **Linux**: current development and test platform, distributed as an x86_64 AppImage in addition to the plain binary. Port scan via sysfs, no native dependency beyond eframe's graphics libraries and the serial port access.
- **macOS / Windows**: the code is already prepared (`serialport` with `default-features = false`, `export.bat`/`cmd` commands on Windows, local time with `GetLocalTime`, no extra console in release builds on Windows, updater replaces `current_exe()` outside AppImage) but **has not yet been compiled or tested** on those systems. Building on macOS/Windows requires the standard Rust toolchain and network access to fetch crates. The AppImage build script is Linux x86_64 only.

## Troubleshooting

- **“Port not accessible” / `Could not open serial port` / `Permission denied`**
  Close any open serial monitor (`idf.py monitor`, `screen`, `minicom`, ...). On Linux add your user to the `dialout` group and log in again:
  `sudo usermod -aG dialout $USER`.
- **The board does not respond (`Failed to connect`, `Wrong boot mode`, `No serial data received`)**
  Hold the **BOOT** button while starting the flash, then release it. Check that you are using a USB data cable (not charge-only) and the correct port. Some boards with native USB (VID `303A`) may need BOOT pressed twice.
- **“No build output yet: press Compile in step 1 first”**
  Source-mode flashing writes the images from the last ESP-IDF build (`build/flasher_args.json`). Press **Compile** in card 1 first, or switch to **Prebuilt .bin** and select an already built firmware file (plus the correct offset).
- **“Failed to load the ESP-IDF environment” / `idf.py: command not found`**
  Check the path in **Settings** (it must contain `export.sh`/`export.bat`) and press **Detect now**. This is only needed for building from source, not for flashing.
- **`No module named ...` / incomplete Python environment**
  Set a working environment in **Settings** (e.g. `~/.espressif/python_env/idf5.5_py3.12_env`) or reinstall the tools with `./install.sh` inside ESP-IDF.
- **`Invalid flash offset`**
  The offset must be a multiple of 4, in hex (`0x…`) or decimal, e.g. `0x0` or `0x10000`.
- **Compile errors**
  The red lines with `error:` in the terminal show the file and cause; scroll up (uncheck **Auto-scroll**) and use **Copy** to paste the output elsewhere.
- **Update check says “No published release found (HTTP 404)”**
  The configured GitHub repository has no published release yet, or `IFLASH_UPDATE_API` points to an unreachable feed. This is harmless; check `IFLASH_UPDATE_API` or the releases page.
- **Update installation fails with “Could not replace …”**
  The AppImage/executable is in a read-only directory (e.g. `/opt` or a mounted image). Move it to a writable folder such as `~/Applications` and try again.
- **The AppImage does not open / FUSE missing**
  Run with `APPIMAGE_EXTRACT_AND_RUN=1 ./iFlash-ESP-Studio-x86_64.AppImage`, or install `libfuse2`.
- **The window does not open / graphics issues on Wayland**
  Try launching with `WAYLAND_DISPLAY= ./target/release/iflash-esp-studio` to use X11/XWayland.

## Project structure

```
src/
  main.rs        eframe startup, window title/app id
  app.rs         app state, layout (cards 1–2), terminal, Settings/History windows, terms, updates UI, hints
  theme.rs       dark blue palette, egui style and widgets (pills, buttons, cards, rows)
  esp.rs         ESP-IDF/Python detection and `idf.py build` command construction
  flash.rs       native flashing with espflash (prebuilt .bin and ESP-IDF build images)
  updater.rs     GitHub release check, version comparison, download and atomic self-replace
  history.rs     persistent build/flash history (TSV storage, parsing, formatting)
  icon.rgba      64×64 window icon (same artwork as packaging/iflash-esp-studio.png)
  job.rs         process execution with cancellation, background jobs, output streaming, ANSI stripping
  ports.rs       port scanning (sysfs on Linux, serialport elsewhere) and compatibility
  path_picker.rs built-in folder / .bin file picker
  config.rs      config.txt reading/writing (with migration from the old app name)
  util.rs        paths, ~, time/date, config and history paths, formatting helpers
packaging/
  iflash-esp-studio.desktop   desktop entry
  iflash-esp-studio.png       256×256 application icon
scripts/
  build-appimage.sh           builds dist/iFlash-ESP-Studio-x86_64.AppImage
docs/
  Screenshot_1.png–Screenshot_6.png  application screenshots used by this README
```

## Testing

```bash
cargo test
```

Unit tests cover project name parsing, output classification/colouring, hints for common failures, port compatibility sorting, flash offset parsing, `.bin` validation, build command construction, native flash argument building (`flasher_args.json` parsing and error handling), updater version/feed/asset selection and history storage/formatting.

## FAQ

### Do I need Python, ESP-IDF or esptool to flash a board?

**No.** Flashing (both a prebuilt `.bin` and the images of a previous source build) is done natively by `espflash` compiled into the application: no Python, no `esptool`, no ESP-IDF. A local ESP-IDF installation and its Python environment are only needed when you press **Compile** to build a project from source.

### Is the flasher really embedded? Does it need a separate manual/automatic update from Espressif?

Yes — the flashing engine (`espflash`) is compiled directly into the iFlash ESP Studio executable. There is no Python, no `esptool` and no separate flasher package to install or update: when the app updates, the flashing engine updates with it. Use **Settings → Updates** to check manually (**Check now**) or leave **Check for updates automatically at startup** enabled. ESP-IDF itself is only needed if you want to compile projects from source; you can update ESP-IDF independently with Espressif's installer / `git pull` + `install.sh`.

### Why is the ESP-IDF toolchain not bundled inside the app?

Building firmware from source requires the real cross-compilers (Xtensa/RISC-V GCC), CMake, Ninja, Python and the ESP-IDF libraries: roughly 1–2 GB per chip family. Linking those into a Rust binary is not practical; they must remain an external SDK or a sidecar bundle. The lightweight approach of this app keeps the download small (≈5 MB AppImage) and uses the system ESP-IDF only for compilation, while the flashing path is fully self-contained and native.

### How does automatic updating work?

The app checks the configured GitHub Releases feed in the background, compares semantic versions, lets you download and install the new asset with one click, and replaces the running AppImage or executable atomically. The update is applied the next time you start the app. If you publish releases on another host, point `IFLASH_UPDATE_API` to a JSON feed with the same shape as the GitHub Releases API.

### Can Linux have an “exe-like” app that installs without the terminal?

Yes — that is what the **AppImage** in `dist/` is: one executable file, `chmod +x` once (or install it with AppImageLauncher), double-click to run, no system installation and built-in self-update. Future packaging options could include `.deb`/`.rpm` packages or Flatpak for software-centre integration; they would need extra udev/serial-port permissions and access to a local ESP-IDF for source builds.
