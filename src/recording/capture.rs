//! Screen recording command lines and file names (AMD AMF).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use crate::config::settings::{Settings, VideoCodec};
use crate::core::command;

/// ddagrab frame rate: the FPS setting, 60 for "source" or an empty custom value.
pub fn frame_rate(s: &Settings) -> &str {
    match s.fps_option.as_str() {
        "" | "source" => "60",
        "custom" => {
            let fps = s.custom_fps.trim();
            if fps.is_empty() { "60" } else { fps }
        }
        fps => fps,
    }
}

/// Desktop capture with `ddagrab` and AMF encoding (no audio; audio is captured
/// separately via WASAPI loopback and muxed at the end). The segment file is
/// appended when each segment starts.
pub fn command(s: &Settings, ffmpeg: &str, additional_enabled: bool) -> Vec<String> {
    let mut cmd: Vec<String> = [
        ffmpeg, "-y", "-thread_queue_size", "4096", "-use_wallclock_as_timestamps", "1",
        "-f", "lavfi", "-i",
    ]
    .map(str::to_owned)
    .to_vec();
    cmd.push(format!("ddagrab=framerate={}", frame_rate(s)));
    // Matches RedFFmpegatron.py: H.264 AMF needs BGRA download before setparams.
    let vf = if s.codec == VideoCodec::H264 {
        "hwdownload,format=bgra,setparams=range=limited"
    } else {
        "setparams=range=limited"
    };
    cmd.extend(["-vf", vf, "-c:v", s.codec.encoder()].map(str::to_owned));
    if s.encoder_preset != "auto" {
        cmd.extend(["-preset:v".to_owned(), s.encoder_preset.clone()]);
    }
    if s.constant_qp_mode {
        cmd.extend([
            "-rc:v", "cqp",
            "-qp_i:v", &s.quality_level,
            "-qp_p:v", &s.quality_level,
        ].map(str::to_owned));
        if s.codec != VideoCodec::Hevc {
            cmd.extend(["-qp_b:v".to_owned(), s.quality_level.clone()]);
        }
    } else {
        cmd.extend(["-rc:v".to_owned(), s.encoder_rc.clone(), "-b:v".to_owned(), format!("{}k", s.bitrate)]);
    }
    if additional_enabled {
        cmd.extend(command::split(s.additional_options.trim()));
    }
    cmd.extend(["-fps_mode", &s.fps_mode, "-an"].map(str::to_owned));
    cmd
}

/// The output's extension with its dot, `.mp4` if it has none.
pub fn extension(output: &Path) -> String {
    match output.extension() {
        Some(e) if !e.is_empty() => format!(".{}", e.to_string_lossy()),
        _ => ".mp4".to_owned(),
    }
}

/// `screen_record-<date>.mp4` on the desktop, used when no output file is set.
pub fn default_output(desktop: &Path, date: &str) -> PathBuf {
    desktop.join(format!("screen_record-{date}.mp4"))
}

/// Temp files of one recording, all sharing one unique base prefix.
#[derive(Clone, Debug)]
pub struct Files {
    base: PathBuf,
}

impl Files {
    /// `<temp>\redffmpegatron_record_<date>_<pid>_<ns>`
    pub fn new(temp: &Path, date: &str) -> Self {
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        Self { base: temp.join(format!("redffmpegatron_record_{date}_{}_{ns}", std::process::id())) }
    }

    fn with_suffix(&self, suffix: &str) -> PathBuf {
        let mut name = OsString::from(self.base.as_os_str());
        name.push(suffix);
        name.into()
    }

    pub fn dir(&self) -> &Path {
        self.base.parent().unwrap_or(Path::new(""))
    }

    /// Video segment `index` (from 1).
    pub fn part(&self, index: u32, extension: &str) -> PathBuf {
        self.with_suffix(&format!("_part{index}{extension}"))
    }

    pub fn audio(&self) -> PathBuf {
        self.with_suffix("_audio.wav")
    }

    pub fn concat_list(&self) -> PathBuf {
        self.with_suffix("_concat.txt")
    }

    pub fn joined(&self, extension: &str) -> PathBuf {
        self.with_suffix(&format!("_joined{extension}"))
    }
}

