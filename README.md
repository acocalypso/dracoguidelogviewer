# Draco Guide Log Viewer

A free-standing Rust desktop application for exploring DWARF Draco guiding logs after an observation session. Inspect tracking performance, browse recorded guide-camera images, and export telemetry for further analysis. All processing runs locally.

[Download for Windows, Linux or macOS](https://github.com/acocalypso/dracoguidelogviewer/releases)

## Getting started

1. Connect your Draco via USB and open its storage drive.
2. Copy a session folder such as `.log/storage0013` to your computer. Hidden folders may need to be enabled in your file manager.
3. Launch the viewer, click **Open session**, and select the copied folder (not an individual file).
4. Explore the session using the navigation on the left.

A session folder contains `storage` (binary telemetry) and optionally `img` (recorded JPEG frames). The original logs are not modified. Use **Export CSV + images** to save decoded data to a separate directory.

## What you see

### Overview

![Session overview with RMS statistics and guiding trend](docs/screenshots/overview.png)

A session dashboard with estimated total RMS, session duration, frame count, valid star samples, start time, image scale, observation phases and telemetry record count. The trend graph shows the estimated rolling 60-second total RMS of the first available star channel.

### Guiding

![Guiding graphs with synchronized camera preview and star overlays](docs/screenshots/guiding.png)

Inspect candidate mount correction rates and the recorded X/Y positions of the guide stars. The right-hand camera panel displays the original JPEG frame with optional star markers and matching measurements.

Click a graph at any time to load the nearest recorded image, or use the frame slider and Previous/Next buttons to move the yellow time marker in the graphs. The camera panel reports the time offset if no image exists at the exact clicked time. Scroll over plots to zoom and drag to pan. Resize the camera panel by dragging its divider.

### Guiding performance

![Estimated guiding RMS and total error with camera preview](docs/screenshots/guiding-performance.png)

Analyze estimated star displacement and guiding RMS in pixels or arcseconds. Choose a star channel, an observation phase or all phases, the statistics time range and a rolling window of 30, 60 or 120 seconds.

| Metric | Meaning |
| --- | --- |
| X / Y RMS | Root mean square displacement along the camera axes |
| Total RMS | Combined RMS of both camera axes |
| Total error | Instantaneous radial displacement, shown in green |
| Mean total error | Average radial displacement |
| Peak total error | Largest radial displacement in the selected range |
| Rolling RMS | RMS over the trailing time window |

The default image scale is an estimated **1.212 arcsec/pixel**, adjustable for the optical configuration. Camera X/Y are not RA/DEC; the radial error is useful for both Alt-Az and EQ operation without an additional altitude correction.

### Guide stars

![Guide star flux, signal quality and peak intensity graphs](docs/screenshots/guide-stars.png)

Inspect the recorded star channels and candidate quality measurements: flux (brightness), SNR (signal quality), peak intensity and star size. These can help identify changes in star visibility, focus or saturation, but their precise firmware definitions are not confirmed.

### Diagnostics

**Mount motion** and **Field rotator** show candidate positions and tracking rates. **Advanced** provides raw record IDs, payload sizes, counts, invalid sample statistics and optional additional experimental star channels.

## Export

The export contains timestamped JPEG images, an image index, decoded telemetry CSVs and `estimated_centroid_errors.csv` with phase references, X/Y and total displacement in pixels and estimated arcseconds. It retains raw decoded telemetry outside the displayed time cluster as well.

## How to interpret the results

The log format is reverse-engineered, not a manufacturer specification. The viewer estimates centroid scatter using each phase's median star position, rather than the firmware's actual lock position. Total error = sqrt(dx² + dy²); total RMS = sqrt(mean(dx² + dy²)). These are distinct from correction rates and do not measure field rotation across the entire image.

Phases split at invalid samples, gaps over 2.5 seconds or jumps over 5 pixels; phases with fewer than 30 samples are excluded. These heuristics may exclude genuine excursions and are not verified dither detection. Rolling statistics reset at phase boundaries. The default scale assumes a 2688 × 1520 camera with a 0.905 × 0.512 degree field of view. Star A/B/C are neutral channel labels; they do not establish the guider's actual star count or primary/secondary roles. Additional candidate channels can be enabled manually in Advanced.

## Build from source

Install stable Rust from [rustup.rs](https://rustup.rs), then:

```sh
git clone https://github.com/acocalypso/dracoguidelogviewer.git
cd dracoguidelogviewer
cargo run --release
cargo test
```

Windows requires the MSVC C++ build tools. Linux/WSL requires native GUI libraries:

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libxkbcommon-dev libgl1-mesa-dev libwayland-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev libudev-dev libdbus-1-dev
```

WSL requires WSLg or a configured display server. Releases are currently unsigned.

## Experimental record format

Records use a 32-byte little-endian header (magic 0x5588, type u16, timestamp u64, payload length u32, 16 additional bytes).

| Type | Candidate interpretation |
| --- | --- |
| 0x3A–0x3C | Six floats: centroid X/Y, flux, SNR, peak, size |
| 0x3D | Eight doubles: axis positions, model rates, correction rates, target rates |
| 0x3E | Six doubles: axis positions, rotator rates and position |
| 0x44 | JPEG frames |

Mount correction conversion assumes degrees/second and multiplies by 3600 for arcsec/s. Unknown 24-byte types may be manually enabled as candidate channels; packed multi-star records are not yet decoded.
