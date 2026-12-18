//! The root solution the installed system runs and the modules it serves:
//! read from the data partition, and told what to do with them by the files
//! the solution reads there, which any of Magisk, KernelSU (SukiSU among
//! its forks) or APatch keeps the same way.

use anyhow::Result;
use skyward_root::Store;
use std::os::fd::RawFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Where the solutions keep theirs, under the data partition: open once the
/// partition is, whether or not its users have unlocked their own files.
const ADB: &str = "/data/adb";

/// The solution and the modules it serves, for the pages to show.
pub fn read() -> Result<Store, String> {
    Store::read().map_err(|e| format!("{e:#}"))
}

/// What the phone's system runs, which the scripts of a module ask after.
pub fn installed() -> Option<skyward_root::Installed> {
    skyward_root::installed_at(Path::new(ADB))
}

/// Serve the module `id` at the next start, or leave it out of it.
pub fn serve(id: &str, served: bool) -> Result<()> {
    skyward_root::set_enabled(Path::new(ADB), id, served)
}

/// Have the solution take the module `id` away at the next start, or keep
/// it.
pub fn remove(id: &str, removed: bool) -> Result<()> {
    skyward_root::set_removing(Path::new(ADB), id, removed)
}

/// Leave every module out of the next start, giving how many were served.
pub fn disable_all() -> Result<usize> {
    skyward_root::disable_all(Path::new(ADB))
}

/// The work on modules a worker does.
pub enum Task {
    /// Unpack the module the zip at `path` holds into the store, in place of
    /// a module of the same id, running the module's own script first where
    /// `script` says to.
    Install { path: PathBuf, script: bool },
}

/// How work on modules ended.
#[derive(Clone)]
pub enum End {
    Done,
    /// Stopped as asked, with nothing of the module left behind.
    Stopped,
    Failed(String),
}

/// What work on modules tells while it goes.
#[derive(Clone)]
pub enum Event {
    /// The files unpacked so far, of how many the zip holds.
    Unpacked { done: u64, total: u64 },
    /// A line of what the module's script said.
    Line(String),
    Ended(End),
}

pub struct Worker {
    cancel: Arc<AtomicBool>,
    /// The screen lets it go once the work has ended.
    worker: skyward_sys::worker::Worker<Event>,
}

impl Worker {
    pub fn start(task: Task) -> Result<Worker> {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let worker = skyward_sys::worker::Worker::start("modules", move |tell| {
            let Task::Install { path, script: wants_script } = task;
            let said = tell.clone();
            let mut run = |at: &skyward_root::install::Running<'_>, cancel: &AtomicBool| {
                let job = skyward_root::script::Job {
                    dir: at.dir,
                    id: at.id,
                    name: at.name,
                    author: at.author,
                    zip: at.zip,
                    tmp: at.tmp,
                    installed: at.installed,
                    legacy: at.legacy,
                };
                skyward_root::script::run(&job, cancel, &mut |line| {
                    said.tell(Event::Line(line));
                })
            };
            let mut script = wants_script.then_some(&mut run as skyward_root::install::Script<'_>);
            let unpacked = tell.clone();
            let installed = installed();
            let done = skyward_root::install::add(
                Path::new(ADB),
                &path,
                installed.as_ref(),
                &stop,
                &mut |told| {
                    let skyward_root::install::Told::Unpacked { done, total } = told;
                    unpacked.tell(Event::Unpacked { done, total });
                },
                script.as_mut().map(|run| &mut **run as &mut dyn FnMut(&skyward_root::install::Running<'_>, &AtomicBool) -> Result<()>),
            );
            tell.tell(Event::Ended(match done {
                Ok(_) => End::Done,
                Err(e) if e.is::<skyward_root::Stopped>() => End::Stopped,
                Err(e) => End::Failed(format!("{e:#}")),
            }));
        })?;
        Ok(Worker { cancel, worker })
    }

    /// Readable while events wait.
    pub fn fd(&self) -> RawFd {
        self.worker.fd()
    }

    /// The events since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.worker.events()
    }

    /// Ask the work to stop; it does between two files, or by ending the
    /// module's script.
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
