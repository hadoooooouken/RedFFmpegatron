//! FFmpeg argument builder for AMD AMF and the parsing / quoting used by the
//! editable command preview (custom command mode).

use std::path::{Path, PathBuf};
use crate::config::settings::{Settings, VideoCodec};
use crate::core::{probe::PROBE_ARGS, streams::{Stream, Streams}};

/// Inputs to the builder besides the persisted settings.
pub struct Job<'a> {
    pub ffmpeg: &'a str,
    pub input: &'a str,
    pub output: &'a str,
    /// The "Additional Options (Trimming)" section is expanded. In precise-trim mode
    /// its FF options only apply while it is.
    pub additional_enabled: bool,
    /// The input's streams from ffprobe; `None` maps every stream by type.
    pub streams: Option<&'a Streams>,
}

/// Splits `-ss X` / `-to X` out of the additional options (fast seek before `-i`).
fn split_trim(options: &str) -> (Vec<String>, Vec<String>) {
    let parts: Vec<&str> = options.split_whitespace().collect();
    let (mut trim, mut other) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < parts.len() {
        if matches!(parts[i], "-ss" | "-to") && i + 1 < parts.len() {
            trim.extend([parts[i].to_owned(), parts[i + 1].to_owned()]);
            i += 2;
        } else {
            other.push(parts[i].to_owned());
            i += 1;
        }
    }
    (trim, other)
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

fn extend(cmd: &mut Vec<String>, args: &[&str]) {
    cmd.extend(args.iter().map(|a| (*a).to_owned()));
}

fn is_mkv(output: &str) -> bool {
    Path::new(output)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mkv"))
}

fn has_sub_codec(args: &[String]) -> bool {
    args.iter().any(|a| a == "-c:s" || a == "-scodec")
}

fn has_option(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag || a.strip_prefix(flag).is_some_and(|rest| rest.starts_with(':')))
}

fn target_width<'a>(s: &'a Settings) -> Result<Option<&'a str>, String> {
    let width = if s.video_format_option == "custom" {
        if s.custom_video_width.trim().is_empty() {
            return Err("Please specify custom video width.".into());
        }
        s.custom_video_width.trim()
    } else {
        s.video_format_option.as_str()
    };
    Ok((width != "source").then_some(width))
}

fn build_vf(s: &Settings) -> Result<(Option<String>, bool), String> {
    let mut vf = Vec::new();
    let fps = if s.fps_option == "custom" {
        if s.custom_fps.trim().is_empty() {
            return Err("Please specify custom FPS.".into());
        }
        s.custom_fps.trim()
    } else {
        s.fps_option.as_str()
    };
    if fps != "source" {
        vf.push(format!("fps={fps}"));
    }
    let mut uses_videosr = false;
    if let Some(width) = target_width(s)? {
        if s.enable_videosr {
            let w: i64 = width
                .parse()
                .map_err(|_| "Custom video width must be a number.".to_owned())?;
            if w <= 0 {
                return Err("Custom video width must be positive.".into());
            }
            let mut h = ((w as f64) * 9.0 / 16.0).round() as i64;
            h += h % 2;
            let pix = s.videosr_pixel_format.as_str();
            let mut sr = format!("sr_amf=w={w}:h={h}:algorithm={}", s.videosr_algorithm);
            let sharpness = s.videosr_sharpness.trim();
            if !sharpness.is_empty() && sharpness != "-1" {
                sr.push_str(&format!(":sharpness={sharpness}"));
            }
            if s.videosr_keep_ratio {
                sr.push_str(":keep-ratio=1");
            }
            if s.videosr_fill {
                sr.push_str(":fill=1");
            }
            if pix != "same" {
                vf.insert(0, format!("format={pix},hwupload=extra_hw_frames=64"));
                sr.push_str(&format!(",hwdownload,format={pix}"));
            } else {
                vf.insert(0, "hwupload=extra_hw_frames=64".to_owned());
                sr.push_str(",hwdownload");
            }
            vf.push(sr);
            uses_videosr = true;
        } else {
            vf.push(format!("scale={width}:-2:flags={}", s.interpolation_algo));
        }
    }
    let extra_vf = s.additional_filter_options.trim();
    if !extra_vf.is_empty() {
        vf.push(extra_vf.to_owned());
    }
    Ok(((!vf.is_empty()).then(|| vf.join(",")), uses_videosr))
}

