//! What all parts share: the bus, the settings file, events, and the queue of slow work.

use crate::apps::Icons;
use crate::clock;
use crate::config::Config;
use crate::events::Events;
use crate::luna::Bus;
use offpixel_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Files and directories of the TV and of the Homebrew Channel.
pub struct Paths {
    pub config: PathBuf,
    /// webOS preferences, where the Homebrew Channel keeps its flag files too.
    pub preferences: PathBuf,
    pub homebrew: PathBuf,
    pub sshd: PathBuf,
    pub lean_conf: PathBuf,
    pub lean_hook: PathBuf,
    /// Read by webOS at power-on to decide what to show first.
    pub last_input: PathBuf,
}

impl Paths {
    pub fn on_tv() -> Paths {
        Paths {
            config: std::env::var_os("OFFPIXEL_TVD_CONFIG").map_or_else(
                || "/var/lib/webosbrew/offpixel/service.json".into(),
                PathBuf::from,
            ),
            preferences: "/var/luna/preferences".into(),
            homebrew: "/media/developer/apps/usr/palm/services/org.webosbrew.hbchannel.service"
                .into(),
            sshd: "/var/lib/webosbrew/sshd".into(),
            lean_conf: "/var/lib/webosbrew/lean.conf".into(),
            lean_hook: "/var/lib/webosbrew/init.d/lean".into(),
            last_input: "/var/lib/eim/lastinput".into(),
        }
    }

    #[cfg(test)]
    pub fn below(dir: &std::path::Path) -> Paths {
        Paths {
            config: dir.join("service.json"),
            preferences: dir.join("preferences"),
            homebrew: dir.join("homebrew"),
            sshd: dir.join("sshd"),
            lean_conf: dir.join("lean.conf"),
            lean_hook: dir.join("lean"),
            last_input: dir.join("lastinput"),
        }
    }
}

/// Work done one at a time and in order: a change of brightness takes about a hundred calls.
#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    Backlight(u8),
    Night {
        on: bool,
        scheduled: bool,
    },
    Panel {
        max: bool,
    },
    /// The TV has come on: put back what it reset.
    Wake,
    Overrides,
    BootTarget,
}

#[derive(Default)]
struct Queue(VecDeque<Job>);

impl Queue {
    fn push(&mut self, job: Job) {
        if let (Some(last @ Job::Backlight(_)), Job::Backlight(_)) = (self.0.back_mut(), &job) {
            *last = job; // the slider has moved on
        } else if !(matches!(job, Job::Wake | Job::Overrides | Job::BootTarget)
            && self.0.contains(&job))
        {
            self.0.push_back(job);
        }
    }
}

pub struct Core {
    pub bus: Box<dyn Bus>,
    pub paths: Paths,
    pub events: Events,
    config: Mutex<Config>,
    changed: Condvar,
    jobs: Mutex<Queue>,
    work: Condvar,
    /// Which dimensions (input, picture mode, ...) a TV setting depends on. Fixed per firmware.
    pub dimensions: Mutex<BTreeMap<String, Vec<String>>>,
    /// By app id, from the last list of apps.
    pub icons: Mutex<BTreeMap<String, Icons>>,
    /// Last power state, empty if unknown.
    pub power: Mutex<String>,
    /// The full-screen app in front, below any overlay. Empty if unknown.
    pub front: Mutex<String>,
    /// When we opened LG's settings ourselves.
    pub lg_settings: Mutex<Option<Instant>>,
}

impl Core {
    pub fn new(bus: Box<dyn Bus>, paths: Paths) -> Core {
        let config = Config::load(&paths.config);
        Core {
            bus,
            events: Events::new(clock::now() * 1000),
            config: Mutex::new(config),
            paths,
            changed: Condvar::new(),
            jobs: Mutex::default(),
            work: Condvar::new(),
            dimensions: Mutex::default(),
            icons: Mutex::default(),
            power: Mutex::default(),
            front: Mutex::default(),
            lg_settings: Mutex::default(),
        }
    }

    pub fn luna(&self, uri: &str, params: Value) -> Value {
        self.bus.call(uri, &params, None, 5000)
    }

    pub fn config(&self) -> Config {
        self.config.lock().unwrap().clone()
    }

    /// Change the settings and store them. What was changed counts even if it cannot be stored.
    pub fn update<T>(&self, change: impl FnOnce(&mut Config) -> T) -> io::Result<T> {
        let mut config = self.config.lock().unwrap();
        let before = config.clone();
        let out = change(&mut config);
        if *config != before {
            self.changed.notify_all();
            config.save(&self.paths.config)?;
        }
        Ok(out)
    }

    /// [`Core::update`] where nobody waits for an answer.
    pub fn remember(&self, change: impl FnOnce(&mut Config)) {
        if let Err(e) = self.update(change) {
            eprintln!("{}: {e}", self.paths.config.display());
        }
    }

    /// Sleep until the settings change, or until the time is up.
    pub fn wait_for_change(&self, timeout: Duration) {
        let config = self.config.lock().unwrap();
        drop(self.changed.wait_timeout(config, timeout));
    }

    pub fn push(&self, job: Job) {
        self.jobs.lock().unwrap().push(job);
        self.work.notify_one();
    }

    /// Do the queued work, forever.
    pub fn work(&self) {
        loop {
            let mut jobs = self.jobs.lock().unwrap();
            let job = loop {
                match jobs.0.pop_front() {
                    Some(job) => break job,
                    None => jobs = self.work.wait(jobs).unwrap(),
                }
            };
            drop(jobs);
            self.perform(job);
        }
    }

    pub fn perform(&self, job: Job) {
        match job {
            Job::Backlight(level) => self.set_backlight(level),
            Job::Night { on, scheduled } => self.set_night(on, scheduled),
            Job::Panel { max } => self.set_panel(max),
            Job::Wake => self.restore_picture(),
            Job::Overrides => self.enforce_overrides(),
            Job::BootTarget => self.keep_boot_target(),
        }
    }

    #[cfg(test)]
    pub fn finish_jobs(&self) {
        loop {
            let job = self.jobs.lock().unwrap().0.pop_front();
            match job {
                Some(job) => self.perform(job),
                None => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queue_skips_what_is_outdated() {
        let mut q = Queue::default();
        let night = Job::Night {
            on: true,
            scheduled: false,
        };
        for job in [
            Job::Backlight(10),
            Job::Backlight(20),
            night.clone(),
            Job::Backlight(30),
            Job::Overrides,
            Job::Overrides,
        ] {
            q.push(job);
        }
        assert_eq!(
            q.0,
            [
                Job::Backlight(20),
                night,
                Job::Backlight(30),
                Job::Overrides
            ]
        );
    }
}
