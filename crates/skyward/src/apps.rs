//! Reading the installed applications and removing an application's
//! installation files, away from the thread that draws the pages.

use anyhow::Result;
use skyward_app_records::{Package, loader, quarantine};

pub enum Task {
    List { unlocked: bool },
    Remove { name: String, path: String, unlocked: bool },
}

pub enum Event {
    Listed(Result<Vec<Package>, String>),
    Removed { said: Result<String, String>, listed: Result<Vec<Package>, String> },
}

pub struct Worker {
    worker: skyward_sys::worker::Worker<Event>,
}

impl Worker {
    pub fn start(task: Task) -> Result<Worker> {
        let worker = skyward_sys::worker::Worker::start("apps", move |tell| match task {
            Task::List { unlocked } => {
                let answer = loader::installed(unlocked).map_err(|e| format!("{e:#}"));
                tell.tell(Event::Listed(answer));
            }
            Task::Remove { name, path, unlocked } => {
                let said = match quarantine::force_remove(&name, &path) {
                    Ok(()) => Ok("Installation files removed; this is not a normal uninstall, and Android handles app state after reboot".to_string()),
                    Err(e) => Err(format!("{e:#}")),
                };
                let listed = loader::installed(unlocked).map_err(|e| format!("{e:#}"));
                tell.tell(Event::Removed { said, listed });
            }
        })?;
        Ok(Worker { worker })
    }

    pub fn fd(&self) -> std::os::fd::RawFd {
        self.worker.fd()
    }

    pub fn events(&self) -> Vec<Event> {
        self.worker.events()
    }
}