/// Stream mapping + `mov_text` subtitles for non-MKV outputs. Returns the output
/// video stream to encode while the other video streams are copied, or `None`
/// when the input has a single video stream.
fn append_mapping(cmd: &mut Vec<String>, output: &str, other: &[String], streams: Option<&Streams>) -> Option<usize> {
    let mkv = is_mkv(output);
    let user_maps = other.iter().any(|a| a == "-map");
    let Some(streams) = streams else {
        if !user_maps {
            if mkv {
                extend(cmd, &["-map", "0", "-ignore_unknown"]);
            } else {
                extend(cmd, &[
                    "-map", "0:v?", "-map", "0:a?", "-map", "0:s?",
                    "-map_metadata", "0", "-map_chapters", "0", "-ignore_unknown",
                ]);
            }
        }
        if !mkv && !has_sub_codec(other) && !has_sub_codec(cmd) {
            extend(cmd, &["-c:s", "mov_text"]);
        }
        return Some(0);
    };

    let sub_codec = has_sub_codec(other);
    let subtitles: Vec<&Stream> =
        streams.subtitle.iter().filter(|s| mkv || sub_codec || user_maps || !s.is_bitmap_subtitle()).collect();
    let drop_pictures = mkv && !user_maps && !streams.pictures.is_empty();
    let videos = streams.video.len() + if drop_pictures { 0 } else { streams.pictures.len() };
    if !user_maps && (videos > 1 || streams.audio.len() > 1 || !subtitles.is_empty() || drop_pictures) {
        if mkv {
            extend(cmd, &["-map", "0"]);
            if drop_pictures {
                for picture in &streams.pictures {
                    extend(cmd, &["-map", &format!("-{}", picture.map_code)]);
                }
            }
            extend(cmd, &["-ignore_unknown"]);
        } else {
            if videos > 0 {
                extend(cmd, &["-map", "0:v"]);
            }
            if !streams.audio.is_empty() {
                extend(cmd, &["-map", "0:a"]);
            }
            if subtitles.len() == streams.subtitle.len() {
                if !subtitles.is_empty() {
                    extend(cmd, &["-map", "0:s"]);
                }
            } else {
                for s in &subtitles {
                    extend(cmd, &["-map", &s.map_code]);
                }
            }
        }
    }
    if !sub_codec && !subtitles.is_empty() {
        if !mkv {
            extend(cmd, &["-c:s", "mov_text"]);
        } else if !streams.subtitle.iter().any(|s| matches!(s.codec(), "mov_text" | "dvb_teletext")) {
            extend(cmd, &["-c:s", "copy"]);
        }
    }
    match (videos > 1, user_maps || drop_pictures) {
        (false, _) => None,
        (true, true) => Some(0),
        (true, false) => Some(streams.video.first().map_or(0, Stream::type_index)),
    }
}

/// Fonts and other attachments for MKV outputs when the user maps streams, so
/// selected ASS subtitles keep their fonts.
fn append_attachments(cmd: &mut Vec<String>, output: &str, other: &[String]) {
    let maps: Vec<&str> = other.windows(2).filter(|w| w[0] == "-map").map(|w| w[1].as_str()).collect();
    let covers_attachments = |map: &&str| {
        let map = map.trim_start_matches('-').trim_end_matches('?');
        map == "0" || map.starts_with("0:t")
    };
    if is_mkv(output) && !maps.is_empty() && !maps.iter().any(covers_attachments) {
        extend(cmd, &["-map", "0:t?"]);
    }
}

