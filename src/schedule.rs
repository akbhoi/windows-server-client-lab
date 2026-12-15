//! Jobs that the Lab Manager service runs on its own: for now the monthly Windows updates.
//!
//! The schedule is saved in `%ProgramData%\LabManager\schedules.json` (the app writes it, the
//! service reads it). What the service has already done is kept apart in
//! `schedule-state.json`, so saving a schedule never makes a job run twice or not at all.

use crate::config::{self, app_data_dir};
use crate::validate;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How late a job may still start after its time, for example when the server was switched
/// off at that moment. Later than this it waits for the next month.
pub const GRACE_HOURS: i64 = 3;

/// Minutes between switching the PCs on and starting the updates.
pub const WAKE_WAIT_MINUTES: i64 = 5;

/// Minutes between the first and the second round of updates.
pub const SECOND_ROUND_MINUTES: i64 = 90;

/// Which day of the month a monthly job runs.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "Kind", rename_all = "PascalCase")]
pub enum MonthDay {
    /// The first … fourth (1–4) or the last (5) given weekday, e.g. "the second Tuesday".
    #[serde(rename_all = "PascalCase")]
    Weekday {
        week: u8,
        /// 0 = Monday … 6 = Sunday.
        weekday: u8,
    },
    /// A fixed date, 1–28 (every month has these days).
    #[serde(rename_all = "PascalCase")]
    Date { day: u8 },
}

impl MonthDay {
    pub fn is_valid(self) -> bool {
        match self {
            MonthDay::Weekday { week, weekday } => (1..=5).contains(&week) && weekday <= 6,
            MonthDay::Date { day } => (1..=28).contains(&day),
        }
    }

    /// The day this rule picks in the given month.
    pub fn date_in(self, year: i32, month: u32) -> Option<NaiveDate> {
        match self {
            MonthDay::Date { day } => NaiveDate::from_ymd_opt(year, month, u32::from(day)),
            MonthDay::Weekday { week, weekday } => {
                let wanted = weekday_of(weekday)?;
                if week >= 5 {
                    let (next_year, next_month) = next_month(year, month);
                    let mut day = NaiveDate::from_ymd_opt(next_year, next_month, 1)?.pred_opt()?;
                    while day.weekday() != wanted {
                        day = day.pred_opt()?;
                    }
                    Some(day)
                } else {
                    NaiveDate::from_weekday_of_month_opt(year, month, wanted, week)
                }
            }
        }
    }

    /// "the second Tuesday", "day 15".
    pub fn describe(self) -> String {
        match self {
            MonthDay::Date { day } => format!("day {day}"),
            MonthDay::Weekday { week, weekday } => format!(
                "the {} {}",
                WEEK_NAMES
                    .get(usize::from(week.clamp(1, 5)) - 1)
                    .copied()
                    .unwrap_or("first"),
                WEEKDAY_NAMES
                    .get(usize::from(weekday))
                    .copied()
                    .unwrap_or("Monday")
            ),
        }
    }
}

pub const WEEK_NAMES: [&str; 5] = ["first", "second", "third", "fourth", "last"];
pub const WEEKDAY_NAMES: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

fn weekday_of(index: u8) -> Option<Weekday> {
    Weekday::try_from(index).ok()
}

fn next_month(year: i32, month: u32) -> (i32, u32) {
    if month >= 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    }
}

/// The monthly Windows updates (`Start-LabWindowsUpdate.ps1`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "PascalCase", default)]
pub struct UpdateSchedule {
    pub enabled: bool,
    pub day: MonthDay,
    /// `HH:MM`, server time.
    pub time: String,
    /// The PCs to update; empty means all lab PCs.
    pub computers: Vec<String>,
    /// `At`, `Now` or `Never` (as `Start-LabWindowsUpdate.ps1 -Restart`).
    pub restart: String,
    /// `HH:MM`, used when `restart` is `At`.
    pub restart_at: String,
    /// Switch the PCs on (Wake-on-LAN) a few minutes before.
    pub wake_first: bool,
    /// Start the updates again 90 minutes later: some updates appear only after others.
    pub second_round: bool,
    /// Update the server too.
    pub include_server: bool,
}

impl Default for UpdateSchedule {
    fn default() -> Self {
        UpdateSchedule {
            enabled: false,
            // Microsoft's monthly updates come out on the second Tuesday (evening in Europe and
            // Asia). The third Tuesday is always a week later, which also leaves time for a
            // broken update to be withdrawn.
            day: MonthDay::Weekday {
                week: 3,
                weekday: 1,
            },
            time: "15:00".into(),
            computers: Vec::new(),
            restart: "At".into(),
            restart_at: "16:00".into(),
            wake_first: true,
            second_round: true,
            include_server: false,
        }
    }
}

impl UpdateSchedule {
    pub fn start_time(&self) -> Option<NaiveTime> {
        clock_time(&self.time)
    }

