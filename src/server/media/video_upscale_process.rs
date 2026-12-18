//! Makes a clip sharper and larger: `ffmpeg` turns the upload into H.264, SeedVR2's own
//! program upscales it on the GPU, and `ffmpeg` writes the result in the format asked for,
//! with the sound of the upload. Each clip has a folder of its own, removed when the job
//! is over.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use tokio::process::Command;
use tokio::sync::Semaphore;

use super::child_run;
use super::video::VideoFormat;
use super::video_upscale::{
    parse_probe, Container, Info, VideoUpscaleJob, MAX_RESULT_LONG_SIDE, MAX_SECONDS,
};
use crate::config::VideoUpscaleConfig;

/// How long reading, probing and writing a clip may each take.
const FFMPEG_LIMIT: Duration = Duration::from_secs(600);
/// Turning an upload into H.264 takes seconds. Several at once would not be faster.
static PREPARING: Semaphore = Semaphore::const_new(2);

/// A folder for one clip, removed when it is dropped, however the job ended.
pub(crate) struct Folder {
    path: PathBuf,
}

impl Folder {
    pub(crate) async fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("inferix-restore-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&path).await?;
        Ok(Self { path })
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let path = self.path.clone();
        if std::fs::remove_dir_all(&path).is_ok() {
            return;
        }
        // A program that was stopped can still hold a file for a moment, and Windows will not
        // remove a folder with an open file in it. Try again from a thread of its own.
        std::thread::spawn(move || {
            if let Err(error) = remove_with_retries(&path, REMOVE_TRIES, REMOVE_PAUSE) {
                tracing::warn!(%error, "could not remove the video upscale folder");
            }
        });
    }
}

/// How often, and how far apart, a folder that cannot be removed is tried again.
const REMOVE_TRIES: u32 = 20;
const REMOVE_PAUSE: Duration = Duration::from_secs(3);

fn remove_with_retries(path: &Path, tries: u32, pause: Duration) -> std::io::Result<()> {
    let mut last = Ok(());
    for _ in 0..tries {
        std::thread::sleep(pause);
        last = std::fs::remove_dir_all(path);
        if last.is_ok() || !path.exists() {
            return Ok(());
        }
    }
    last
}

/// The arguments that turn the upload into H.264 with AAC sound, with an even size, which
/// H.264 needs, and nothing past a little over the longest clip that is accepted.
pub(super) fn prepare_args(container: Container, input: &Path, output: &Path) -> Vec<String> {
    let cut = (MAX_SECONDS + 1.0).to_string();
    [
        "-v",
        "error",
        "-y",
        // Only the file may be read, and it is read as what it was found to be.
        "-protocol_whitelist",
        "file",
        "-f",
        container.ffmpeg_name(),
        "-i",
    ]
    .map(String::from)
    .into_iter()
    .chain([input.display().to_string()])
    .chain(
        [
            "-t",
            &cut,
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-vf",
            "scale=trunc(iw/2)*2:trunc(ih/2)*2",
            "-c:v",
            "libx264",
            "-crf",
            "10",
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-map_metadata",
            "-1",
            "-movflags",
            "+faststart",
        ]
        .map(String::from),
    )
    .chain([output.display().to_string()])
    .collect()
}

/// The arguments for SeedVR2's program, after its path.
pub(super) fn upscale_args(
    config: &VideoUpscaleConfig,
    job: &VideoUpscaleJob,
    input: &Path,
    output: &Path,
    model_dir: &Path,
) -> Vec<String> {
    let model = job.model;
    let mut args = vec![
        input.display().to_string(),
        "--output".into(),
        output.display().to_string(),
    ];
    args.extend(
        [
            "--model_dir",
            &model_dir.display().to_string(),
            "--dit_model",
            model.file(config),
            "--resolution",
            &job.resolution.to_string(),
            "--max_resolution",
            &MAX_RESULT_LONG_SIDE.to_string(),
            "--batch_size",
            "5",
            "--seed",
            &job.seed.to_string(),
            // Tiles and swapped blocks are what let the model share the card.
            "--vae_encode_tiled",
            "--vae_decode_tiled",
            "--blocks_to_swap",
            &model.blocks_to_swap().to_string(),
            "--dit_offload_device",
            "cpu",
            "--vae_offload_device",
            "cpu",
        ]
        .map(String::from),
    );
    args
}

