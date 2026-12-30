![Version](https://img.shields.io/github/v/release/hadoooooouken/RedFFmpegatron?color=red&label=Version) ![License](https://img.shields.io/github/license/hadoooooouken/RedFFmpegatron?color=green) ![Platform](https://img.shields.io/badge/Platform-Windows-0078D4?logo=windows&logoColor=white) ![Rust](https://img.shields.io/badge/Rust-2024-DEA584?logo=rust&logoColor=white) ![AMD](https://img.shields.io/badge/AMD-AMF-ED1C24?logo=amd&logoColor=white)

![rff-mainwindow_start](screenshots/rff-mainwindow_start.png)

# RedFFmpegatron

A lightweight Windows GUI for **FFmpeg** with **AMD AMF hardware encoding** (HEVC / H.264 / AV1), rewritten in **Rust** (`eframe` / `egui` / `wgpu`).
It provides a dark red-accented interface with drag-and-drop support, grouped searchable presets, trimming, previews, batch conversion, screen recording, and advanced AMF encoder/audio/FPS options — no need to manually write FFmpeg commands.

---

## Features

- **Drag and drop** video files (and folders in Batch Converter) directly into the window
- **Codec support:** HEVC (H.265), H.264, AV1 via AMD AMF (`hevc_amf`, `h264_amf`, `av1_amf`)
- **Bitrate mode** (`vbr_latency`, `vbr_peak`, `cbr`, `qvbr`, `hqvbr`, `hqcbr` with `qvbr_quality_level`) or **Constant QP mode**
- **Audio settings:** Disable, Source (copy), AAC (96k / 160k / 256k), Opus (96k / 160k / 256k), MP3 320k, FLAC, ALAC, WAV (`pcm_s16le`), or custom AAC bitrate
- **Advanced AMF encoder options:**
  - Usage (`transcoding`, `ultralowlatency`, `lowlatency`, `webcam`, `high_quality`, `lowlatency_high_quality`)
  - Quality presets (`speed`, `balanced`, `quality`, `high_quality`)
  - Profiles (`main`, `main10` for HEVC; `main`, `high`, `constrained_baseline`, `constrained_high` for H.264; `main` for AV1)
  - Levels and HEVC profile tier / H.264 coder
  - FF Threads, HW Accel (`amf`, `d3d11va`, `dxva2`), Async Depth
  - AMF toggles: VBAQ (H.264/HEVC), Preencode, Preanalysis + Max PA, Smart Access Video
- **FPS and scaling settings**
  - Change FPS (source, 60, 50, 30, 23.976, custom) and FPS mode
  - Resize to HD/FHD/QHD/4K/Custom width with selectable interpolation algorithms
  - **VideoSR (`sr_amf`)** super-resolution scaling with algorithm, sharpness, pixel format, keep aspect ratio, and fill options
- **Additional options & Trimming**
  - Visual trim slider with async frame thumbnail preview, copy & precise trim modes
  - Quick video/audio filter buttons (Brightness, Saturation, Sharpness, Denoise, H-Flip, V-Flip, Speed x2/0.5, Gamma RGB, Deshake, Rotate 90°, Crop 16:9, HDR to SDR, Audio fix, Stereo out)
  - Manual stream mapping window (`Streams`) backed by FFprobe
- **Batch Conversion:** Recursive folder drop, persistent output folder, **Save in original folder**, container override (MP4/MKV/MOV), and stream-layout mismatch warning
- **Screen Recording:** `ddagrab` + AMF video encoding + WASAPI loopback audio capture with segmented auto-recovery, tray icon, and global hotkeys (`Alt+F8` / `Alt+F9`)
- **Grouped & searchable presets** stored under `presets/<group>/<name>.json` (including `vfx/superview_stretch` with `presets/shaders/superview.glsl` and `video/netflix_dv_p5_to_sdr`)
- **10-second preview**, **VMAF quality analysis**, **taskbar progress**, and **pause/resume**
- **Editable FFmpeg command preview** with safe quoting/splitting

---

## Getting Started

### Prerequisites

- **Windows 10/11** (64-bit)
- **FFmpeg & FFprobe** with AMD AMF support on `PATH`, next to `RedFFmpegatron.exe`, or configured in the app.
  Windows builds: [gyan.dev](https://www.gyan.dev/ffmpeg/builds/) or [BtbN FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds/releases)
- **AMD GPU with AMF support** and up-to-date AMD drivers

### Running from Releases

1. Download the latest archive from [Releases](https://github.com/hadoooooouken/RedFFmpegatron/releases).
2. Extract it and run `RedFFmpegatron.exe`.
3. `rff_settings.json` is created next to the executable on first run. Settings and presets from 1.4.0 load automatically.

### Building from Source

Requires Rust 1.95+ (edition 2024) on Windows MSVC toolchain.

```powershell
cargo test
cargo build --release
```

To create a release package in `dist\` (requires `cargo-about`):

```powershell
cargo install --locked cargo-about --features cli
powershell -ExecutionPolicy Bypass -File build-release.ps1
```

Optional UPX compression:

```powershell
powershell -ExecutionPolicy Bypass -File build-release.ps1 -Upx -UpxPath E:\ffmpeg\upx.exe
```

---

## Related Projects

- NVIDIA NVENC: [nvencFFX](https://github.com/hadoooooouken/nvencFFX)
- Intel Quick Sync Video: [QuickFFSync](https://github.com/hadoooooouken/QuickFFSync)

## License

MIT License — Modified for RedFFmpegatron. See [LICENSE](LICENSE).