/// The concat demuxer's list: one `file '<path>'` line per segment, with forward
/// slashes and quotes escaped as `'\''`.
pub fn concat_list(parts: &[&Path]) -> String {
    parts
        .iter()
        .map(|part| {
            let path = std::path::absolute(part).unwrap_or_else(|_| part.to_path_buf());
            let path = path.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
            format!("file '{path}'\n")
        })
        .collect()
}

/// Joins the segments without re-encoding.
pub fn concat_command(ffmpeg: &str, list: &Path, output: &Path) -> Vec<String> {
    let [list, output] = [list, output].map(|p| p.to_string_lossy().into_owned());
    [ffmpeg, "-y", "-f", "concat", "-safe", "0", "-i", &list, "-c", "copy", &output]
        .map(str::to_owned)
        .to_vec()
}

/// Video copied, desktop audio encoded with the Audio Settings.
pub fn mux_command(ffmpeg: &str, video: &Path, wav: &Path, audio: &[String], output: &Path) -> Vec<String> {
    let [video, wav, output] = [video, wav, output].map(|p| p.to_string_lossy().into_owned());
    let mut cmd: Vec<String> = [ffmpeg, "-y", "-i", &video, "-i", &wav, "-c:v", "copy"].map(str::to_owned).to_vec();
    cmd.extend_from_slice(audio);
    cmd.extend(["-map", "0:v:0", "-map", "1:a:0", &output].map(str::to_owned));
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_command_amf() {
        let s = Settings::default();
        let cmd = command(&s, "ffmpeg.exe", false).join(" ");
        assert_eq!(
            cmd,
            "ffmpeg.exe -y -thread_queue_size 4096 -use_wallclock_as_timestamps 1 -f lavfi \
             -i ddagrab=framerate=60 -vf setparams=range=limited -c:v hevc_amf -preset:v balanced \
             -rc:v cqp -qp_i:v 30 -qp_p:v 30 -fps_mode auto -an"
        );

        let h264 = Settings {
            codec: VideoCodec::H264,
            encoder_preset: "auto".into(),
            constant_qp_mode: false,
            encoder_rc: "cbr".into(),
            bitrate: "8000".into(),
            fps_option: "custom".into(),
            custom_fps: "120".into(),
            fps_mode: "cfr".into(),
            additional_options: " -bf 0 ".into(),
            ..Default::default()
        };
        let cmd = command(&h264, "ffmpeg", true).join(" ");
        assert!(cmd.contains("ddagrab=framerate=120 -vf hwdownload,format=bgra,setparams=range=limited -c:v h264_amf -rc:v cbr -b:v 8000k -bf 0 -fps_mode cfr -an"), "{cmd}");

        let av1 = Settings { codec: VideoCodec::Av1, ..Default::default() };
        let cmd = command(&av1, "ffmpeg", false).join(" ");
        assert!(cmd.contains("-c:v av1_amf -preset:v balanced -rc:v cqp -qp_i:v 30 -qp_p:v 30 -qp_b:v 30"), "{cmd}");
    }

    #[test]
    fn file_names_and_mux() {
        let files = Files::new(Path::new(r"C:\Temp"), "05_03_26-14_07_09");
        let part = files.part(2, ".mkv").to_string_lossy().into_owned();
        let prefix = format!(r"C:\Temp\redffmpegatron_record_05_03_26-14_07_09_{}_", std::process::id());
        assert!(part.starts_with(&prefix) && part.ends_with("_part2.mkv"), "{part}");
        assert_eq!(extension(Path::new(r"C:\v\out")), ".mp4");
        assert_eq!(default_output(Path::new(r"C:\Desk"), "01_02_26-03_04_05"), Path::new(r"C:\Desk\screen_record-01_02_26-03_04_05.mp4"));

        let parts = [Path::new(r"C:\Temp\a_part1.mp4"), Path::new(r"C:\Temp\it's_part2.mp4")];
        assert_eq!(concat_list(&parts), "file 'C:/Temp/a_part1.mp4'\nfile 'C:/Temp/it'\\''s_part2.mp4'\n");
    }
}
