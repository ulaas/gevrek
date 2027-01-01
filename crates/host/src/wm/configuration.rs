//! The configuration: what the server is asked to run, what is written in
//! the file, and what runs, published.
//!
//! A request carries the revision it was made against; one made against a
//! configuration that no longer runs is refused, so that two editors do not
//! undo each other's changes without knowing. A change made here (a toggle
//! from a key) is published at the end of the pass, or before a request is
//! judged, so that it has a revision of its own.

use super::published::Published;
use super::reload::Reload;
use super::WmHost;
use gevrek_model::config::Config;
use gevrek_model::lent;

/// The host's handling of the configuration, for every backend.
pub trait Configuration: WmHost {
    /// Take a configuration request from the server, or an edit of the
    /// file, and apply it. Runs while the WM is paused too: a change made
    /// in the editor does not wait for the resume.
    fn apply_configuration_changes(&mut self) {
        let mut request = {
            let host = self.parts().host;
            host.config_receiver
                .as_ref()
                .and_then(|receiver| receiver.try_recv().ok())
        };
        if let Some(base) = request.as_ref().and_then(|request| request.base_revision()) {
            // A change made here since the last publish gets its revision
            // first; the request is judged against what really runs.
            self.publish_config_if_changed();
            let parts = self.parts();
            let running = parts
                .host
                .config_publisher
                .as_ref()
                .map(|publisher| publisher.revision());
            if let Some(running) = running.filter(|running| *running != base) {
                log::info!(
                    "Refusing a configuration based on revision {base}: revision {running} is running"
                );
                // The server already saved the refused configuration; the
                // running one is put back so the watcher does not load it.
                let saved = request.as_ref().is_some_and(|request| request.is_saved());
                if let Some(watcher) = parts.host.watcher.as_mut().filter(|_| saved) {
                    if let Err(error) = lent::without(parts.config).save(watcher.path()) {
                        log::warn!("Could not restore the configuration file: {error}");
                    }
                    watcher.acknowledge();
                }
                if let Some(publisher) = &parts.host.config_publisher {
                    publisher.refuse_request();
                }
                request = None;
            }
        }
        let from_request = request.is_some();
        // (None: nothing was read.)
        let mut fault = None;
        let new_config = {
            let parts = self.parts();
            match request {
                Some(request) => {
                    // The server wrote the file before asking: not an edit
                    // from outside.
                    // (One that is only tried is not in the file, and says
                    // nothing of what is there.)
                    if request.is_saved() {
                        if let Some(watcher) = &mut parts.host.watcher {
                            watcher.acknowledge();
                        }
                        fault = Some(None);
                    }
                    Some(request.resolve(parts.config))
                }
                None => parts.host.watcher.as_mut().and_then(|watcher| {
                    if !watcher.poll() {
                        return None;
                    }
                    match Config::load(watcher.path()) {
                        Ok(config) => {
                            fault = Some(None);
                            log::info!(
                                "Configuration file changed on disk; reloading {}",
                                watcher.path().display()
                            );
                            Some(config)
                        }
                        Err(error) => {
                            log::warn!(
                                "Configuration file changed but could not be loaded: {error}"
                            );
                            fault = Some(Some(format!("{error:#}")));
                            None
                        }
                    }
                }),
            }
        };
        let host = self.parts().host;
        if let Some(fault) = fault.filter(|fault| *fault != host.config_fault) {
            host.config_fault = fault;
            if new_config.is_none() {
                self.publish_state(Some("configuration".to_string()));
            }
        }
        let Some(mut new_config) = new_config else {
            return;
        };
        // (What the tutorial has of it stays for the time of its lesson,
        // whoever changes the rest.)
        if self.host().lent {
            lent::put_on(&mut new_config);
        } else {
            lent::take_off(&mut new_config);
        }
        self.noted_work();
        self.reload_configuration(new_config);
        // The state as it is now, before anybody is told that the
        // configuration is: who made the change asks for the state as soon
        // as it hears, and is to get what the change made of it (a
        // workspace's new title, on its tab).
        self.publish_state(Some("configuration".to_string()));
        if from_request {
            // Its own publish, right away: the server waits for this
            // request, and its revision is not to be shared with a toggle
            // made later in the same pass.
            let parts = self.parts();
            parts.host.config_dirty = false;
            if let Some(publisher) = &parts.host.config_publisher {
                let revision = publisher.publish_request(&lent::without(parts.config));
                log::debug!("Published requested configuration as revision {revision}");
            }
        }
    }

    /// What the tutorial has of the configuration is put on, or taken off.
    /// Nobody is told of another configuration: it is none.
    fn lend(&mut self, on: bool) {
        if std::mem::replace(&mut self.parts().host.lent, on) == on {
            return;
        }
        let mut config = self.config().clone();
        if on {
            lent::put_on(&mut config);
        } else {
            lent::take_off(&mut config);
        }
        let dirty = self.host().config_dirty;
        self.reload_configuration(config);
        self.parts().host.config_dirty = dirty;
    }

    /// Publish the configuration if it changed here since it was last.
    fn publish_config_if_changed(&mut self) {
        let parts = self.parts();
        if !std::mem::take(&mut parts.host.config_dirty) {
            return;
        }
        if let Some(publisher) = &parts.host.config_publisher {
            let revision = publisher.publish(&lent::without(parts.config));
            log::debug!("Published running configuration revision {revision}");
        }
    }

    /// Write the running configuration to the file it was read from (when
    /// there is one), as the file's own content, not as an edit from
    /// outside.
    fn save_running_configuration(&mut self) {
        let parts = self.parts();
        if let Some(watcher) = &mut parts.host.watcher {
            if let Err(error) = lent::without(parts.config).save(watcher.path()) {
                log::warn!("Could not write the configuration file: {error}");
            }
            watcher.acknowledge();
        }
    }
}

impl<T: WmHost + ?Sized> Configuration for T {}
