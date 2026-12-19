use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8};
use std::sync::{mpsc, Arc};

use super::App;
use crate::atualizacao::{self, Package};

pub enum UpdateStep {
    Ask { package: Package },
    Downloading {
        package: Package,
        percent: Arc<AtomicU8>,
        cancel: Arc<AtomicBool>,
        rx: mpsc::Receiver<Result<PathBuf, String>>,
    },
    /// Waiting for the administrator prompt.
    Launching(mpsc::Receiver<Result<(), String>>),
    /// Linux: the command that installs the downloaded package.
    Command(String),
    Failed(String),
}

impl App {
    pub fn open_update(&mut self) {
        if atualizacao::disponivel().is_some() {
            self.update_seen = true;
            self.update = Some(UpdateStep::Ask { package: Package::detect() });
        }
    }

    /// The installer kills the daemon, and any work in progress with it.
    pub fn busy_for_update(&mut self) -> bool {
        self.refresh_job_statuses();
        self.restore.running || !self.job_status_cache.is_empty()
    }

    pub fn start_update(&mut self, package: Package, version: &str) {
        let locale = crate::i18n::get_locale(&self.config.global_settings.language);
        if self.busy_for_update() {
            self.update = Some(UpdateStep::Failed(locale.update_busy.to_string()));
            return;
        }
        let (tx, rx) = mpsc::channel();
        let percent = Arc::new(AtomicU8::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p, c, v) = (percent.clone(), cancel.clone(), version.to_string());
        std::thread::spawn(move || {
            let _ = tx.send(atualizacao::download(package, &v, &p, &c));
        });
        self.update = Some(UpdateStep::Downloading { package, percent, cancel, rx });
    }

    /// Called on every pass of the main loop.
    pub fn poll_update(&mut self) {
        let locale = crate::i18n::get_locale(&self.config.global_settings.language);
        let next = match &self.update {
            Some(UpdateStep::Downloading { package, rx, .. }) => match rx.try_recv() {
                Ok(Ok(file)) => Some((*package, file)),
                Ok(Err(e)) => {
                    self.update = Some(UpdateStep::Failed(format!("{} {}", locale.update_failed, e)));
                    return;
                }
                Err(_) => None,
            },
            Some(UpdateStep::Launching(rx)) => {
                match rx.try_recv() {
                    Ok(Ok(())) => self.should_quit = true,
                    Ok(Err(e)) => self.update = Some(UpdateStep::Failed(format!("{} {}", locale.update_failed, e))),
                    Err(_) => {}
                }
                return;
            }
            _ => None,
        };
        let Some((package, file)) = next else { return };
        // A scheduled backup may have started during the download.
        self.update = Some(if self.busy_for_update() {
            UpdateStep::Failed(locale.update_busy.to_string())
        } else if package == Package::WindowsSetup {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(atualizacao::launch_setup(&file));
            });
            UpdateStep::Launching(rx)
        } else {
            UpdateStep::Command(package.install_command(&file, crate::system::is_startup_enabled()))
        });
    }
}