pub fn append_audio(cmd: &mut Vec<String>, s: &Settings) -> Result<(), String> {
    match s.audio_option.as_str() {
        "disable" => extend(cmd, &["-an"]),
        "copy" => extend(cmd, &["-c:a", "copy"]),
        "aac_96k" => extend(cmd, &["-c:a", "aac", "-b:a", "96k"]),
        "aac_160k" => extend(cmd, &["-c:a", "aac", "-b:a", "160k"]),
        "aac_256k" => extend(cmd, &["-c:a", "aac", "-b:a", "256k"]),
        "opus_96k" => extend(cmd, &["-c:a", "libopus", "-b:a", "96k"]),
        "opus_160k" => extend(cmd, &["-c:a", "libopus", "-b:a", "160k"]),
        "opus_256k" => extend(cmd, &["-c:a", "libopus", "-b:a", "256k"]),
        "mp3_320k" => extend(cmd, &["-c:a", "libmp3lame", "-b:a", "320k"]),
        "flac" => extend(cmd, &["-c:a", "flac"]),
        "alac" => extend(cmd, &["-c:a", "alac"]),
        "wav" => extend(cmd, &["-c:a", "pcm_s16le"]),
        "custom" => {
            let kbps: i64 = s
                .custom_abitrate
                .trim()
                .parse()
                .map_err(|_| "Custom audio bitrate must be a number.".to_owned())?;
            cmd.extend(["-c:a".into(), "aac".into(), "-b:a".into(), format!("{kbps}k")]);
        }
        _ => {}
    }
    Ok(())
}

