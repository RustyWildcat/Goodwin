use goodwin_plugin::timer::{Poll, Status};
use jiff::{
    Timestamp,
    civil::{Date, Time},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};

const LIMIT: usize = 32;
const MISSED_AFTER: u64 = 5 * 60_000;
const RING_FOR: u64 = 60_000;
const REPEAT_SIGNAL_AFTER: u64 = 5_000;
const CHECK_CLOCK_AFTER: u64 = 30_000;
const SNOOZE_FOR: u64 = 10 * 60_000;

pub(super) type Rejection = &'static str;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Draft {
    time: String,
    name: Option<String>,
    time_zone: Option<String>,
    when: Option<String>,
    #[serde(default)]
    weekdays: Vec<i8>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Alarm {
    pub id: u64,
    time: String,
    name: Option<String>,
    time_zone: String,
    weekdays: Vec<i8>,
    date: Option<String>,
    next_at: Option<u64>,
    snoozed_until: Option<u64>,
    ring_until: Option<u64>,
}

impl Alarm {
    fn new(
        id: u64,
        mut draft: Draft,
        default_zone: Option<&str>,
        now: u64,
    ) -> Result<Self, Rejection> {
        let time_zone = draft
            .time_zone
            .as_deref()
            .map(str::trim)
            .or(default_zone)
            .ok_or("time_zone_required")?;
        let zone = zone(time_zone)?;
        draft.weekdays.sort_unstable();
        draft.weekdays.dedup();
        if draft.weekdays.iter().any(|day| !(1..=7).contains(day))
            || (!draft.weekdays.is_empty() && draft.when.is_some())
        {
            return Err("invalid_schedule");
        }
        let name = draft
            .name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        if name
            .as_ref()
            .is_some_and(|name| name.chars().count() > 64 || name.chars().any(char::is_control))
        {
            return Err("invalid_name");
        }
        let time = parse_time(&draft.time)?;
        let (next_at, date) = match draft.when.as_deref() {
            None | Some("next") => (next_after(time, &draft.weekdays, &zone, now)?, None),
            Some(when) => {
                let today = local_date(now, &zone)?;
                let date = match when {
                    "today" => today,
                    "tomorrow" => today.tomorrow().map_err(|_| "invalid_date")?,
                    value if value.len() == 10 => value.parse().map_err(|_| "invalid_date")?,
                    _ => return Err("invalid_date"),
                };
                let at = occurrence(date, time, &zone)?;
                if at <= now {
                    return Err("time_in_past");
                }
                (at, Some(date.to_string()))
            }
        };
        Ok(Self {
            id,
            name,
            time: draft.time,
            time_zone: zone.iana_name().unwrap_or(time_zone).to_owned(),
            weekdays: draft.weekdays,
            date,
            next_at: Some(next_at),
            snoozed_until: None,
            ring_until: None,
        })
    }

    fn next_after(&self, now: u64) -> Result<u64, Rejection> {
        next_after(
            parse_time(&self.time)?,
            &self.weekdays,
            &zone(&self.time_zone)?,
            now,
        )
    }

    fn enable(&mut self, now: u64) -> Result<(), Rejection> {
        if let Some(date) = &self.date {
            let date = date.parse().map_err(|_| "invalid_date")?;
            let at = occurrence(date, parse_time(&self.time)?, &zone(&self.time_zone)?)?;
            if at > now {
                self.next_at = Some(at);
                return Ok(());
            }
        }
        self.next_at = Some(self.next_after(now)?);
        self.date = None;
        Ok(())
    }

    fn enabled(&self) -> bool {
        self.next_at.is_some() || self.snoozed_until.is_some() || self.ringing()
    }

    pub(super) fn ringing(&self) -> bool {
        self.ring_until.is_some()
    }

    fn delay(&self, now: u64) -> Option<u64> {
        [self.next_at, self.snoozed_until, self.ring_until]
            .into_iter()
            .flatten()
            .min()
            .map(|at| at.saturating_sub(now).min(CHECK_CLOCK_AFTER))
    }

    fn advance(&mut self, now: u64) {
        if self
            .ring_until
            .is_some_and(|until| until <= now || until > now.saturating_add(RING_FOR))
        {
            self.ring_until = None;
        }
        let recent = now.saturating_sub(MISSED_AFTER);
        let mut due = self
            .snoozed_until
            .is_some_and(|at| (recent..=now).contains(&at));
        if self.snoozed_until.is_some_and(|at| at <= now) {
            self.snoozed_until = None;
        }
        if let Some(at) = self.next_at.filter(|&at| at <= now) {
            due |= at >= recent;
            self.next_at = if self.weekdays.is_empty() {
                self.date = None;
                None
            } else {
                // After a longer outage, recover a recent occurrence of the same alarm.
                if at < recent {
                    due |= self
                        .next_after(recent.saturating_sub(1))
                        .is_ok_and(|at| at <= now);
                }
                self.next_after(now).ok()
            };
        }
        if due {
            self.ring_until = Some(now.saturating_add(RING_FOR));
        }
    }
}

fn zone(name: &str) -> Result<TimeZone, Rejection> {
    if name.len() > 64 {
        return Err("invalid_time_zone");
    }
    TimeZone::get(name).map_err(|_| "invalid_time_zone")
}

fn parse_time(value: &str) -> Result<Time, Rejection> {
    match value.as_bytes() {
        [b'0'..=b'9', b'0'..=b'9', b':', b'0'..=b'9', b'0'..=b'9'] => {
            value.parse().map_err(|_| "invalid_time")
        }
        _ => Err("invalid_time"),
    }
}

fn local_date(now: u64, zone: &TimeZone) -> Result<Date, Rejection> {
    Ok(timestamp(now)?.to_zoned(zone.clone()).date())
}