/// The arguments that write the upscaled picture in `format`, with the sound of `original`.
pub(super) fn finish_args(
    upscaled: &Path,
    original: &Path,
    output: &Path,
    format: VideoFormat,
    theora_quality: u32,
) -> Vec<String> {
    let codecs: Vec<String> = match format {
        VideoFormat::Webm => [
            "-c:v",
            "libvpx-vp9",
            "-crf",
            "28",
            "-b:v",
            "0",
            "-row-mt",
            "1",
            "-deadline",
            "good",
            "-cpu-used",
            "4",
            "-pix_fmt",
            "yuv420p",
            "-f",
            "webm",
        ]
        .map(String::from)
        .to_vec(),
        VideoFormat::Ogv => [
            "-c:v",
            "libtheora",
            "-q:v",
            &theora_quality.min(10).to_string(),
            "-f",
            "ogg",
        ]
        .map(String::from)
        .to_vec(),
    };
    let mut args: Vec<String> = ["-v", "error", "-y", "-i"].map(String::from).to_vec();
    args.push(upscaled.display().to_string());
    args.push("-i".into());
    args.push(original.display().to_string());
    args.extend(
        [
            "-map",
            "0:v:0",
            "-map",
            "1:a:0?",
            "-c:a",
            "libvorbis",
            "-q:a",
            "4",
            "-shortest",
            "-map_metadata",
            "-1",
            "-fflags",
            "+bitexact",
            "-flags:v",
            "+bitexact",
            "-flags:a",
            "+bitexact",
        ]
        .map(String::from),
    );
    args.extend(codecs);
    args.push(output.display().to_string());
    args
}

/// Write the upload into `folder` as H.264 and say what it is. An error means the file
/// is not a video that `ffmpeg` can read.
pub(crate) async fn prepare(
    ffmpeg: &Path,
    folder: &Folder,
    clip: &Bytes,
    container: Container,
) -> Result<Info> {
    let _turn = PREPARING.acquire().await?;
    let (upload, input) = (folder.file("upload.bin"), folder.file("input.mp4"));
    tokio::fs::write(&upload, clip).await?;
    let mut command = child_run::command(ffmpeg);
    command
        .args(prepare_args(container, &upload, &input))
        .current_dir(&folder.path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .kill_on_drop(true);
    let log = folder.file("prepare.log");
    command.stderr(File::create(&log)?);
    if !child_run::finished(
        command,
        "video reader",
        &log,
        FFMPEG_LIMIT,
        &AtomicBool::new(false),
    )
    .await?
    {
        bail!("the clip was not read");
    }
    // The upload is not needed any more, and it can be large.
    let _ = tokio::fs::remove_file(&upload).await;

    let mut probe = child_run::command(ffmpeg);
    probe
        .args(["-hide_banner", "-i"])
        .arg(&input)
        .args(["-t", "0.1", "-f", "null", "-"])
        .current_dir(&folder.path)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(60), probe.output())
        .await
        .context("looking at the clip took too long")??;
    parse_probe(&String::from_utf8_lossy(&output.stderr)).context("the clip has no picture")
}