/// Builds the FFmpeg command line for AMD AMF encoding.
pub fn build(s: &Settings, job: &Job<'_>) -> Result<Vec<String>, String> {
    if job.ffmpeg.is_empty() {
        return Err("FFmpeg path is not specified".into());
    }
    if job.output.is_empty() {
        return Err("Please set an output file".into());
    }
    if job.input.is_empty() {
        return Err("Please fill in all main fields.".into());
    }
    let (input, output) = (job.input, job.output);
    let mut cmd = vec![job.ffmpeg.to_owned(), "-hide_banner".to_owned()];
    let add_opts = s.additional_options.trim();

    if s.trim_streamcopy {
        let (trim, other) = if s.precise_trim { (Vec::new(), words(add_opts)) } else { split_trim(add_opts) };
        cmd.extend(trim);
        extend(&mut cmd, PROBE_ARGS);
        extend(&mut cmd, &["-y", "-i", input]);
        append_mapping(&mut cmd, output, &other, job.streams);
        append_attachments(&mut cmd, output, &other);
        cmd.extend(other);
        extend(&mut cmd, &["-c:v", "copy"]);
        append_audio(&mut cmd, s)?;
        cmd.push(output.to_owned());
        return Ok(cmd);
    }

    let (trim, other) = if !s.precise_trim {
        split_trim(add_opts)
    } else if job.additional_enabled {
        (Vec::new(), words(add_opts))
    } else {
        (Vec::new(), Vec::new())
    };

    let (vf_chain, uses_videosr) = if other.iter().any(|a| a == "-filter_complex") {
        (None, false)
    } else {
        build_vf(s)?
    };
    let has_tonemap = vf_chain
        .as_deref()
        .is_some_and(|chain| chain.split(',').any(|f| f.trim().starts_with("tonemap=")));

    if uses_videosr {
        extend(&mut cmd, &["-init_hw_device", "amf=amd", "-filter_hw_device", "amd"]);
    }
    cmd.extend(trim);

    if s.encoder_hwaccel != "auto" {
        extend(&mut cmd, &["-hwaccel:v", &s.encoder_hwaccel]);
    }
    if s.encoder_threads != "auto" {
        extend(&mut cmd, &["-threads", &s.encoder_threads]);
    }
    extend(&mut cmd, PROBE_ARGS);
    extend(&mut cmd, &["-y", "-i", input]);
    let encoded_video = append_mapping(&mut cmd, output, &other, job.streams);

    let codec = s.codec;
    let quality = s.quality_level.trim();
    let bitrate = s.bitrate.trim();
    let mut rate = Vec::new();
    if s.constant_qp_mode {
        let max_qp = if codec == VideoCodec::Av1 { 255 } else { 51 };
        match quality.parse::<i64>() {
            Ok(q) if (0..=max_qp).contains(&q) => {}
            _ => return Err(format!("Quality level must be a number between 0 and {max_qp}")),
        }
        rate.extend([
            "-rc:v".into(), "cqp".into(),
            "-qp_i:v".into(), quality.to_owned(),
            "-qp_p:v".into(), quality.to_owned(),
        ]);
        // hevc_amf has no qp_b option; h264_amf and av1_amf support it.
        if codec != VideoCodec::Hevc {
            rate.extend(["-qp_b:v".into(), quality.to_owned()]);
        }
    } else {
        let kbps = bitrate
            .parse::<i64>()
            .map_err(|_| "Video bitrate must be a number.".to_owned())?;
        let (maxrate, bufsize) = if matches!(s.encoder_rc.as_str(), "cbr" | "hqcbr") {
            kbps.checked_mul(2).map(|buf| (kbps, buf))
        } else {
            kbps.checked_mul(12)
                .and_then(|v| v.checked_add(9))
                .map(|v| v.div_euclid(10))
                .and_then(|maxrate| Some((maxrate, maxrate.checked_mul(2)?)))
        }
        .ok_or_else(|| "Video bitrate must be a number.".to_owned())?;
        rate.extend([
            "-rc:v".into(), s.encoder_rc.clone(),
            "-b:v".into(), format!("{bitrate}k"),
            "-maxrate:v".into(), format!("{maxrate}k"),
            "-bufsize:v".into(), format!("{bufsize}k"),
        ]);
        if matches!(s.encoder_rc.as_str(), "qvbr" | "hqvbr") {
            let qvbr = s.qvbr_quality_level.trim();
            if !qvbr.is_empty() && qvbr != "-1" {
                match qvbr.parse::<i64>() {
                    Ok(1..=51) => rate.extend(["-qvbr_quality_level:v".into(), qvbr.to_owned()]),
                    _ => return Err("QVBR quality must be a number between 1 and 51".into()),
                }
            }
        }
    }

    if let Some(chain) = &vf_chain {
        extend(&mut cmd, &["-vf", chain]);
    }
    if s.fps_mode != "auto" {
        extend(&mut cmd, &["-fps_mode", &s.fps_mode]);
    }

    match encoded_video {
        Some(n) => extend(&mut cmd, &["-c:v", "copy", &format!("-c:v:{n}"), codec.encoder()]),
        None => extend(&mut cmd, &["-c:v", codec.encoder()]),
    }
    let opt = |cmd: &mut Vec<String>, flag: &str, value: &str| {
        if value != "auto" {
            extend(cmd, &[flag, value]);
        }
    };
    opt(&mut cmd, "-usage:v", &s.encoder_usage);
    opt(&mut cmd, "-preset:v", &s.encoder_preset);
    opt(&mut cmd, "-profile:v", &s.encoder_profile);
    if codec == VideoCodec::Hevc {
        opt(&mut cmd, "-profile_tier:v", &s.encoder_profile_tier);
    }
    if codec == VideoCodec::H264 {
        opt(&mut cmd, "-coder:v", &s.encoder_coder);
    }
    opt(&mut cmd, "-level:v", &s.encoder_level);
    if s.encoder_preencode {
        extend(&mut cmd, &["-preencode:v", "1"]);
    }
    // av1_amf does not expose -vbaq (it uses -aq_mode instead).
    if s.encoder_vbaq && codec != VideoCodec::Av1 {
        extend(&mut cmd, &["-vbaq:v", "1"]);
    }
    if s.encoder_smart_access_video {
        extend(&mut cmd, &["-smart_access_video:v", "1"]);
    }
    opt(&mut cmd, "-async_depth:v", &s.encoder_async_depth);

    if s.encoder_preanalysis {
        extend(&mut cmd, &["-preanalysis:v", "1"]);
        if s.encoder_max_pa {
            extend(&mut cmd, &[
                "-pa_activity_type:v", "yuv",
                "-pa_scene_change_detection_enable:v", "1",
                "-pa_scene_change_detection_sensitivity:v", "high",
                "-pa_static_scene_detection_enable:v", "1",
                "-pa_static_scene_detection_sensitivity:v", "high",
                "-pa_caq_strength:v", "high",
                "-pa_frame_sad_enable:v", "1",
                "-pa_ltr_enable:v", "1",
                "-pa_paq_mode:v", "caq",
                "-pa_taq_mode:v", "2",
                "-pa_high_motion_quality_boost_mode:v", "1",
            ]);
        }
    }

    cmd.extend(rate);
    if has_tonemap {
        for (flag, value) in [
            ("-colorspace", "bt709"),
            ("-color_primaries", "bt709"),
            ("-color_trc", "bt709"),
            ("-color_range", "tv"),
        ] {
            if !has_option(&other, flag) {
                extend(&mut cmd, &[flag, value]);
            }
        }
    }
    append_attachments(&mut cmd, output, &other);
    cmd.extend(other);

    let extra_af = s.additional_audio_filter_options.trim();
    if !extra_af.is_empty() {
        extend(&mut cmd, &["-af", extra_af]);
    }
    append_audio(&mut cmd, s)?;
    cmd.push(output.to_owned());

    // With several video streams, aim encoder options at the encoded one only, so
    // copied streams such as cover art are left alone.
    const VIDEO_OPTIONS: &[&str] = &[
        "-usage:v", "-preset:v", "-profile:v", "-profile_tier:v", "-coder:v",
        "-level:v", "-preencode:v", "-vbaq:v", "-smart_access_video:v",
        "-async_depth:v", "-preanalysis:v",
        "-pa_activity_type:v", "-pa_scene_change_detection_enable:v",
        "-pa_scene_change_detection_sensitivity:v", "-pa_static_scene_detection_enable:v",
        "-pa_static_scene_detection_sensitivity:v", "-pa_caq_strength:v",
        "-pa_frame_sad_enable:v", "-pa_ltr_enable:v", "-pa_paq_mode:v",
        "-pa_taq_mode:v", "-pa_high_motion_quality_boost_mode:v",
        "-rc:v", "-qp_i:v", "-qp_p:v", "-qp_b:v",
        "-b:v", "-maxrate:v", "-bufsize:v", "-qvbr_quality_level:v",
    ];
    if let Some(n) = encoded_video {
        let suffix = format!(":{n}");
        for arg in &mut cmd {
            if VIDEO_OPTIONS.contains(&arg.as_str()) {
                arg.push_str(&suffix);
            }
        }
    }
    Ok(cmd)
}

