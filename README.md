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


## Telemetry views

- **Guiding:** candidate mount correction rates and star centroid coordinates.
- **Star quality:** candidate flux, SNR, peak intensity and star size.
- **Mount:** candidate axis positions, model rates and target rates.
- **Rotator:** candidate rotator position and rates.

The display selects the densest telemetry time cluster, splitting at gaps larger than 24 hours. The status bar reports excluded telemetry records. CSV exports retain all records, including invalid star measurements and records outside the displayed cluster. Image previews retain all frames; out-of-cluster frames are labeled.

The image overlay uses the nearest star-channel measurement within 1 second, provided its coordinates are finite, non-negative and inside the image. The camera coordinate mapping is not yet verified. Channel A/B/C do not imply confirmed primary/secondary star roles.

### Provisional field map

| Type | Fields in order |
| --- | --- |
| 0x3A–0x3C | centroid X, centroid Y, flux, SNR, peak, size |
| 0x3D | axis A/B position, A/B model rate, A/B correction, A/B target rate |
| 0x3E | axis A/B position, rotator model rate, correction, target rate, position |

All names above are hypotheses, not a manufacturer specification. Raw values are intentionally not converted into calibrated arcseconds or guiding RMS.
