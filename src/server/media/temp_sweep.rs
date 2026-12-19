//! Removes working folders that jobs left in the temp folder.
//!
//! A job removes its own folder when it ends. One that was running when Inferix was killed
//! never gets there, so the folders are looked for at startup and every hour after.

use std::path::Path;
use std::time::{Duration, SystemTime};

/// A job's folder is named one of these and a UUID.
const JOB_FOLDERS: [&str; 10] = [
    "inferix-3d-",
    "inferix-check-",
    "inferix-music-",
    "inferix-similarity-",
    "inferix-notes-",
    "inferix-stems-",
    "inferix-upscale-",
    "inferix-restore-",
    "inferix-reflection-",
    "inferix-voice-",
];
/// Far longer than any job runs, so that the folders of another Inferix are left alone.
const ABANDONED_AFTER: Duration = Duration::from_secs(6 * 60 * 60);
const EVERY: Duration = Duration::from_secs(60 * 60);

/// Keep the temp folder clear of abandoned job folders, for as long as the server runs.
pub(crate) fn spawn() {
    tokio::spawn(async {
        let mut timer = tokio::time::interval(EVERY);
        loop {
            timer.tick().await;
            let swept =
                tokio::task::spawn_blocking(|| sweep(&std::env::temp_dir(), SystemTime::now()));
            match swept.await {
                Ok(0) => {}
                Ok(removed) => tracing::info!(removed, "removed abandoned job folders"),
                Err(error) => tracing::warn!(%error, "could not look for abandoned job folders"),
            }
        }
    });
}

/// Remove the job folders in `temp` that are abandoned as of `now`. Returns how many went.
fn sweep(temp: &Path, now: SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_str().is_some_and(is_job_folder_name) {
            continue;
        }
        // Of the entry itself: a link is not followed.
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let age = metadata
            .modified()
            .ok()
            .and_then(|at| now.duration_since(at).ok());
        if !metadata.is_dir() || age.is_none_or(|age| age <= ABANDONED_AFTER) {
            continue;
        }
        match std::fs::remove_dir_all(entry.path()) {
            Ok(()) => removed += 1,
            Err(error) => tracing::warn!(%error, "could not remove an abandoned job folder"),
        }
    }
    removed
}

fn is_job_folder_name(name: &str) -> bool {
    JOB_FOLDERS.iter().any(|prefix| {
        name.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 36 && uuid::Uuid::try_parse(rest).is_ok())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0b6f5f0e-3c1a-4a43-9a53-2f6f1f6f2b11";

    struct Temp(std::path::PathBuf);

    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("inferix-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn folder(&self, name: &str) -> std::path::PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("left-behind.wav"), b"x").unwrap();
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn much_later() -> SystemTime {
        SystemTime::now() + ABANDONED_AFTER + Duration::from_secs(60)
    }

    #[test]
    fn every_kind_of_job_folder_goes_once_it_is_old() {
        let temp = Temp::new();
        let folders: Vec<_> = JOB_FOLDERS
            .iter()
            .map(|prefix| temp.folder(&format!("{prefix}{ID}")))
            .collect();

        assert_eq!(sweep(&temp.0, much_later()), JOB_FOLDERS.len());
        assert!(folders.iter().all(|folder| !folder.exists()));
    }

    #[test]
    fn a_folder_that_may_still_be_in_use_stays() {
        let temp = Temp::new();
        let folder = temp.folder(&format!("inferix-music-{ID}"));

        assert_eq!(sweep(&temp.0, SystemTime::now()), 0);
        assert!(folder.exists());
    }

    #[test]
    fn folders_that_are_not_a_jobs_stay_however_old() {
        let temp = Temp::new();
        let names = [
            "inferix-music-".to_string(),
            "inferix-music-my-album".to_string(),
            format!("inferix-music-{ID}-keep"),
            format!("inferix-backups-{ID}"),
            format!("music-{ID}"),
            "inferix-speech".to_string(),
        ];
        let folders: Vec<_> = names.iter().map(|name| temp.folder(name)).collect();

        assert_eq!(sweep(&temp.0, much_later()), 0);
        assert!(folders.iter().all(|folder| folder.exists()));
    }

    #[test]
    fn a_file_with_a_job_folders_name_stays() {
        let temp = Temp::new();
        let file = temp.0.join(format!("inferix-3d-{ID}"));
        std::fs::write(&file, b"x").unwrap();

        assert_eq!(sweep(&temp.0, much_later()), 0);
        assert!(file.exists());
    }
}
