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

Field semantics, timestamp interpretation and physical units are reverse-engineered, not manufacturer-confirmed. Raw plots remain available; the estimated RMS tab converts centroid displacement using a configurable provisional image scale. No private observation logs are included.

## Tests

```sh
cargo test
```


## Telemetry views

- **Estimated RMS:** phase-relative centroid scatter, trailing RMS and configurable statistics range.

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

All names above remain reverse-engineered, not a manufacturer specification. Mount correction conversion assumes degrees/second; it is not a sky-position error.


## Estimated guiding RMS

The default provisional guide-camera scale is 1.212 arcsec/pixel, based on the assumed full-resolution 2688 × 1520 camera and 0.905 × 0.512 degree field of view. Verify the optical configuration and binning or adjust the scale manually.

Choose channel A, B or C and an individual phase or all eligible phases. A phase ends at an invalid sample, a gap greater than 2.5 seconds, or a consecutive centroid jump greater than 5 pixels. Phases shorter than 30 samples are excluded. These heuristics are not verified dither or guiding-state detection and may remove real excursions. Each phase uses its own median X/Y centroid as reference. Statistics are sample-weighted across the selected phases and time range; the reference remains fixed for each phase. Trailing 30/60/120-second RMS resets at phase boundaries and includes partial windows.

X and Y are camera axes, not RA/DEC. Total RMS is sqrt(RMS_X² + RMS_Y²). The result estimates centroid scatter, not the firmware's internal guiding lock error. Slow drift, star changes and dithering may affect it. The CSV export includes estimated centroid errors in pixels and arcseconds, phase references, and the selected scale for all eligible phases and channels. Raw telemetry remains available separately.

The Guiding tab optionally converts candidate mount correction rates from assumed deg/s to arcsec/s (multiply by 3600). This is a rate, not an RMS or a projected sky displacement.


## Desktop interface

The session dashboard opens automatically when a log folder is loaded. Use the left navigation to switch between Overview, Guiding, Guiding Performance, Guide Stars, Mount Motion, Field Rotator and Advanced.

The Overview presents session statistics and a rolling RMS trend. Guiding Performance includes the phase selector, pixel scale, statistics range and RMS cards. Guiding and Guiding Performance share a resizable guide camera panel with frame navigation and independently configurable star markers, labels and selected-channel filtering. The selected image timestamp is marked in the plots when inside the displayed session. The camera panel scrolls independently of the graphs. The toolbar provides session opening, export and light/dark theme switching.

Star A/B/C are intentionally neutral names: primary and secondary roles are not established. Technical record IDs and interpretation limitations are available in Advanced.


## Interactive frame selection and additional channels

Click any Guiding or Guiding Performance plot to load the recorded JPEG nearest to that time within the displayed session. The camera panel shows the time offset; no exact image is implied between recorded frames. Dragging still pans the graph. Frame navigation updates the yellow marker in the opposite direction.

The viewer discovers present known star record types (0x3A–0x3C) instead of requiring all three. Advanced lists every observed record type, payload size and count. Unknown 24-byte types with plausible finite, non-negative centroid coordinates can be manually enabled as experimental star channels. Enabled channels participate in the plots, RMS selector, overlays and CSV exports. The estimated error CSV identifies channels by their hexadecimal record type. This supports additional distinct record types without assuming that every unknown record is a star. Multiple stars packed into one record or encoded by an unknown identifier are not yet decoded, and the number of logged channels does not prove the number of stars used internally by the guider.


### Total error for Alt-Az and EQ

Guiding Performance overlays instantaneous radial total error, hypot(dx,dy), in green on the signed camera X/Y displacement plot. It can be hidden independently. Mean and peak radial errors use the selected phase and statistics range; total RMS is sqrt(mean(dx²+dy²)), not the mean radial error. The error CSV includes radial displacement in pixels and estimated arcseconds.

This camera-plane magnitude is invariant under an orthogonal rotation of calibrated axes and can be used in either Alt-Az or EQ operation. Do not apply an extra altitude cosine to camera-plane displacements. For mount-coordinate angular offsets instead, the small-angle sky projection would require multiplying azimuth offset by cos(altitude); mount correction rates are not position errors. The phase-median reference remains an estimate rather than the actual firmware lock position, and no field-rotation error across the entire image is measured by a single star's radial displacement.
