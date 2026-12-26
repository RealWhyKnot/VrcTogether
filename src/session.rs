use crate::{
    config::{Friend, Settings, sanitize_text},
    links::{Launch, UserId},
    osc::Discovery,
};
use std::{
    collections::{BTreeSet, VecDeque},
    time::Duration,
};
use uuid::Uuid;

const MAX_ROOM_PLAYERS: usize = 256;

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Home,
    Open(Launch),
    Invite,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Room {
    pub link: Launch,
    pub name: String,
    pub solo_home: bool,
}

#[derive(Default)]
pub struct Session {
    pub room: Option<Room>,
    pub auto_invite: bool,
    pub players: BTreeSet<UserId>,
    pub room_generation: u64,
    pub local_user: Option<UserId>,
    pub osc: Discovery,
    verified: bool,
    next_name: Option<String>,
    going_home: Option<Duration>,
    last_home: Option<Duration>,
    last_open: Option<Duration>,
    recent: VecDeque<Uuid>,
}

fn ready(last: Option<Duration>, now: Duration, seconds: u64) -> bool {
    last.is_none_or(|time| now.saturating_sub(time) >= Duration::from_secs(seconds))
}

fn valid_date(date: &[u8]) -> bool {
    date.len() == 10
        && date[4] == b'.'
        && date[7] == b'.'
        && [0, 1, 2, 3, 5, 6, 8, 9]
            .into_iter()
            .all(|i| date[i].is_ascii_digit())
}

fn valid_time(time: &[u8]) -> bool {
    time.len() == 8
        && time[2] == b':'
        && time[5] == b':'
        && [0, 1, 3, 4, 6, 7]
            .into_iter()
            .all(|i| time[i].is_ascii_digit())
}

fn payload(line: &str) -> Option<&str> {
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    let (stamp, rest) = line.split_once(" - ")?;
    let mut fields = stamp.split_whitespace();
    let date = fields.next()?;
    let time = fields.next()?;
    if !valid_date(date.as_bytes())
        || !valid_time(time.as_bytes())
        || !matches!(fields.next(), Some("Debug" | "Log" | "Info"))
        || fields.next().is_some()
    {
        return None;
    }
    Some(rest.trim_start())
}

fn notification(line: &str) -> Option<(UserId, UserId, Uuid, Launch)> {
    let body = line.strip_prefix("Received Notification: <Notification from username:")?;
    let (header, details) = body.split_once(", details: ")?;
    let (_, sender) = header.rsplit_once(", sender user id:")?;
    let (sender, destination) = sender.split_once(" to ")?;
    let (receiver, fields) = destination.split_once(" of type: invite, id: ")?;
    if !sender.trim().starts_with("usr_") || !receiver.trim().starts_with("usr_") {
        return None;
    }
    let receiver = UserId::parse(receiver).ok()?;
    let id = fields.split_once(',')?.0.strip_prefix("not_")?;
    if id.len() != 36 {
        return None;
    }
    let (details, tail) = details.strip_prefix('{')?.split_once('}')?;
    let tail = tail.strip_prefix('}').unwrap_or(tail);
    if !tail.starts_with(", type:invite,") {
        return None;
    }
    let mut fields = details
        .trim_start_matches('{')
        .split(',')
        .filter_map(|field| field.trim().strip_prefix("worldId="));
    let world = fields.next()?.trim();
    if fields.next().is_some() {
        return None;
    }
    Some((
        UserId::parse(sender).ok()?,
        receiver,
        Uuid::try_parse(id).ok()?,
        Launch::from_location(world)?,
    ))
}

impl Session {
    pub fn verified_user(&self) -> Option<&UserId> {
        self.local_user.as_ref().filter(|_| self.verified)
    }

    pub fn reset_log(&mut self) {
        self.reset_room();
        self.osc = Discovery::default();
        self.verified = false;
    }

    fn authenticate(&mut self, user: &str) {
        let id = user
            .trim_end()
            .strip_suffix(')')
            .and_then(|s| s.rsplit_once(" ("))
            .map(|(_, id)| id)
            .filter(|s| s.starts_with("usr_") && s.len() == 40)
            .and_then(|id| UserId::parse(id).ok());
        self.verified = id.is_some();
        self.local_user = id;
    }

    pub fn reset_room(&mut self) {
        self.room = None;
        self.next_name = None;
        self.players.clear();
        self.going_home = None;
        self.room_generation = self.room_generation.wrapping_add(1);
    }

    pub fn cancel_home(&mut self) {
        self.going_home = None;
    }

    pub fn is_present(&self, id: &UserId) -> bool {
        self.players.contains(id)
    }

