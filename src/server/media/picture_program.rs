//! Runs a Python program once on one picture. The program reads and writes files, so each run
//! gets a folder of its own in the temp folder, which is removed afterwards.

use std::ffi::OsString;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::Bytes;

use super::child_run;

/// A Python program that reads one picture and writes one.
pub(crate) struct PictureProgram<'a> {
    pub python: &'a Path,
    pub script: &'a Path,
    /// Names the program in errors.
    pub what: &'a str,
    /// Start of the name of the run's folder, which the temp sweep knows.
    pub folder_prefix: &'a str,
    pub limit: Duration,
}

impl PictureProgram<'_> {
    /// Run it on `png`. `arguments` gets the paths of the picture to read and of the one the
    /// program is to write, and returns what the program is told.
    pub(crate) async fn run(
        &self,
        png: &[u8],
        arguments: impl FnOnce(&Path, &Path) -> Result<Vec<OsString>>,
    ) -> Result<Bytes> {
        let folder =
            std::env::temp_dir().join(format!("{}{}", self.folder_prefix, uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&folder).await?;
        let result = self.run_in(&folder, png, arguments).await;
        if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
            tracing::warn!(%error, program = self.what, "could not remove the run's folder");
        }
        result
    }

    async fn run_in(
        &self,
        folder: &Path,
        png: &[u8],
        arguments: impl FnOnce(&Path, &Path) -> Result<Vec<OsString>>,
    ) -> Result<Bytes> {
        let (input, output) = (folder.join("in.png"), folder.join("out.png"));
        tokio::fs::write(&input, png).await?;
        // Named from the server's folder, because the program starts in the run's.
        let script = std::path::absolute(self.script)?;
        let log = folder.join("output.log");
        let said = File::create(&log)?;
        let mut command = child_run::python(self.python, folder);
        command
            .arg(script)
            .args(arguments(&input, &output)?)
            .stdout(said.try_clone()?)
            .stderr(said);
        // Dropping the future, on a client gone, stops the program.
        let cancel = AtomicBool::new(false);
        child_run::finished(command, self.what, &log, self.limit, &cancel).await?;
        let picture = tokio::fs::read(&output)
            .await
            .with_context(|| format!("the {} wrote no picture", self.what))?;
        Ok(picture.into())
    }
}
