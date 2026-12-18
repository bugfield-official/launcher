# Bugfield Launcher

Launcher for [Bugfield](https://github.com/bugfield-official/bugfield) servers on PC.

## Playing

1. Open the launcher and choose a server.
2. Press **Install**, choose a folder and let it finish.
3. Register, or log in.
4. Press **Start game**.

If the button says **Patch** or **Update**, press it first. **Update** also downloads any game files that are missing.

Already have the game? The launcher finds it if Steam installed it. Otherwise, pick it in **Settings** → **Game folder**.

**To install a separate copy:** choose an empty folder in **Settings** → **Game folder**, then press **Install**. The game you have stays in use until the new one is complete.

**To slow downloads down:** set **Settings** → **Download speed** to **Custom**.

**If the game is damaged:** press the gear next to the start button → **Repair game**.

**To go back to the official client:** **Settings** → **Restore original files**.

## Translating

The texts are in `crates/model/locales/`, one folder for each language. The steps add Indonesian (`id`) as an example.

First [clone the repository](#1-clone-the-repository), and run the commands in its folder.

### 1. Copy the English file

```sh
cp -r crates/model/locales/en crates/model/locales/id
```

### 2. Translate it

Open `crates/model/locales/id/launcher.ftl` and translate the text after each `=`. Keep the name before it and everything in `{ }`:

```text
start-update = Perbarui
game-found = OverField ditemukan: versi { $version }
```

Texts you leave out are shown in English.

### 3. Add it to the launcher

In `crates/model/src/i18n.rs`, add a line to `LOCALES`:

```rust
("id", include_str!("../locales/id/launcher.ftl")),
```

### 4. Check it

```sh
cargo test --release -p launcher-model --test i18n
```

It names any text that is misspelled or has lost a `{ }`.

### 5. See it

The launcher starts in English. To see yours, change `Catalog::english()` in `crates/launcher/src/main.rs` to `Catalog::new("id").unwrap()` and start the launcher.

## Building and Running

If you want to build the launcher yourself, you'll need Rust. On Linux, you'll also need the development packages for xkbcommon, Wayland/X11, Vulkan and fontconfig.

### 1. Clone the Repository

The steps clone into your home directory. You can clone somewhere else if required.

```sh
git clone https://github.com/bugfield-official/launcher ~/BugfieldLauncher
cd ~/BugfieldLauncher
```

### 2. Build it

```sh
cargo build --release -p bugfield-launcher
```

It might take some time depending on your PC. Once finished, go to step 3.

### 3. Start the launcher

```sh
target/release/bugfield-launcher
```

### 4. Build for Windows (optional)

Windows builds are made on Linux, with `uv` and Wine installed:

```sh
tools/cross/build-windows.sh bugfield-launcher
tools/cross/build-windows.sh sdk-login
```

The programs are in `target/x86_64-pc-windows-gnu/release/`.

### 5. Make the downloads for players (optional)

Put your art and fonts in a `kit/` folder here, as listed at the top of `tools/package.sh`. Then:

```sh
tools/package.sh kit <output folder>
```

It makes an installer (`.exe`) for Windows and an AppImage for Linux. It needs `makensis` (NSIS) and `mksquashfs` (squashfs-tools).