fn timestamp(ms: u64) -> Result<Timestamp, Rejection> {
    i64::try_from(ms)
        .ok()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
        .ok_or("clock_unavailable")
}

fn occurrence(date: Date, time: Time, zone: &TimeZone) -> Result<u64, Rejection> {
    // Jiff uses the first occurrence in a fold and shifts forward across a gap.
    let zoned = date
        .to_datetime(time)
        .to_zoned(zone.clone())
        .map_err(|_| "invalid_date")?;
    u64::try_from(zoned.timestamp().as_millisecond()).map_err(|_| "time_in_past")
}

fn next_after(time: Time, weekdays: &[i8], zone: &TimeZone, now: u64) -> Result<u64, Rejection> {
    let mut date = local_date(now, zone)?;
    for _ in 0..8 {
        if weekdays.is_empty() || weekdays.contains(&date.weekday().to_monday_one_offset()) {
            let at = occurrence(date, time, zone)?;
            if at > now {
                return Ok(at);
            }
        }
        date = date.tomorrow().map_err(|_| "invalid_date")?;
    }
    Err("invalid_schedule")
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct State {
    pub alarms: Vec<Alarm>,
    pub time_zone: Option<String>,
    last_alarm_id: u64,
    last_signal_id: u64,
    signal: Option<Signal>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Signal {
    id: u64,
    at: u64,
}

impl State {
    pub fn local_date_time(&self, now: u64) -> Option<String> {
        let zone = zone(self.time_zone.as_deref()?).ok()?;
        Some(timestamp(now).ok()?.to_zoned(zone).datetime().to_string())
    }

    pub fn save_alarm(
        &mut self,
        id: Option<u64>,
        draft: Draft,
        now: u64,
    ) -> Result<&Alarm, Rejection> {
        if let Some(id) = id {
            let index = self.index(id)?;
            let mut alarm = Alarm::new(id, draft, Some(&self.alarms[index].time_zone), now)?;
            if !self.alarms[index].enabled() {
                alarm.next_at = None;
            }
            self.alarms[index] = alarm;
            return Ok(&self.alarms[index]);
        }
        if self.alarms.len() >= LIMIT {
            return Err("alarm_limit");
        }
        let id = self.last_alarm_id.checked_add(1).ok_or("alarm_limit")?;
        let alarm = Alarm::new(id, draft, self.time_zone.as_deref(), now)?;
        if self.time_zone.is_none() {
            self.time_zone = Some(alarm.time_zone.clone());
        }
        self.last_alarm_id = id;
        self.alarms.push(alarm);
        Ok(&self.alarms[self.alarms.len() - 1])
    }

    pub fn remove(&mut self, id: u64) -> Result<Alarm, Rejection> {
        let index = self.index(id)?;
        Ok(self.alarms.remove(index))
    }

    pub fn set_enabled(
        &mut self,
        id: u64,
        enabled: bool,
        now: Option<u64>,
    ) -> Result<&Alarm, Rejection> {
        let index = self.index(id)?;
        let alarm = &mut self.alarms[index];
        if enabled {
            if !alarm.enabled() {
                alarm.enable(now.ok_or("clock_unavailable")?)?;
            }
        } else {
            alarm.next_at = None;
            alarm.snoozed_until = None;
            alarm.ring_until = None;
        }
        Ok(alarm)
    }

    pub fn settle(
        &mut self,
        id: Option<u64>,
        snooze: bool,
        now: Option<u64>,
    ) -> Result<usize, Rejection> {
        let snoozed_until = if snooze {
            Some(now.ok_or("clock_unavailable")?.saturating_add(SNOOZE_FOR))
        } else {
            None
        };
        let mut count = 0;
        for alarm in &mut self.alarms {
            if id.is_none_or(|id| id == alarm.id) && alarm.ringing() {
                alarm.ring_until = None;
                alarm.snoozed_until = snoozed_until;
                count += 1;
            }
        }
        if count == 0 {
            Err("alarm_not_ringing")
        } else {
            Ok(count)
        }
    }

    fn index(&self, id: u64) -> Result<usize, Rejection> {
        self.alarms
            .iter()
            .position(|alarm| alarm.id == id)
            .ok_or("alarm_not_found")
    }

    pub fn advance(&mut self, now: u64) {
        for alarm in &mut self.alarms {
            alarm.advance(now);
        }
    }

    pub fn poll(&mut self, poll: Poll, now: Option<u64>) -> Status {
        let Some(now) = now else {
            return Status {
                alarm: None,
                wake_after_ms: Some(1_000),
            };
        };
        let ringing = self.alarms.iter().any(Alarm::ringing);
        if ringing {
            if self.signal.as_ref().is_none_or(|signal| {
                poll.played == Some(signal.id)
                    || signal.at > now.saturating_add(REPEAT_SIGNAL_AFTER)
            }) {
                let at = if self
                    .signal
                    .as_ref()
                    .is_some_and(|signal| poll.played == Some(signal.id))
                {
                    now.saturating_add(REPEAT_SIGNAL_AFTER)
                } else {
                    now
                };
                self.last_signal_id = self.last_signal_id.wrapping_add(1);
                self.signal = Some(Signal {
                    id: self.last_signal_id,
                    at,
                });
            }
        } else {
            self.signal = None;
        }
        let alarm = self
            .signal
            .as_ref()
            .filter(|signal| signal.at <= now)
            .map(|signal| signal.id);
        let wake_after_ms = self
            .alarms
            .iter()
            .filter_map(|alarm| alarm.delay(now))
            .chain(
                self.signal
                    .as_ref()
                    .map(|signal| signal.at.saturating_sub(now)),
            )
            .min();
        Status {
            alarm,
            wake_after_ms,
        }
    }
}
