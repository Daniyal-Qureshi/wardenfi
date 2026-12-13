//! Meeting mode: block devices during scheduled (or ad-hoc) meetings and lift
//! the blocks when the meeting ends.

use crate::app_state::{AppState, MeetingKey, MeetingRun};
use chrono::{DateTime, Datelike, Local, Timelike};
use router_core::schedule::{self, Meeting, MeetingMode};
use router_core::session::Session;
use router_core::Device;

/// The meeting used by "Start meeting now": everyone except trusted devices.
pub fn ad_hoc() -> Meeting {
    Meeting {
        id: 0,
        name: "Meeting".into(),
        enabled: true,
        days: vec![],
        start_min: 0,
        end_min: 0,
        mode: MeetingMode::EveryoneExcept,
        devices: vec![],
    }
}

/// Start, continue or end meeting mode for this poll. Returns true when it
/// blocked someone new, so the caller can show the "Allow" panel.
pub async fn step(
    state: &AppState,
    session: &Session,
    devices: &[Device],
    now: DateTime<Local>,
) -> bool {
    let weekday = now.weekday().num_days_from_sunday() as u8;
    let minute = (now.hour() * 60 + now.minute()) as u16;
    let meetings = state.meetings.lock().await.clone();
    let trusted = state.engine.lock().await.whitelist.clone();
    let this_ip = state.this_ip.lock().await.clone();
    let mut control = state.meeting.lock().await;

    if control.now_until.is_some_and(|until| now >= until) {
        control.now_until = None;
    }
    let scheduled = schedule::active(&meetings, weekday, minute);
    if control.suppressed.is_some() && scheduled.map(|m| m.id) != control.suppressed {
        control.suppressed = None;
    }
    let current = match control.now_until {
        Some(until) => Some((
            MeetingKey::AdHoc,
            ad_hoc(),
            until.format("%H:%M").to_string(),
        )),
        None => scheduled
            .filter(|m| Some(m.id) != control.suppressed)
            .map(|m| {
                (
                    MeetingKey::Scheduled(m.id),
                    m.clone(),
                    schedule::fmt_min(m.end_min),
                )
            }),
    };
    let current_key = current.as_ref().map(|c| c.0);

    // The meeting that was running has ended (or another one replaced it).
    if control.run.key.is_some() && control.run.key != current_key {
        let mut ended = std::mem::take(&mut control.run);
        let refused = unblock_all(
            state,
            session,
            &mut ended.blocked,
            &format!("\"{}\" ended", ended.name),
        )
        .await;
        if !refused.is_empty() {
            // Keep the ones the router refused so the next poll tries again.
            control.run = MeetingRun {
                blocked: refused,
                ..ended
            };
            return false;
        }
        state.push_log("", "meeting ended", &ended.name, true).await;
    }

    let Some((key, meeting, until)) = current else {
        return false;
    };
    if control.run.key != Some(key) {
        control.run = MeetingRun {
            key: Some(key),
            name: meeting.name.clone(),
            until,
            ..Default::default()
        };
        state
            .push_log(
                "",
                "meeting started",
                &format!("{} until {}", control.run.name, control.run.until),
                true,
            )
            .await;
    }

    let mut newly_blocked = false;
    for d in devices {
        let is_me = this_ip.is_some() && d.ip == this_ip;
        let skip = !d.online
            || d.blocked
            || is_me
            || trusted.contains(&d.mac)
            || control.run.allowed.contains(&d.mac)
            || control.run.blocked.contains(&d.mac)
            || !meeting.targets(&d.mac);
        if skip {
            continue;
        }
        let r = session.set_blocked(&d.mac, true).await;
        let reason = match &r {
            Ok(()) => format!("meeting \"{}\"", meeting.name),
            Err(e) => format!("meeting \"{}\" (failed: {e})", meeting.name),
        };
        state
            .push_log(&d.mac, "meeting block", &reason, r.is_ok())
            .await;
        if r.is_ok() {
            control.run.blocked.push(d.mac.clone());
            newly_blocked = true;
        }
    }
    newly_blocked
}