    pub fn present_friends<'cfg>(
        &'cfg self,
        cfg: &'cfg Settings,
    ) -> impl Iterator<Item = &'cfg Friend> {
        cfg.active_friends()
            .filter(|f| self.players.contains(&f.id))
    }

    pub fn has_uninvited_party(&self, cfg: &Settings, local: Option<&UserId>) -> bool {
        cfg.active_friends()
            .filter(|f| local.is_none_or(|me| me != &f.id))
            .any(|f| !self.players.contains(&f.id))
    }

    pub fn line(
        &mut self,
        line: &str,
        cfg: &Settings,
        now: Duration,
        historical: bool,
    ) -> Option<Action> {
        if line.len() > 65_536 {
            return None;
        }
        let line = payload(line)?;
        if let Some(body) = line.strip_prefix("[Behaviour] ") {
            self.behaviour(body, cfg, now, historical)
        } else if let Some(service) = line.strip_prefix("Advertising Service VRChat-Client-") {
            self.osc.advertise(service);
            None
        } else if let Some(user) = line.strip_prefix("User Authenticated: ") {
            self.authenticate(user);
            None
        } else if let Some((component, event)) = line
            .strip_prefix("[Authentication - ")
            .and_then(|s| s.split_once("] "))
            && !component.is_empty()
            && component.len() <= 256
            && !component.contains(']')
        {
            if let Some(user) = event
                .strip_prefix("Preforming post login checks for ")
                .or_else(|| event.strip_prefix("Performing post login checks for "))
            {
                self.authenticate(user);
            } else if [
                "Logging out",
                "Logged out",
                "Logout",
                "Signing out",
                "Signed out",
            ]
            .iter()
            .any(|s| event.starts_with(s))
            {
                self.local_user = None;
                self.verified = false;
            }
            None
        } else {
            let (sender, receiver, id, link) = notification(line)?;
            if self.local_user.as_ref().is_some_and(|me| *me != receiver) {
                return None;
            }
            if !cfg.is_active_friend(&sender) || self.recent.contains(&id) {
                return None;
            }
            if self.recent.len() == 256 {
                self.recent.pop_front();
            }
            self.recent.push_back(id);
            if historical
                || !cfg.open_invites
                || self.in_room(&link)
                || !ready(self.last_open, now, 3)
            {
                return None;
            }
            self.last_open = Some(now);
            Some(Action::Open(link))
        }
    }

    pub fn in_room(&self, link: &Launch) -> bool {
        self.room
            .as_ref()
            .is_some_and(|room| room.link.same_room(link.location()))
    }

    fn behaviour(
        &mut self,
        body: &str,
        cfg: &Settings,
        now: Duration,
        historical: bool,
    ) -> Option<Action> {
        if self
            .going_home
            .is_some_and(|at| now.saturating_sub(at) > Duration::from_secs(120))
        {
            self.going_home = None;
        }
        if body.starts_with("Going to Home Location:")
            || body.starts_with("Going to current users Home world")
        {
            self.going_home = Some(now);
        } else if let Some(destination) = body.strip_prefix("Destination requested:") {
            if destination.contains(':') {
                self.going_home = None;
            }
        } else if let Some(name) = body.strip_prefix("Entering Room:") {
            self.next_name = Some(sanitize_text(name, 200));
        } else if let Some(location) = body.strip_prefix("Joining wrld_") {
            let link = Launch::from_location(&format!("wrld_{}", location.trim()))?;
            let name = self.next_name.take().filter(|s| !s.is_empty());
            if cfg.home_enabled
                && cfg
                    .home
                    .as_ref()
                    .is_some_and(|h| h.link.same_room(link.location()))
            {
                self.going_home = None;
            }
            if self.in_room(&link) {
                if let (Some(r), Some(n)) = (&mut self.room, name) {
                    r.name = n;
                }
                return None;
            }
            let solo_home = self.going_home.is_some();
            self.room_generation = self.room_generation.wrapping_add(1);
            self.room = Some(Room {
                name: name.unwrap_or_else(|| format!("Instance #{}", link.instance())),
                link,
                solo_home,
            });
            self.players.clear();
            if !historical && !solo_home && self.auto_invite && cfg.has_active_friends() {
                return Some(Action::Invite);
            }
        } else if body.starts_with("OnLeftRoom") {
            self.room_generation = self.room_generation.wrapping_add(1);
            self.room = None;
            self.next_name = None;
            self.players.clear();
        } else if body.starts_with("Finished entering world.") {
            if self.going_home.take().is_some()
                && !historical
                && cfg.home_enabled
                && cfg.redirect_home
                && cfg.home.is_some()
                && ready(self.last_home, now, 5)
            {
                self.last_home = Some(now);
                return Some(Action::Home);
            }
        } else if self.room.is_some()
            && (body.starts_with("OnPlayerJoined ") || body.starts_with("OnPlayerLeft "))
        {
            let (_, id) = body.trim_end().strip_suffix(')')?.rsplit_once(" (")?;
            if let Ok(uid) = UserId::parse(id) {
                if body.starts_with("OnPlayerJoined ") {
                    if self.players.len() < MAX_ROOM_PLAYERS {
                        self.players.insert(uid);
                    }
                } else {
                    self.players.remove(&uid);
                }
            }
        }
        None
    }
}
