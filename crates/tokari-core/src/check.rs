//! The daily look at whether the books agree with themselves.

use tokari_data::{checks, settings};

use crate::config::to_json;
use crate::{Core, CoreError};

const DAY: &str = "checked_on";
const FOUND: &str = "check_found";

impl Core {
    /// Whether today's check still has to be made.
    pub fn check_due(&self) -> Result<bool, CoreError> {
        if self.practice || self.needs_setup()? {
            return Ok(false);
        }
        let today = self.local_day(self.clock.now()).to_string();
        Ok(settings::get(self.db.read(), DAY)?.is_none_or(|day| day != today))
    }

    /// Compares what is stored twice, and keeps what does not agree. Nothing is
    /// set right by itself, since either side may be the wrong one.
    pub fn run_checks(&mut self) -> Result<Vec<String>, CoreError> {
        let now = self.clock.now();
        let today = self.local_day(now).to_string();
        let found = checks::run(self.db.read())?;
        let text = to_json(&found)?;
        self.db.write(|c| {
            settings::set(c, DAY, &today)?;
            settings::set(c, FOUND, &text)?;
            if !found.is_empty() {
                let detail = found.join(" ");
                tokari_data::audit::append(c, now, None, "check.failed", Some(&detail))?;
            }
            Ok(())
        })?;
        Ok(found)
    }

    /// What the last check found, and the day it was made.
    pub fn check_result(&self) -> Result<(Vec<String>, Option<String>), CoreError> {
        Ok((
            self.load_json(FOUND)?.unwrap_or_default(),
            settings::get(self.db.read(), DAY)?,
        ))
    }
}