/// Unblock every MAC in `macs`; returns the ones the router refused.
pub async fn unblock_all(
    state: &AppState,
    session: &Session,
    macs: &mut Vec<String>,
    reason: &str,
) -> Vec<String> {
    let mut refused = Vec::new();
    for mac in macs.drain(..) {
        let r = session.set_blocked(&mac, false).await;
        state
            .push_log(&mac, "meeting unblock", reason, r.is_ok())
            .await;
        if r.is_err() {
            refused.push(mac);
        }
    }
    refused
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{self, PHONE, TV};
    use chrono::Duration;

    #[tokio::test]
    async fn ad_hoc_meeting_blocks_then_unblocks() {
        let (state, router) = testutil::logged_in().await;
        let now = Local::now();
        state.meeting.lock().await.now_until = Some(now + Duration::minutes(30));

        let guard = state.session.read().await;
        let session = guard.as_ref().unwrap();
        let devices = session.devices().await.unwrap();
        assert!(step(&state, session, &devices, now).await);
        assert!(router.is_blocked(PHONE) && router.is_blocked(TV));

        // 31 minutes later the meeting is over and everyone is unblocked.
        let devices = session.devices().await.unwrap();
        assert!(!step(&state, session, &devices, now + Duration::minutes(31)).await);
        assert!(!router.is_blocked(PHONE) && !router.is_blocked(TV));
        assert!(state.meeting.lock().await.run.key.is_none());
    }

    #[tokio::test]
    async fn trusted_devices_and_this_computer_are_never_blocked() {
        let (state, router) = testutil::logged_in().await;
        state.engine.lock().await.whitelist.insert(TV.into());
        *state.this_ip.lock().await = Some("192.168.100.10".into()); // the phone's IP
        let now = Local::now();
        state.meeting.lock().await.now_until = Some(now + Duration::minutes(30));

        let guard = state.session.read().await;
        let session = guard.as_ref().unwrap();
        let devices = session.devices().await.unwrap();
        assert!(!step(&state, session, &devices, now).await);
        assert!(!router.is_blocked(PHONE) && !router.is_blocked(TV));
    }

    #[tokio::test]
    async fn allowed_device_is_not_blocked_again() {
        let (state, router) = testutil::logged_in().await;
        let now = Local::now();
        state.meeting.lock().await.now_until = Some(now + Duration::minutes(30));
        let guard = state.session.read().await;
        let session = guard.as_ref().unwrap();
        step(&state, session, &session.devices().await.unwrap(), now).await;

        // The user presses "Allow" for the phone.
        session.set_blocked(PHONE, false).await.unwrap();
        {
            let mut control = state.meeting.lock().await;
            control.run.blocked.retain(|m| m != PHONE);
            control.run.allowed.insert(PHONE.into());
        }
        step(
            &state,
            session,
            &session.devices().await.unwrap(),
            now + Duration::minutes(1),
        )
        .await;
        assert!(!router.is_blocked(PHONE));
        assert!(router.is_blocked(TV));
    }

    #[tokio::test]
    async fn manually_blocked_device_stays_blocked_after_meeting() {
        let (state, router) = testutil::logged_in().await;
        let guard = state.session.read().await;
        let session = guard.as_ref().unwrap();
        session.set_blocked(TV, true).await.unwrap(); // blocked by hand before the meeting
        let now = Local::now();
        state.meeting.lock().await.now_until = Some(now + Duration::minutes(30));
        step(&state, session, &session.devices().await.unwrap(), now).await;
        step(
            &state,
            session,
            &session.devices().await.unwrap(),
            now + Duration::minutes(31),
        )
        .await;
        assert!(router.is_blocked(TV));
        assert!(!router.is_blocked(PHONE));
    }
}
