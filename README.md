# Draco Guide Log Viewer

Native Rust desktop viewer for DWARF Draco binary guiding logs.

## Run

Install stable Rust from https://rustup.rs and run:

```sh
cargo run --release
```

On Ubuntu/WSL, install native GUI dependencies:

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libxkbcommon-dev libgl1-mesa-dev libwayland-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev
```

WSL requires WSLg or a configured display server. Windows can run the application natively with the Rust MSVC toolchain and Visual Studio C++ build tools.

## Usage

Open a session directory (e.g. `storage0013`) containing `storage` and optionally `img`. Zoom and pan the linked plots; use the image slider to browse JPEGs. Export writes CSV files and timestamped JPEGs to a directory you select. Source logs are never modified.

## Experimental format

Each record begins with a 32-byte little-endian header: magic 0x5588, type u16, timestamp u64, payload length u32, and 16 additional bytes. Type 0x44 contains JPEG data. Types 0x3a–0x3c are candidate star measurements (six floats). Type 0x3d contains eight doubles; fields 5 and 6 are candidate corrections. Type 0x3e contains six doubles.

Field semantics, timestamp interpretation and physical units are reverse-engineered, not manufacturer-confirmed. The plots show raw values, not calibrated RA/DEC arcseconds or RMS. No private observation logs are included.

## Tests

```sh
cargo test
```
