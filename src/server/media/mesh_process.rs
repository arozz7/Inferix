//! Runs a 3D generator once. Both read and write files, so each run gets a folder of its
//! own, which is removed afterwards.

use std::fs::File;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use image::ImageFormat;
use tokio::process::Command;
use tokio::time::Instant;

use super::glb;
use super::mesh::{Generator, MeshOptions};
use crate::config::MeshConfig;

/// All a generator is given of this process's environment: enough to start and find the
/// GPU. Nothing else, so that no key or token reaches third-party code this way.
const KEPT: [&str; 7] = [
    "SYSTEMROOT",
    "PATH",
    "TEMP",
    "TMP",
    "HOME",
    "LD_LIBRARY_PATH",
    "CUDA_VISIBLE_DEVICES",
];
/// Every binary glTF file starts with this.
const GLB_MAGIC: &[u8] = b"glTF";
/// How often a running generator is checked for a cancellation.
const CHECK_EVERY: Duration = Duration::from_millis(500);

/// How a run ended, when it did not fail.
#[derive(Debug)]
pub(crate) enum Made {
    Model(Bytes),
    Cancelled,
}

/// One of the programs that make models, with where to find it.
#[derive(Debug, Clone)]
pub(crate) enum Maker {
    Trellis {
        cli: PathBuf,
        weights: PathBuf,
        resolution: u32,
        limit: Duration,
    },
    TripoSr {
        python: PathBuf,
        script: PathBuf,
        code: PathBuf,
        weights: PathBuf,
        limit: Duration,
    },
}

impl Maker {
    /// The program behind `generator`, if the settings for it are complete.
    pub(crate) fn from_config(generator: Generator, config: &MeshConfig) -> Option<Self> {
        Some(match generator {
            Generator::Trellis => Self::Trellis {
                cli: config.trellis.cli.clone()?,
                weights: config.trellis.model_dir.clone()?,
                resolution: config.trellis.resolution,
                limit: Duration::from_secs(config.trellis.timeout_secs),
            },
            Generator::TripoSr => Self::TripoSr {
                python: config.python.clone()?,
                script: config.script.clone(),
                code: config.code_dir.clone()?,
                weights: config.model_dir.clone()?,
                limit: Duration::from_secs(config.timeout_secs),
            },
        })
    }

