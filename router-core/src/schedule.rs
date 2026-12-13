//! Meeting schedules: block devices during set times each week.

use serde::{Deserialize, Serialize};

/// Which devices a meeting blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingMode {
    /// Block every online device except the ones listed (and trusted ones).
    EveryoneExcept,
    /// Block only the devices listed.
    OnlySelected,
}

/// A weekly meeting during which devices are blocked.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meeting {
    /// Unique within the meeting list.
    pub id: u32,
    /// Shown in the panel and the activity log.
    pub name: String,
    /// Disabled meetings are kept but never start.
    pub enabled: bool,
    /// Days it repeats on: 0 = Sunday … 6 = Saturday.
    pub days: Vec<u8>,
    /// Minutes after midnight, local time. `end_min < start_min` means it runs past midnight.
    pub start_min: u16,
    /// Minutes after midnight, local time, when it ends.
    pub end_min: u16,
    /// Whether `devices` lists exceptions or targets.
    pub mode: MeetingMode,
    /// MAC addresses: allowed devices for `EveryoneExcept`, targets for `OnlySelected`.
    pub devices: Vec<String>,
}

impl Meeting {
    /// Is this meeting running at `minute` (after midnight) on `weekday` (0 = Sunday)?
    pub fn is_active(&self, weekday: u8, minute: u16) -> bool {
        if !self.enabled || self.start_min == self.end_min {
            return false;
        }
        if self.start_min < self.end_min {
            self.days.contains(&weekday) && minute >= self.start_min && minute < self.end_min
        } else {
            // Overnight, e.g. 22:00–02:00: started today, or started yesterday.
            let yesterday = (weekday + 6) % 7;
            (self.days.contains(&weekday) && minute >= self.start_min)
                || (self.days.contains(&yesterday) && minute < self.end_min)
        }
    }

    /// Should this meeting block the device with `mac`?
    pub fn targets(&self, mac: &str) -> bool {
        let listed = self.devices.iter().any(|m| m.eq_ignore_ascii_case(mac));
        match self.mode {
            MeetingMode::EveryoneExcept => !listed,
            MeetingMode::OnlySelected => listed,
        }
    }
}

/// The first enabled meeting running now, if any.
pub fn active(meetings: &[Meeting], weekday: u8, minute: u16) -> Option<&Meeting> {
    meetings.iter().find(|m| m.is_active(weekday, minute))
}

/// Format minutes after midnight as `HH:MM`.
pub fn fmt_min(m: u16) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meeting(days: &[u8], start: u16, end: u16) -> Meeting {
        Meeting {
            id: 1,
            name: "Standup".into(),
            enabled: true,
            days: days.to_vec(),
            start_min: start,
            end_min: end,
            mode: MeetingMode::EveryoneExcept,
            devices: vec!["aa:bb:cc:dd:ee:ff".into()],
        }
    }

    #[test]
    fn daytime_window() {
        let m = meeting(&[1, 2, 3, 4, 5], 600, 630); // Mon–Fri 10:00–10:30
        assert!(m.is_active(1, 600));
        assert!(m.is_active(5, 629));
        assert!(!m.is_active(1, 630));
        assert!(!m.is_active(0, 610)); // Sunday
    }

    #[test]
    fn overnight_window() {
        let m = meeting(&[5], 22 * 60, 120); // Friday 22:00 → Saturday 02:00
        assert!(m.is_active(5, 23 * 60));
        assert!(m.is_active(6, 60));
        assert!(!m.is_active(6, 23 * 60));
    }

    #[test]
    fn targeting() {
        let mut m = meeting(&[1], 0, 60);
        assert!(!m.targets("AA:BB:CC:DD:EE:FF"));
        assert!(m.targets("11:22:33:44:55:66"));
        m.mode = MeetingMode::OnlySelected;
        assert!(m.targets("aa:bb:cc:dd:ee:ff"));
        assert!(!m.targets("11:22:33:44:55:66"));
    }

    #[test]
    fn disabled_never_active() {
        let mut m = meeting(&[1], 0, 60);
        m.enabled = false;
        assert!(!m.is_active(1, 30));
    }
}
