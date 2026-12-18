//! The applications installed on the data partition, and the work the apps
//! page does on them: reading the code and data sizes, clearing an app's
//! data, and uninstalling a user app. Each task runs on a thread of its own,
//! so the pages stay responsive while the partition is walked or emptied.

use anyhow::Result;
use skyward_apps::{App, Layout};
use std::os::fd::RawFd;

/// The task on the data partition.
pub enum Task {
    /// Read the installed apps and the room their code and data take.
    Read,
    /// Clear the data of `package`, keeping the app and its code.
    Clear { package: String },
    /// Uninstall the user app `package`, with its code and all of its data.
    Uninstall { package: String },
}

/// How a change to an app ended.
pub enum End {
    Cleared { freed: u64 },
    /// The app's code and data are gone; `package` stays listed until the
    /// package manager reconciles its records on the next start.
    Uninstalled { package: String, freed: u64 },
    Failed(String),
}

/// What work on the apps tells the pages.
pub enum Event {
    /// The installed apps, or why they could not be read.
    Read(Result<Vec<App>, String>),
    /// Clearing data or uninstalling ended.
    Ended(End),
}

/// The apps page's work, on its own thread until it is done.
pub struct Worker {
    /// The screen lets it go once the work has ended.
    worker: skyward_sys::worker::Worker<Event>,
}

impl Worker {
    pub fn start(task: Task) -> Result<Worker> {
        let worker = skyward_sys::worker::Worker::start("apps", move |tell| {
            let layout = Layout::android();
            match task {
                Task::Read => {
                    let apps = skyward_apps::scan(&layout).map_err(|e| format!("{e:#}"));
                    tell.tell(Event::Read(apps));
                }
                Task::Clear { package } => {
                    let end = match skyward_apps::clear_data(&layout, &package) {
                        Ok(change) => End::Cleared { freed: change.bytes },
                        Err(e) => End::Failed(format!("{e:#}")),
                    };
                    tell.tell(Event::Ended(end));
                }
                Task::Uninstall { package } => {
                    let end = match skyward_apps::uninstall(&layout, &package) {
                        Ok(change) => End::Uninstalled { package, freed: change.bytes },
                        Err(e) => End::Failed(format!("{e:#}")),
                    };
                    tell.tell(Event::Ended(end));
                }
            }
        })?;
        Ok(Worker { worker })
    }

    /// Readable while events wait.
    pub fn fd(&self) -> RawFd {
        self.worker.fd()
    }

    /// The events since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.worker.events()
    }
}
