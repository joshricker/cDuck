// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Only this module knows the offered release. The WebView can request an
//! action, never supply a URL, checksum, path or executable to install.
mod fetch;
mod install;

use crate::config::UpdateMode;
use fetch::Release;
pub(crate) use fetch::version;
pub use install::wait_for_previous;
use serde_json::{Value, json};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DAY: Duration = Duration::from_secs(24 * 3600);

enum Status {
    Idle,
    Checking,
    Current,
    Available(Release),
    Downloading(String),
    Ready(String, Vec<u8>),
    Failed(String),
}

pub struct Updater {
    status: Status,
    next_check: Instant,
    pending: Option<Receiver<Result<Status, String>>>,
}

impl Updater {
    pub fn new() -> Self {
        Self {
            status: Status::Idle,
            next_check: Instant::now() + Duration::from_secs(15),
            pending: None,
        }
    }

    pub fn snapshot(&self) -> Value {
        let (state, version, error): (_, &str, &str) = match &self.status {
            Status::Idle => ("idle", "", ""),
            Status::Checking => ("checking", "", ""),
            Status::Current => ("current", "", ""),
            Status::Available(r) => ("available", &r.version, ""),
            Status::Downloading(v) => ("downloading", v, ""),
            Status::Ready(v, _) => ("ready", v, ""),
            Status::Failed(e) => ("failed", "", e),
        };
        json!({"state":state, "current":VERSION, "version":version, "error":error})
    }

    pub fn offered(&self) -> Option<&str> {
        match &self.status {
            Status::Available(r) => Some(&r.version),
            Status::Ready(v, _) | Status::Downloading(v) => Some(v),
            _ => None,
        }
    }

    fn begin(
        &mut self,
        status: Status,
        job: impl FnOnce() -> Result<Status, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let spawn = thread::Builder::new()
            .name("cDuck update".into())
            .spawn(move || {
                let _ = tx.send(job());
            });
        if spawn.is_ok() {
            self.pending = Some(rx);
            self.status = status;
        } else {
            self.status = Status::Failed("Could not start the update check.".into());
        }
    }

    pub fn check(&mut self) {
        if self.pending.is_none() && !matches!(self.status, Status::Ready(..)) {
            self.next_check = Instant::now() + DAY;
            self.begin(Status::Checking, || {
                Ok(fetch::check(VERSION)?.map_or(Status::Current, Status::Available))
            });
        }
    }

    pub fn download(&mut self) {
        if let Status::Available(release) = &self.status {
            let release = release.clone();
            self.begin(Status::Downloading(release.version.clone()), move || {
                let archive = fetch::download(&release)?;
                let image = install::extract(&archive)?;
                Ok(Status::Ready(release.version, image))
            });
        }
    }

    // The desktop only exits after the replacement has successfully launched.
    pub fn install(&mut self) -> bool {
        if let Status::Ready(version, image) = &self.status {
            if crate::config::state_dir()
                .and_then(|dir| crate::upgrade::backup_for(&dir, version))
                .is_err()
            {
                self.status = Status::Failed("Could not back up settings. Check free space and access to the cDuck data folder before updating.".into());
                return false;
            }
            match install::restart(version, image) {
                Ok(()) => return true,
                Err(error) => self.status = Status::Failed(error),
            }
        }
        false
    }

    pub fn tick(&mut self, mode: UpdateMode) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.pending {
            self.status = match rx.try_recv() {
                Ok(Ok(status)) => status,
                Ok(Err(reason)) => Status::Failed(reason),
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {
                    Status::Failed("Update check interrupted.".into())
                }
            };
            self.pending = None;
            changed = true;
        }
        if mode == UpdateMode::Download && matches!(self.status, Status::Available(_)) {
            self.download();
            return true;
        }
        if mode != UpdateMode::Manual
            && Instant::now() >= self.next_check
            && !matches!(self.status, Status::Ready(..))
        {
            self.check();
            return true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_checks_and_unsolicited_install_are_no_ops() {
        let mut updater = Updater::new();
        updater.next_check = Instant::now();
        assert!(!updater.tick(UpdateMode::Manual));
        updater.download();
        assert!(!updater.install());
        assert_eq!(updater.snapshot()["state"], "idle");
        assert!(updater.pending.is_none());
    }

    #[test]
    fn background_result_cannot_trigger_install_or_another_check() {
        let mut updater = Updater::new();
        updater.next_check = Instant::now();
        let (tx, rx) = mpsc::channel();
        updater.pending = Some(rx);
        updater.status = Status::Downloading("1.0.0".into());
        assert!(!updater.tick(UpdateMode::Check));
        assert!(!updater.install());
        tx.send(Ok(Status::Ready("1.0.0".into(), vec![]))).unwrap();
        assert!(updater.tick(UpdateMode::Download));
        assert!(!updater.tick(UpdateMode::Download));
        updater.check();
        assert_eq!(updater.snapshot()["state"], "ready");
        assert_eq!(updater.offered(), Some("1.0.0"));
        assert!(updater.pending.is_none());
    }

    #[test]
    fn disconnected_update_thread_does_not_stall_desktop() {
        let mut updater = Updater::new();
        updater.pending = Some(mpsc::channel().1);
        assert!(updater.tick(UpdateMode::Manual));
        assert_eq!(updater.snapshot()["state"], "failed");
        assert!(!updater.tick(UpdateMode::Manual));
    }
}