/// The command shown in the preview: a custom command gets the current input and
/// output swapped in.
pub fn preview(custom: Option<&[String]>, s: &Settings, job: &Job<'_>) -> Result<Vec<String>, String> {
    let Some(custom) = custom else { return build(s, job) };
    let mut cmd = custom.to_vec();
    if let Some(i) = cmd.iter().position(|a| a == "-i")
        && i + 1 < cmd.len()
    {
        cmd[i + 1] = job.input.to_owned();
    }
    if let Some(last) = cmd.last_mut() {
        *last = job.output.to_owned();
    }
    Ok(cmd)
}

/// The commands behind "Play 10s Preview".
pub struct PreviewClip {
    pub copy: Vec<String>,
    pub encode: Vec<String>,
    pub clip: PathBuf,
    pub encoded: PathBuf,
}

pub const PREVIEW_SECONDS: f64 = 10.0;

pub fn preview_clip(
    custom: Option<&[String]>,
    s: &Settings,
    job: &Job<'_>,
    duration: f64,
    temp_dir: &Path,
) -> Result<PreviewClip, String> {
    let input = Path::new(job.input);
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let ext = |p: &Path| p.extension().map(|e| format!(".{}", e.to_string_lossy()));
    let input_ext = ext(input).unwrap_or_else(|| ".mp4".to_owned());
    let output_ext = ext(Path::new(job.output)).unwrap_or_else(|| input_ext.clone());
    let clip = temp_dir.join(format!("{stem}_streamcopy10s{input_ext}"));
    let encoded = temp_dir.join(format!("{stem}_encoded10s{output_ext}"));
    let (clip_str, encoded_str) = (clip.to_string_lossy(), encoded.to_string_lossy());

    let mid = ((duration - PREVIEW_SECONDS) / 2.0).max(0.0).to_string();
    let mut copy = vec![job.ffmpeg.to_owned()];
    extend(&mut copy, PROBE_ARGS);
    extend(&mut copy, &[
        "-ss", &mid, "-i", job.input, "-map", "0", "-ignore_unknown",
        "-t", "10", "-c", "copy", "-y", &clip_str,
    ]);

    let clip_job = Job { input: &clip_str, output: &encoded_str, ..*job };
    let mut encode = without_trim(preview(custom, s, &clip_job)?);
    if custom.is_some()
        && !s.additional_options.contains("-map")
        && let Some(i) = encode.iter().position(|a| a == "-i")
        && encode.get(i + 2).is_some_and(|a| a != "-map")
    {
        encode.splice(i + 2..i + 2, ["-map", "0", "-ignore_unknown"].map(str::to_owned));
    }
    Ok(PreviewClip { copy, encode, clip, encoded })
}