    /// Why the schedule cannot be saved, if it cannot.
    pub fn problem(&self) -> Option<&'static str> {
        if !self.day.is_valid() {
            return Some("Choose the day of the month again.");
        }
        if self.start_time().is_none() {
            return Some("Write the start time like 15:00.");
        }
        match self.restart.as_str() {
            "At" if clock_time(&self.restart_at).is_none() => {
                Some("Write the restart time like 16:00.")
            }
            "At" | "Now" | "Never" => None,
            _ => Some("Choose when the PCs restart again."),
        }
    }

    /// The first start strictly after `after`.
    pub fn next_after(&self, after: NaiveDateTime) -> Option<NaiveDateTime> {
        if !self.day.is_valid() {
            return None;
        }
        let time = self.start_time()?;
        let (mut year, mut month) = (after.year(), after.month());
        // The rule picks a day in every month, so two months always hold the next start.
        for _ in 0..3 {
            if let Some(date) = self.day.date_in(year, month) {
                let at = date.and_time(time);
                if at > after {
                    return Some(at);
                }
            }
            (year, month) = next_month(year, month);
        }
        None
    }

    /// The arguments of `Start-LabWindowsUpdate.ps1`, PowerShell-quoted.
    pub fn script_args(&self, all_pcs: &[String], server: &str) -> String {
        let mut names: Vec<String> = if self.computers.is_empty() {
            all_pcs.to_vec()
        } else {
            self.computers.clone()
        };
        if self.include_server && !names.iter().any(|n| n.eq_ignore_ascii_case(server)) {
            names.push(server.to_string());
        }
        let list = names
            .iter()
            .map(|n| crate::runner::ps_quote(n))
            .collect::<Vec<_>>()
            .join(",");
        let restart = match self.restart.as_str() {
            "At" => format!("-Restart At -RestartAt {}", self.restart_at.trim()),
            "Now" => "-Restart Now".into(),
            _ => "-Restart Never".into(),
        };
        format!("-ComputerName {list} {restart}")
    }

    /// The PCs to switch on first (never the server).
    pub fn wake_list(&self, all_pcs: &[String]) -> Vec<String> {
        if self.computers.is_empty() {
            all_pcs.to_vec()
        } else {
            self.computers.clone()
        }
    }
}

fn clock_time(text: &str) -> Option<NaiveTime> {
    let text = text.trim();
    if !validate::is_clock_time(text) {
        return None;
    }
    NaiveTime::parse_from_str(text, "%H:%M").ok()
}

/// Everything the service runs on its own.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Schedules {
    pub updates: UpdateSchedule,
}

pub fn schedules_path() -> PathBuf {
    app_data_dir().join("schedules.json")
}

pub fn state_path() -> PathBuf {
    app_data_dir().join("schedule-state.json")
}

impl Schedules {
    /// The saved schedules, or the defaults (nothing switched on) if none were saved yet.
    pub fn load() -> Result<Self, String> {
        let path = schedules_path();
        if path.exists() {
            config::load_json(&path)
        } else {
            Ok(Self::default())
        }
    }

    pub fn save(&self) -> Result<(), String> {
        config::save_json(&schedules_path(), self)
    }
}

/// What the service has done, by job.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct ScheduleState {
    /// The start time of the last update run that was handled (run, or skipped as missed).
    /// `None` until the service first sees the schedule: then it counts from that moment,
    /// so switching a schedule on never starts a run that was due before.
    pub updates_handled: Option<NaiveDateTime>,
}

impl ScheduleState {
    pub fn load() -> Result<Self, String> {
        let path = state_path();
        if path.exists() {
            config::load_json(&path)
        } else {
            Ok(Self::default())
        }
    }

    pub fn save(&self) -> Result<(), String> {
        config::save_json(&state_path(), self)
    }
}

/// What a job should do at `now`.
#[derive(Debug, PartialEq, Eq)]
pub enum Due {
    /// Nothing to do; the next start (if any).
    Wait(Option<NaiveDateTime>),
    /// Start the run that was due at this time.
    Run(NaiveDateTime),
    /// The run due at this time was missed by more than [`GRACE_HOURS`]: note it and skip it.
    Missed(NaiveDateTime),
}

/// Decides what the update job does at `now`, given the last handled start.
pub fn updates_due(schedule: &UpdateSchedule, handled: NaiveDateTime, now: NaiveDateTime) -> Due {
    if !schedule.enabled || schedule.problem().is_some() {
        return Due::Wait(None);
    }
    match schedule.next_after(handled) {
        Some(at) if at <= now => {
            if now - at > Duration::hours(GRACE_HOURS) {
                Due::Missed(at)
            } else {
                Due::Run(at)
            }
        }
        next => Due::Wait(next),
    }
}