/// Upscale the clip that [`prepare`] left in `folder`, and return it in the job's format.
/// `None` if `cancel` was set. `stage` is told what is going on.
pub(crate) async fn upscale(
    config: &VideoUpscaleConfig,
    ffmpeg: &Path,
    theora_quality: u32,
    folder: &Folder,
    job: &VideoUpscaleJob,
    cancel: &AtomicBool,
    stage: impl Fn(&str),
) -> Result<Option<Bytes>> {
    let (input, upscaled) = (folder.file("input.mp4"), folder.file("upscaled.mp4"));
    stage("upscaling");
    let command = seedvr2(config, job, folder, &input, &upscaled)?;
    let limit = Duration::from_secs(config.timeout_secs);
    let log = folder.file("output.log");
    if !child_run::finished(command, "video upscaler", &log, limit, cancel).await? {
        return Ok(None);
    }

    stage("encoding");
    let name = format!("result.{}", job.format.as_str());
    let result = folder.file(&name);
    let mut command = child_run::command(ffmpeg);
    let log = folder.file("encode.log");
    command
        .args(finish_args(
            &upscaled,
            &input,
            &result,
            job.format,
            theora_quality,
        ))
        .current_dir(&folder.path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(File::create(&log)?)
        .kill_on_drop(true);
    if !child_run::finished(command, "video writer", &log, FFMPEG_LIMIT, cancel).await? {
        return Ok(None);
    }
    let clip = tokio::fs::read(&result)
        .await
        .context("no clip was written")?;
    let magic: &[u8] = match job.format {
        VideoFormat::Webm => &[0x1A, 0x45, 0xDF, 0xA3],
        VideoFormat::Ogv => b"OggS",
    };
    if !clip.starts_with(magic) {
        bail!("ffmpeg made no {} file", job.format.as_str());
    }
    Ok(Some(clip.into()))
}

fn seedvr2(
    config: &VideoUpscaleConfig,
    job: &VideoUpscaleJob,
    folder: &Folder,
    input: &Path,
    output: &Path,
) -> Result<Command> {
    let python = config.python.as_deref().context("python is not set")?;
    let code = config.code_dir.as_deref().context("code_dir is not set")?;
    let weights = config
        .model_dir
        .as_deref()
        .context("model_dir is not set")?;
    // Named from the server's folder, because the program starts in the job's.
    let script = std::path::absolute(code.join("inference_cli.py"))?;
    let weights = std::path::absolute(weights)?;
    let said = File::create(folder.file("output.log"))?;
    let mut command = child_run::command(python);
    command
        // The weights are on disk already, and a saved Hugging Face token is not ours to send.
        .env("HF_HOME", &folder.path)
        .env("HF_HUB_OFFLINE", "1")
        .env("HF_HUB_DISABLE_IMPLICIT_TOKEN", "1")
        // PyTorch asks for a user name to name its cache folder, and stops without one in
        // this environment. It is not the real one, and the cache goes with the job.
        .env("USERNAME", "inferix")
        .env("TORCHINDUCTOR_CACHE_DIR", folder.file("inductor"))
        .arg("-I")
        // The program prints symbols that a Windows console cannot.
        .args(["-X", "utf8"])
        .arg(script)
        .args(upscale_args(config, job, input, output, &weights))
        .current_dir(&folder.path)
        .stdin(Stdio::null())
        .stdout(said.try_clone()?)
        .stderr(said)
        .kill_on_drop(true);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::super::video_upscale::Model;
    use super::*;

    fn config() -> VideoUpscaleConfig {
        VideoUpscaleConfig {
            python: Some("python".into()),
            code_dir: Some("code".into()),
            model_dir: Some("weights".into()),
            ..VideoUpscaleConfig::default()
        }
    }

    fn job(model: Model) -> VideoUpscaleJob {
        VideoUpscaleJob {
            model,
            resolution: 960,
            format: VideoFormat::Webm,
            seed: 7,
            source: Info {
                seconds: 4.0,
                width: 864,
                height: 480,
            },
        }
    }

    fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
        let at = args.iter().position(|arg| arg == flag).unwrap();
        &args[at + 1]
    }

    #[test]
    fn the_upload_is_read_as_the_kind_of_file_it_was_found_to_be_and_from_disk_only() {
        let args = prepare_args(Container::Webm, Path::new("in"), Path::new("out.mp4"));

        assert_eq!(after(&args, "-f"), "matroska");
        assert_eq!(after(&args, "-protocol_whitelist"), "file");
        assert_eq!(after(&args, "-t"), "16");
        assert_eq!(args.last().unwrap(), "out.mp4");
        // The input is named before the output options and after what it is read as.
        let (format, input) = (
            args.iter().position(|a| a == "-f").unwrap(),
            args.iter().position(|a| a == "-i").unwrap(),
        );
        assert!(format < input);
    }

    #[test]
    fn seedvr2_is_told_the_clip_the_size_the_model_and_the_seed() {
        let args = upscale_args(
            &config(),
            &job(Model::Seed3b),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            Path::new("weights"),
        );

        assert_eq!(args[0], "in.mp4");
        assert_eq!(after(&args, "--output"), "out.mp4");
        assert_eq!(after(&args, "--dit_model"), "seedvr2_ema_3b-Q4_K_M.gguf");
        assert_eq!(after(&args, "--resolution"), "960");
        assert_eq!(after(&args, "--max_resolution"), "1920");
        assert_eq!(after(&args, "--seed"), "7");
        assert_eq!(after(&args, "--blocks_to_swap"), "16");
        assert!(args.contains(&"--vae_decode_tiled".to_string()));
    }

    #[test]
    fn the_larger_model_swaps_more_of_itself_out_of_the_card() {
        let args = upscale_args(
            &config(),
            &job(Model::Seed7b),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            Path::new("weights"),
        );

        assert_eq!(after(&args, "--dit_model"), "seedvr2_ema_7b-Q4_K_M.gguf");
        assert_eq!(after(&args, "--blocks_to_swap"), "32");
    }

    #[test]
    fn a_clip_is_written_with_the_picture_of_the_result_and_the_sound_of_the_upload() {
        let webm = finish_args(
            Path::new("up.mp4"),
            Path::new("in.mp4"),
            Path::new("out.webm"),
            VideoFormat::Webm,
            7,
        );
        let ogv = finish_args(
            Path::new("up.mp4"),
            Path::new("in.mp4"),
            Path::new("out.ogv"),
            VideoFormat::Ogv,
            12,
        );

        assert_eq!(after(&webm, "-c:v"), "libvpx-vp9");
        assert_eq!(after(&ogv, "-c:v"), "libtheora");
        // Quality is clamped to what Theora takes.
        assert_eq!(after(&ogv, "-q:v"), "10");
        for args in [&webm, &ogv] {
            let maps: Vec<_> = args
                .iter()
                .enumerate()
                .filter(|(_, a)| *a == "-map")
                .map(|(i, _)| args[i + 1].as_str())
                .collect();
            assert_eq!(maps, ["0:v:0", "1:a:0?"]);
            assert!(args.contains(&"-shortest".to_string()));
        }
    }

    #[tokio::test]
    async fn the_program_runs_offline_and_without_a_hugging_face_token() {
        let folder = Folder::new().await.unwrap();
        let command = seedvr2(
            &config(),
            &job(Model::Seed3b),
            &folder,
            Path::new("in.mp4"),
            Path::new("out.mp4"),
        )
        .unwrap();
        let env: std::collections::HashMap<_, _> = command
            .as_std()
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?.to_string(), v?.to_str()?.to_string())))
            .collect();
        let args: Vec<_> = command
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        drop(command);

        assert_eq!(env["HF_HUB_OFFLINE"], "1");
        assert_eq!(env["HF_HUB_DISABLE_IMPLICIT_TOKEN"], "1");
        assert!(!env.contains_key("HF_TOKEN"));
        // PyTorch cannot start without a user name, and writes its cache in the job's folder.
        assert_eq!(env["USERNAME"], "inferix");
        assert!(env["TORCHINDUCTOR_CACHE_DIR"].contains("inferix-restore-"));
        assert_eq!(&args[..3], ["-I", "-X", "utf8"]);
        assert!(args[3].ends_with("inference_cli.py"));
    }

    #[test]
    fn a_folder_that_cannot_be_removed_at_once_is_removed_when_it_can() {
        let path = std::env::temp_dir().join(format!("inferix-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        let held = std::fs::File::create(path.join("held.log")).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(held);
        });

        let result = remove_with_retries(&path, 20, Duration::from_millis(50));
        release.join().unwrap();

        assert!(result.is_ok());
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn a_folder_is_removed_when_it_is_dropped() {
        let folder = Folder::new().await.unwrap();
        let path = folder.path.clone();
        assert!(path.is_dir());
        drop(folder);
        assert!(!path.exists());
    }
}