fn without_trim(args: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "-ss" || arg == "-to" {
            args.next();
        } else {
            out.push(arg);
        }
    }
    out
}

pub fn join(args: &[String]) -> String {
    args.iter()
        .map(|a| if a.is_empty() || a.contains(char::is_whitespace) { format!("\"{a}\"") } else { a.clone() })
        .collect::<Vec<_>>()
        .join(" ")
}

fn looks_like_path(arg: &str) -> bool {
    (arg.contains(':') && arg.contains('\\')) || arg.starts_with("\\\\")
}

pub fn split(text: &str) -> Vec<String> {
    let mut args: Vec<(String, bool)> = Vec::new();
    let (mut cur, mut quoted, mut in_quotes, mut started) = (String::new(), false, false, false);
    for ch in text.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                quoted = true;
                started = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if started {
                    args.push((std::mem::take(&mut cur), quoted));
                }
                (quoted, started) = (false, false);
            }
            c => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        args.push((cur, quoted));
    }

    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        let (arg, quoted) = &args[i];
        let mut j = i + 1;
        if !quoted && looks_like_path(arg) {
            while j < args.len() && !args[j].1 && !args[j].0.starts_with('-') {
                j += 1;
            }
        }
        out.push(args[i..j].iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>().join(" "));
        i = j;
    }
    out
}