/// "Wednesday 14 January 2027 at 15:00".
pub fn describe_time(at: NaiveDateTime) -> String {
    at.format("%A %-d %B %Y at %H:%M").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    #[test]
    fn picks_the_nth_and_the_last_weekday() {
        let second_tuesday = MonthDay::Weekday {
            week: 2,
            weekday: 1,
        };
        assert_eq!(
            second_tuesday.date_in(2027, 1),
            NaiveDate::from_ymd_opt(2027, 1, 12)
        );
        let last_friday = MonthDay::Weekday {
            week: 5,
            weekday: 4,
        };
        assert_eq!(
            last_friday.date_in(2027, 1),
            NaiveDate::from_ymd_opt(2027, 1, 29)
        );
        assert_eq!(
            last_friday.date_in(2026, 12),
            NaiveDate::from_ymd_opt(2026, 12, 25)
        );
        assert_eq!(
            MonthDay::Date { day: 28 }.date_in(2027, 2),
            NaiveDate::from_ymd_opt(2027, 2, 28)
        );
        assert!(!MonthDay::Date { day: 31 }.is_valid());
        assert!(!MonthDay::Weekday {
            week: 6,
            weekday: 0
        }
        .is_valid());
        assert_eq!(second_tuesday.describe(), "the second Tuesday");
        assert_eq!(last_friday.describe(), "the last Friday");
    }

    #[test]
    fn next_start_rolls_over_months_and_years() {
        let schedule = UpdateSchedule {
            enabled: true,
            day: MonthDay::Weekday {
                week: 2,
                weekday: 2,
            },
            time: "15:00".into(),
            ..UpdateSchedule::default()
        };
        // Second Wednesday of December 2026 is the 9th.
        assert_eq!(
            schedule.next_after(at(2026, 12, 1, 0, 0)),
            Some(at(2026, 12, 9, 15, 0))
        );
        assert_eq!(
            schedule.next_after(at(2026, 12, 9, 15, 0)),
            Some(at(2027, 1, 13, 15, 0))
        );
        assert_eq!(
            schedule.next_after(at(2026, 12, 9, 14, 59)),
            Some(at(2026, 12, 9, 15, 0))
        );
    }

    #[test]
    fn runs_once_skips_missed_runs_and_waits_when_off() {
        let mut schedule = UpdateSchedule {
            enabled: true,
            day: MonthDay::Date { day: 10 },
            time: "15:00".into(),
            ..UpdateSchedule::default()
        };
        let handled = at(2026, 12, 1, 9, 0);
        assert_eq!(
            updates_due(&schedule, handled, at(2026, 12, 10, 14, 0)),
            Due::Wait(Some(at(2026, 12, 10, 15, 0)))
        );
        assert_eq!(
            updates_due(&schedule, handled, at(2026, 12, 10, 15, 0)),
            Due::Run(at(2026, 12, 10, 15, 0))
        );
        assert_eq!(
            updates_due(&schedule, handled, at(2026, 12, 10, 17, 30)),
            Due::Run(at(2026, 12, 10, 15, 0))
        );
        assert_eq!(
            updates_due(&schedule, handled, at(2026, 12, 10, 18, 1)),
            Due::Missed(at(2026, 12, 10, 15, 0))
        );
        // Once handled, the same start is not due again.
        assert_eq!(
            updates_due(&schedule, at(2026, 12, 10, 15, 0), at(2026, 12, 10, 15, 5)),
            Due::Wait(Some(at(2027, 1, 10, 15, 0)))
        );
        schedule.enabled = false;
        assert_eq!(
            updates_due(&schedule, handled, at(2026, 12, 10, 15, 0)),
            Due::Wait(None)
        );
        schedule.enabled = true;
        schedule.time = "3pm".into();
        assert_eq!(
            updates_due(&schedule, handled, at(2026, 12, 10, 15, 0)),
            Due::Wait(None)
        );
    }

    #[test]
    fn script_arguments_name_the_pcs_and_the_restart() {
        let all = vec!["LAB-01".to_string(), "LAB-02".to_string()];
        let mut schedule = UpdateSchedule::default();
        assert_eq!(
            schedule.script_args(&all, "SERVER01"),
            "-ComputerName 'LAB-01','LAB-02' -Restart At -RestartAt 16:00"
        );
        schedule.computers = vec!["LAB-02".into()];
        schedule.include_server = true;
        schedule.restart = "Never".into();
        assert_eq!(
            schedule.script_args(&all, "SERVER01"),
            "-ComputerName 'LAB-02','SERVER01' -Restart Never"
        );
        assert_eq!(schedule.wake_list(&all), vec!["LAB-02".to_string()]);
    }

    #[test]
    fn json_keys_are_pascal_case() {
        let json = serde_json::to_value(Schedules::default()).unwrap();
        let updates = &json["Updates"];
        for key in [
            "Enabled",
            "Day",
            "Time",
            "Computers",
            "Restart",
            "RestartAt",
            "WakeFirst",
            "SecondRound",
            "IncludeServer",
        ] {
            assert!(updates.get(key).is_some(), "{key}");
        }
        assert_eq!(updates["Day"]["Kind"], "Weekday");
        assert_eq!(updates["Day"]["Week"], 3);
        let date: MonthDay = serde_json::from_str(r#"{"Kind":"Date","Day":15}"#).unwrap();
        assert_eq!(date, MonthDay::Date { day: 15 });
        // A file from an older version without some keys still loads.
        let old: Schedules = serde_json::from_str(r#"{"Updates":{"Enabled":true}}"#).unwrap();
        assert!(old.updates.enabled);
        assert_eq!(old.updates.time, "15:00");
        let state = serde_json::to_value(ScheduleState::default()).unwrap();
        assert!(state.get("UpdatesHandled").is_some());
    }
}
