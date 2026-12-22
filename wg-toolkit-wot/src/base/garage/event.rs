//! The seasonal events the server runs, chosen with `--active-event`.
//!
//! The client learns of an event by the `eventsData` of its account's sync: a dict of
//! zlib-compressed pickles by data type, the actions' (`EVENT_CLIENT_DATA.ACTION`, 1)
//! giving a list of dicts. An action has an `id`, a string, its `startTime` and
//! `finishTime` in seconds since the epoch, and `steps`: its modifiers, each a `name`
//! and its `params`. The `EventState` modifier's `state` is the one the Holiday Ops
//! controller reads to tell whether its event is in progress.
//!
//! What hangar the client shows is the server's too: the notifications data
//! (`EVENT_CLIENT_DATA.NOTIFICATIONS`, 9) lists dicts of a `type` and a JSON `data`, and
//! a `cmd_change_hangar` one with the `hangar` space makes the client's hangar space
//! switch controller load it instead of the default one.

use std::time::{SystemTime, UNIX_EPOCH};
use std::io;

use clap::ValueEnum;

use wgtk::pickle::Value;

use super::account;


/// The type of the client's actions data, `EVENT_CLIENT_DATA.ACTION`.
const ACTIONS_DATA: i64 = 1;
/// The type of the revision of the client's actions data, `EVENT_CLIENT_DATA.ACTION_REV`.
const ACTIONS_REVISION_DATA: i64 = 2;
/// The type of the client's notifications data, `EVENT_CLIENT_DATA.NOTIFICATIONS`.
const NOTIFICATIONS_DATA: i64 = 9;
/// The type of the revision of the client's notifications data,
/// `EVENT_CLIENT_DATA.NOTIFICATIONS_REV`.
const NOTIFICATIONS_REVISION_DATA: i64 = 10;
/// The revision of the data given: it never changes while the server runs. Our choice.
const REVISION: i64 = 1;
/// The type of the notification changing the default hangar, the client's
/// `SERVER_CMD_CHANGE_HANGAR`.
const CHANGE_HANGAR_NOTIFICATION: &str = "cmd_change_hangar";
/// The space the Christmas event's hangar is, by default: the New Year hangar, which
/// the client ships. Our choice.
pub const CHRISTMAS_DEFAULT_HANGAR: &str = "h41_newyear_2027";
/// The value of the Christmas hangar setting that leaves the hangar as it is.
pub const KEEP_HANGAR: &str = "none";
/// The id of the Christmas event's action: the client treats action ids as strings, and
/// tests their prefixes. Our choice.
const CHRISTMAS_ACTION_ID: &str = "holiday_ops_christmas";
/// How long before now the Christmas event started, in seconds. Our choice.
const CHRISTMAS_STARTED_BEFORE: i64 = 24 * 60 * 60;
/// A day, in seconds.
const DAY: f64 = 24.0 * 60.0 * 60.0;
/// The window of Holiday Ops when it is not running, in seconds since the epoch: the
/// client needs a start and an end time to compute with, so it is long over. Our choice.
const INACTIVE_WINDOW: (i64, i64) = (946_684_800, 946_771_200);


/// An event the server may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ActiveEvent {
    /// The Christmas event, Holiday Ops: its hangar, atmosphere and decorations.
    Christmas,
}

/// How far an event is, as the client's `EVENT_STATE` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum EventState {
    /// It has not started: its start is ahead.
    #[value(name = "not_started")]
    NotStarted,
    /// It is running.
    #[value(name = "in_progress")]
    InProgress,
    /// It is paused.
    #[value(name = "suspended")]
    Suspended,
    /// It is over.
    #[value(name = "finished")]
    Finished,
}

impl EventState {

    /// The name the client gives this state.
    fn wire_name(self) -> &'static str {
        match self {
            Self::NotStarted => "not_started",
            Self::InProgress => "in_progress",
            Self::Suspended => "suspended",
            Self::Finished => "finished",
        }
    }

}

/// The Christmas event as the server runs it.
#[derive(Debug, Clone)]
struct ChristmasEvent {
    /// Its state.
    state: EventState,
    /// When it starts, in seconds since the epoch.
    start_time: i64,
    /// When it ends, in seconds since the epoch.
    finish_time: i64,
    /// The space its hangar is, if the event changes it.
    hangar: Option<String>,
}

/// The events running, given to every account.
#[derive(Debug, Clone, Default)]
pub struct Events {
    /// The Christmas event, if it runs.
    christmas: Option<ChristmasEvent>,
}

impl Events {

    /// The events of these names, the Christmas one in this state, ending this many days
    /// from now, and with this space for its hangar, or [`KEEP_HANGAR`].
    pub fn new(active: &[ActiveEvent], christmas_state: EventState, christmas_days: f64, christmas_hangar: &str) -> Self {

        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;

        let christmas = active.contains(&ActiveEvent::Christmas).then(|| ChristmasEvent {
            state: christmas_state,
            start_time: now - CHRISTMAS_STARTED_BEFORE,
            finish_time: now + (christmas_days * DAY) as i64,
            hangar: (christmas_hangar != KEEP_HANGAR).then(|| christmas_hangar.to_string()),
        });

        Self { christmas }

    }

    /// The start and end of the Holiday Ops window, in seconds since the epoch.
    pub fn holiday_ops_window(&self) -> (i64, i64) {
        match &self.christmas {
            Some(christmas) => (christmas.start_time, christmas.finish_time),
            None => INACTIVE_WINDOW,
        }
    }

    /// The start and end of the Holiday Ops Large Boxes' sale and opening, in seconds
    /// since the epoch, if the Christmas event is in progress, else they are not offered.
    pub fn lootbox_window(&self) -> Option<(i64, i64)> {
        self.christmas.as_ref()
            .filter(|christmas| christmas.state == EventState::InProgress)
            .map(|christmas| (christmas.start_time, christmas.finish_time))
    }

    /// The `eventsData` of an account's sync, see the module's documentation.
    pub fn data(&self) -> io::Result<Value> {

        let mut actions = Vec::new();
        if let Some(christmas) = &self.christmas {
            actions.push(wgtk::pickle!({
                "id": CHRISTMAS_ACTION_ID,
                "type": 0,
                "name": "Christmas",
                "priority": 0,
                "startTime": (christmas.start_time),
                "finishTime": (christmas.finish_time),
                "steps": [
                    {"name": "EventState", "params": {"state": (christmas.state.wire_name())}},
                ],
            }));
        }

        // A notification is a dict of its `type` and its `data`, a JSON text.
        let mut notifications = Vec::new();
        let hangar = self.christmas.as_ref().and_then(|christmas| christmas.hangar.as_ref());
        if let Some(hangar) = hangar {
            let data = format!("{{\"hangar\": \"spaces/{hangar}\"}}");
            notifications.push(wgtk::pickle!({
                "type": CHANGE_HANGAR_NOTIFICATION,
                "data": (data.as_str()),
            }));
        }

        let actions = account::compress(&Value::List(actions))?;
        let notifications = account::compress(&Value::List(notifications))?;

        Ok(wgtk::pickle!({
            ACTIONS_DATA: (Value::Bytes(actions)),
            ACTIONS_REVISION_DATA: REVISION,
            NOTIFICATIONS_DATA: (Value::Bytes(notifications)),
            NOTIFICATIONS_REVISION_DATA: REVISION,
        }))

    }

}