pub fn parse_custom(text: &str) -> Result<Vec<String>, String> {
    let args = split(text);
    if args.len() < 3 {
        return Err("Command too short - not a valid FFmpeg command".into());
    }
    let input = args.iter().position(|a| a == "-i").and_then(|i| args.get(i + 1));
    let mut output = None;
    let mut skip_next = false;
    for arg in &args[1..] {
        if std::mem::take(&mut skip_next) {
            continue;
        }
        if arg.starts_with('-') {
            skip_next = true;
        } else {
            output = Some(arg);
        }
    }
    if input.is_none() {
        return Err("Missing input file (-i option)".into());
    }
    if output.is_none() {
        return Err("Missing output file".into());
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job<'a>(output: &'a str) -> Job<'a> {
        Job { ffmpeg: "ffmpeg.exe", input: "C:\\in put.mp4", output, additional_enabled: false, streams: None }
    }

    fn probed(lines: &[&str]) -> Streams {
        crate::core::streams::parse(&lines.join("\n"))
    }

    const VIDEO: &str = "Stream #0:0: Video: h264 (High), yuv420p, 1920x1080, 25 fps";
    const AUDIO: &str = "Stream #0:1(eng): Audio: aac (LC), 48000 Hz, stereo, fltp";

    #[test]
    fn default_settings_build_the_default_amf_command() {
        let cmd = build(&Settings::default(), &job("out.mp4")).unwrap().join(" ");
        assert_eq!(
            cmd,
            "ffmpeg.exe -hide_banner -hwaccel:v amf -threads 4 -probesize 50M -analyzeduration 20M -y -i C:\\in put.mp4 \
             -map 0:v? -map 0:a? -map 0:s? -map_metadata 0 -map_chapters 0 -ignore_unknown \
             -c:s mov_text -c:v copy -c:v:0 hevc_amf -usage:v:0 transcoding -preset:v:0 balanced \
             -profile_tier:v:0 high -vbaq:v:0 1 -rc:v:0 cqp -qp_i:v:0 30 -qp_p:v:0 30 \
             -c:a copy out.mp4"
        );
    }

    #[test]
    fn codec_matrix_hevc_h264_av1() {
        let streams = probed(&[VIDEO, AUDIO]);

        let hevc = Settings {
            codec: VideoCodec::Hevc,
            encoder_profile: "main10".into(),
            encoder_profile_tier: "high".into(),
            encoder_coder: "cabac".into(),
            encoder_preencode: true,
            encoder_preanalysis: true,
            encoder_max_pa: true,
            encoder_smart_access_video: true,
            encoder_async_depth: "8".into(),
            ..Default::default()
        };
        let cmd = build(&hevc, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(cmd.contains("-c:v hevc_amf -usage:v transcoding -preset:v balanced -profile:v main10 -profile_tier:v high"), "{cmd}");
        assert!(cmd.contains("-preencode:v 1 -vbaq:v 1 -smart_access_video:v 1 -async_depth:v 8 -preanalysis:v 1 -pa_activity_type:v yuv"), "{cmd}");
        assert!(!cmd.contains("-coder:v") && !cmd.contains("-qp_b:v"), "{cmd}");

        let h264 = Settings {
            codec: VideoCodec::H264,
            encoder_profile: "high".into(),
            encoder_coder: "cabac".into(),
            encoder_profile_tier: "high".into(),
            ..Default::default()
        };
        let cmd = build(&h264, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(cmd.contains("-c:v h264_amf -usage:v transcoding -preset:v balanced -profile:v high -coder:v cabac -vbaq:v 1 -rc:v cqp -qp_i:v 30 -qp_p:v 30 -qp_b:v 30"), "{cmd}");
        assert!(!cmd.contains("-profile_tier:v"), "{cmd}");

        let av1 = Settings {
            codec: VideoCodec::Av1,
            encoder_preset: "high_quality".into(),
            encoder_profile: "main".into(),
            encoder_vbaq: true,
            quality_level: "120".into(),
            ..Default::default()
        };
        let cmd = build(&av1, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(cmd.contains("-c:v av1_amf -usage:v transcoding -preset:v high_quality -profile:v main -rc:v cqp -qp_i:v 120 -qp_p:v 120 -qp_b:v 120"), "{cmd}");
        assert!(!cmd.contains("-vbaq:v") && !cmd.contains("-profile_tier:v") && !cmd.contains("-coder:v"), "{cmd}");
    }

    #[test]
    fn videosr_emits_init_hw_device_and_sr_amf_filter() {
        let streams = probed(&[VIDEO, AUDIO]);
        let s = Settings {
            video_format_option: "1920".into(),
            enable_videosr: true,
            videosr_algorithm: "sr1-1".into(),
            videosr_pixel_format: "nv12".into(),
            videosr_sharpness: "1.0".into(),
            videosr_keep_ratio: true,
            videosr_fill: true,
            ..Default::default()
        };
        let cmd = build(&s, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(cmd.starts_with("ffmpeg.exe -hide_banner -init_hw_device amf=amd -filter_hw_device amd -hwaccel:v amf"), "{cmd}");
        assert!(cmd.contains("-vf format=nv12,hwupload=extra_hw_frames=64,sr_amf=w=1920:h=1080:algorithm=sr1-1:sharpness=1.0:keep-ratio=1:fill=1,hwdownload,format=nv12"), "{cmd}");

        // Without scaling, VideoSR does not emit init_hw_device
        let no_scale = Settings { video_format_option: "source".into(), ..s.clone() };
        let cmd = build(&no_scale, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(!cmd.contains("init_hw_device") && !cmd.contains("sr_amf"), "{cmd}");

        // `same` pixel format still runs sr_amf
        let same = Settings { videosr_pixel_format: "same".into(), ..s };
        let cmd = build(&same, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(cmd.contains("-vf hwupload=extra_hw_frames=64,sr_amf=w=1920:h=1080:algorithm=sr1-1:sharpness=1.0:keep-ratio=1:fill=1,hwdownload"), "{cmd}");
    }

    #[test]
    fn bitrate_qvbr_and_cbr_modes() {
        let streams = probed(&[VIDEO, AUDIO]);
        let hqvbr = Settings {
            constant_qp_mode: false,
            encoder_rc: "hqvbr".into(),
            bitrate: "5000".into(),
            qvbr_quality_level: "24".into(),
            ..Default::default()
        };
        let cmd = build(&hqvbr, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(cmd.contains("-rc:v hqvbr -b:v 5000k -maxrate:v 6000k -bufsize:v 12000k -qvbr_quality_level:v 24"), "{cmd}");

        let auto_qvbr = Settings { qvbr_quality_level: "-1".into(), ..hqvbr.clone() };
        let cmd = build(&auto_qvbr, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(!cmd.contains("-qvbr_quality_level"), "{cmd}");

        let cbr = Settings { encoder_rc: "hqcbr".into(), ..hqvbr };
        let cmd = build(&cbr, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(cmd.contains("-rc:v hqcbr -b:v 5000k -maxrate:v 5000k -bufsize:v 10000k"), "{cmd}");
        assert!(!cmd.contains("-qvbr_quality_level"), "{cmd}");
    }

    #[test]
    fn mapping_follows_the_probed_streams() {
        let streams = probed(&[
            "Stream #0:0: Video: mjpeg (Baseline), yuvj420p, 600x600 (attached pic)",
            "Stream #0:1: Video: h264 (High), yuv420p, 1920x1080, 25 fps",
            "Stream #0:2(eng): Audio: aac (LC), 48000 Hz, stereo",
            "Stream #0:3(jpn): Audio: opus, 48000 Hz, 5.1",
            "Stream #0:4(eng): Subtitle: subrip (srt)",
            "Stream #0:5(eng): Subtitle: hdmv_pgs_subtitle (pgssub), 1920x1080",
        ]);
        let cmd = build(&Settings::default(), &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(
            cmd.contains("-map 0:v -map 0:a -map 0:s:0 -c:s mov_text -c:v copy -c:v:1 hevc_amf -usage:v:1 transcoding"),
            "{cmd}"
        );
        assert!(cmd.ends_with("-rc:v:1 cqp -qp_i:v:1 30 -qp_p:v:1 30 -c:a copy o.mp4"), "{cmd}");

        let cmd = build(&Settings::default(), &Job { streams: Some(&streams), ..job("o.mkv") }).unwrap().join(" ");
        assert!(cmd.contains("-map 0 -map -0:v:0 -ignore_unknown -c:s copy -c:v hevc_amf"), "{cmd}");
    }

    #[test]
    fn hdr_tonemap_adds_bt709_tags_when_not_overridden() {
        let streams = probed(&[VIDEO, AUDIO]);
        let s = Settings {
            additional_filter_options: "zscale=transfer=linear:npl=100,tonemap=tonemap=hable:desat=0,zscale=transfer=bt709:matrix=bt709:primaries=bt709".into(),
            ..Default::default()
        };
        let cmd = build(&s, &Job { streams: Some(&streams), ..job("o.mp4") }).unwrap().join(" ");
        assert!(cmd.contains("-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv"), "{cmd}");
    }

    #[test]
    fn audio_options_known_values_only() {
        let audio = |opt: &str| {
            let s = Settings { audio_option: opt.into(), custom_abitrate: "128".into(), ..Default::default() };
            let mut cmd = Vec::new();
            append_audio(&mut cmd, &s).map(|()| cmd.join(" "))
        };
        assert_eq!(audio("disable").unwrap(), "-an");
        assert_eq!(audio("copy").unwrap(), "-c:a copy");
        assert_eq!(audio("aac_160k").unwrap(), "-c:a aac -b:a 160k");
        assert_eq!(audio("opus_160k").unwrap(), "-c:a libopus -b:a 160k");
        assert_eq!(audio("mp3_320k").unwrap(), "-c:a libmp3lame -b:a 320k");
        assert_eq!(audio("flac").unwrap(), "-c:a flac");
        assert_eq!(audio("alac").unwrap(), "-c:a alac");
        assert_eq!(audio("wav").unwrap(), "-c:a pcm_s16le");
        assert_eq!(audio("custom").unwrap(), "-c:a aac -b:a 128k");
    }

    #[test]
    fn split_and_custom_command_validation() {
        let args = split(r#"ffmpeg -i C:\My Videos\a b.mp4 -vf "scale=1280:-2" "D:\out dir\o.mp4""#);
        assert_eq!(args, ["ffmpeg", "-i", r"C:\My Videos\a b.mp4", "-vf", "scale=1280:-2", r"D:\out dir\o.mp4"]);
        assert_eq!(split(&join(&args)), args);
        assert!(parse_custom("ffmpeg -i in.mp4 out.mp4").is_ok());
        assert_eq!(parse_custom("ffmpeg out.mp4 x").unwrap_err(), "Missing input file (-i option)");
        assert_eq!(parse_custom("ffmpeg -i").unwrap_err(), "Command too short - not a valid FFmpeg command");
        assert_eq!(parse_custom("ffmpeg -i in.mp4 -y").unwrap_err(), "Missing output file");
    }
}