    /// A `.glb` of the object in `picture`, a PNG, JPEG or WebP with transparency. Setting
    /// `cancel` stops the program.
    pub(crate) async fn make(
        &self,
        picture: Bytes,
        options: &MeshOptions,
        seed: i64,
        cancel: &AtomicBool,
    ) -> Result<Made> {
        let folder = std::env::temp_dir().join(format!("inferix-3d-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&folder).await?;
        let result = self.run_in(&folder, picture, options, seed, cancel).await;
        if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
            tracing::warn!(%error, "could not remove the 3D job's folder");
        }
        result
    }

    async fn run_in(
        &self,
        folder: &Path,
        picture: Bytes,
        options: &MeshOptions,
        seed: i64,
        cancel: &AtomicBool,
    ) -> Result<Made> {
        let (input, output) = (folder.join("in.png"), folder.join("out.glb"));
        tokio::fs::write(&input, as_png(picture)?).await?;
        let log = folder.join("output.log");
        let said = File::create(&log)?;
        let mut command = self.command(folder, &input, &output, options, seed);
        command
            .stdin(Stdio::null())
            .stdout(said.try_clone()?)
            .stderr(said)
            .kill_on_drop(true);
        let (limit, placed_here) = match self {
            Self::Trellis { limit, .. } => (*limit, true),
            Self::TripoSr { limit, .. } => (*limit, false),
        };
        if !finished(command, &log, limit, cancel).await? {
            return Ok(Made::Cancelled);
        }
        let model = tokio::fs::read(&output)
            .await
            .context("the 3D generator wrote no model")?;
        if !model.starts_with(GLB_MAGIC) {
            bail!("the 3D generator did not write a .glb file");
        }
        // TripoSR's script places its own model; trellis-cli writes it in a unit box.
        if placed_here {
            return Ok(Made::Model(glb::stand(&model, options.height)?.into()));
        }
        Ok(Made::Model(model.into()))
    }

    pub(super) fn command(
        &self,
        folder: &Path,
        input: &Path,
        output: &Path,
        options: &MeshOptions,
        seed: i64,
    ) -> Command {
        let mut command = match self {
            Self::Trellis { cli, .. } => Command::new(cli),
            Self::TripoSr { python, .. } => Command::new(python),
        };
        command.env_clear();
        for name in KEPT {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        match self {
            Self::Trellis {
                weights,
                resolution,
                ..
            } => {
                command
                    .current_dir(folder)
                    .env("TEMP", folder)
                    .env("TMP", folder)
                    .arg("--image")
                    .arg(input)
                    .arg("--output")
                    .arg(output)
                    .arg("--models")
                    .arg(weights)
                    .arg("--res")
                    .arg(resolution.to_string())
                    // On the CPU a model takes the better part of an hour.
                    .arg("--require-gpu")
                    // PNG textures: every engine and viewer reads them.
                    .args(["--webp", "off"])
                    .arg("--seed")
                    .arg(seed.to_string());
                if options.texture == 0 {
                    command.arg("--no-texture");
                } else {
                    command
                        .arg("--faces")
                        .arg(options.triangles.to_string())
                        .arg("--atlas")
                        .arg(options.texture.to_string());
                }
            }
            Self::TripoSr {
                script,
                code,
                weights,
                ..
            } => {
                command
                    // Without a home directory, the libraries cache in the working directory.
                    .env("HF_HOME", folder)
                    .arg("-I")
                    .arg(script)
                    .arg("--code")
                    .arg(code)
                    .arg("--model")
                    .arg(weights)
                    .arg("--image")
                    .arg(input)
                    .arg("--out")
                    .arg(output)
                    .arg("--triangles")
                    .arg(options.triangles.to_string())
                    .arg("--resolution")
                    .arg(options.resolution.to_string())
                    .arg("--threshold")
                    .arg(options.threshold.to_string())
                    .arg("--texture")
                    .arg(options.texture.to_string())
                    .arg("--height")
                    .arg(options.height.to_string());
            }
        }
        command
    }
}

/// `picture` as a PNG, which is the one format both generators are sure to read.
fn as_png(picture: Bytes) -> Result<Bytes> {
    if picture.starts_with(b"\x89PNG") {
        return Ok(picture);
    }
    let mut png = Cursor::new(Vec::new());
    image::load_from_memory(&picture)?.write_to(&mut png, ImageFormat::Png)?;
    Ok(png.into_inner().into())
}

/// Run `command` to its end. `false` if it was stopped because `cancel` was set.
async fn finished(
    mut command: Command,
    log: &Path,
    limit: Duration,
    cancel: &AtomicBool,
) -> Result<bool> {
    let mut child = command.spawn().context("the 3D generator did not start")?;
    let deadline = Instant::now() + limit;
    loop {
        if let Ok(status) = tokio::time::timeout(CHECK_EVERY, child.wait()).await {
            let status = status?;
            if status.success() {
                return Ok(true);
            }
            let said = tokio::fs::read(log).await.unwrap_or_default();
            let said = String::from_utf8_lossy(&said);
            let last = said.lines().rev().find(|line| !line.trim().is_empty());
            tracing::warn!(output = last.unwrap_or(""), "3D generator failed");
            bail!("the 3D model could not be made ({status}); see the server log");
        }
        let cancelled = cancel.load(Ordering::SeqCst);
        if cancelled || Instant::now() >= deadline {
            child
                .kill()
                .await
                .context("the 3D generator did not stop")?;
            if cancelled {
                return Ok(false);
            }
            bail!("the 3D model was not done within {limit:?}");
        }
    }
}
