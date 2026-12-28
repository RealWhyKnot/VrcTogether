use super::job::Job;
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};
use tokio::time::Instant;
use uuid::Uuid;
use vrctogether::{
    api::{Api, Failure, FriendSnapshot, InstanceInfo, Pipeline, PipelineEvent, Presence},
    links::{Launch, UserId},
    session::Room,
};

const MAX_RECENT_ROOMS: usize = 3;
const MAX_SEEN_NOTIFS: usize = 64;
const ROOM_INFO_DEBOUNCE: Duration = Duration::from_secs(1);
const ROOM_INFO_REFRESH: Duration = Duration::from_secs(60);
const ASK_COOLDOWN: Duration = Duration::from_secs(30);
const AUTO_REQUEST_COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LivePresence {
    pub presence: Presence,
    pub location: Option<Launch>,
    pub traveling: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentRoom {
    pub link: Launch,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueNotice {
    pub link: Launch,
    pub world: String,
}

struct CachedRoom {
    link: Launch,
    info: InstanceInfo,
    fetched: Instant,
}

#[derive(Default)]
pub struct Pulse {
    pub pipeline: Option<Pipeline>,
    pipeline_account: Option<UserId>,
    pub connected: bool,
    pub presence: HashMap<UserId, LivePresence>,
    pub recent_rooms: VecDeque<RecentRoom>,
    pub queue_ready: Option<QueueNotice>,
    room_cache: Option<CachedRoom>,
    room_due: Option<(Launch, Instant)>,
    pub room_job: Job<Result<(Launch, InstanceInfo), Failure>>,
    pub request_job: Job<Result<(UserId, String), Failure>>,
    asked_at: HashMap<UserId, Instant>,
    auto_seen: VecDeque<Uuid>,
    auto_at: HashMap<UserId, Instant>,
    pub seeded: bool,
}

impl Pulse {
    pub fn sync_connection(
        &mut self,
        enabled: bool,
        account: Option<&(Api, vrctogether::api::Account)>,
    ) {
        if !enabled {
            self.disconnect();
            return;
        }
        let Some((api, user)) = account else {
            self.disconnect();
            return;
        };
        if self.pipeline.is_some() && self.pipeline_account.as_ref() == Some(&user.id) {
            return;
        }
        self.disconnect();
        self.pipeline = Pipeline::start(api);
        if self.pipeline.is_some() {
            self.pipeline_account = Some(user.id.clone());
        }
    }

    pub fn disconnect(&mut self) {
        self.pipeline = None;
        self.pipeline_account = None;
        self.connected = false;
        self.seeded = false;
        self.presence.clear();
        self.queue_ready = None;
        self.room_job.cancel();
        self.room_cache = None;
        self.room_due = None;
        self.request_job.cancel();
        self.asked_at.clear();
        self.auto_seen.clear();
        self.auto_at.clear();
    }

    pub fn seed_from_snapshots(&mut self, snapshots: &[FriendSnapshot]) {
        self.seeded = true;
        for snap in snapshots {
            self.presence.insert(
                snap.contact.id.clone(),
                LivePresence {
                    presence: snap.contact.presence,
                    location: snap.location.clone(),
                    traveling: snap.traveling,
                },
            );
        }
    }

    pub fn apply_presence(
        &mut self,
        id: UserId,
        presence: Presence,
        location: Option<Launch>,
        traveling: bool,
    ) {
        self.presence.insert(
            id,
            LivePresence {
                presence,
                location,
                traveling,
            },
        );
    }

    pub fn live(&self, id: &UserId) -> Option<&LivePresence> {
        self.presence.get(id)
    }

    pub fn record_recent(&mut self, room: &Room) {
        if room.solo_home {
            return;
        }
        let name = if room.name.trim().is_empty() {
            "Last world".into()
        } else {
            room.name.clone()
        };
        self.recent_rooms.retain(|r| r.link != room.link);
        self.recent_rooms.push_front(RecentRoom {
            link: room.link.clone(),
            name,
        });
        while self.recent_rooms.len() > MAX_RECENT_ROOMS {
            self.recent_rooms.pop_back();
        }
    }

    pub fn recent_for_rejoin(&self, current: Option<&Room>) -> Vec<RecentRoom> {
        self.recent_rooms
            .iter()
            .filter(|r| current.is_none_or(|room| room.link != r.link))
            .cloned()
            .collect()
    }

    pub fn on_room_change(&mut self, room: Option<&Room>) {
        self.room_job.cancel();
        if let Some(room) = room {
            if self
                .queue_ready
                .as_ref()
                .is_some_and(|q| q.link.same_room(room.link.location()))
            {
                self.queue_ready = None;
            }
            if self.room_cache.as_ref().is_none_or(|c| c.link != room.link) {
                self.room_cache = None;
                self.room_due = Some((room.link.clone(), Instant::now() + ROOM_INFO_DEBOUNCE));
            }
        } else {
            self.room_cache = None;
            self.room_due = None;
        }
    }

    pub fn tick_room_info(
        &mut self,
        room: Option<&Room>,
        account: Option<&(Api, vrctogether::api::Account)>,
        auth_ready: bool,
    ) {
        let Some(room) = room else {
            return;
        };
        let Some((api, _)) = account else {
            return;
        };
        if !auth_ready || self.room_job.busy() {
            return;
        }
        let now = Instant::now();
        let should_fetch = if let Some((link, due)) = &self.room_due {
            *link == room.link && now >= *due
        } else if let Some(cached) = &self.room_cache {
            cached.link == room.link && cached.fetched.elapsed() >= ROOM_INFO_REFRESH
        } else {
            true
        };
        if !should_fetch {
            return;
        }
        self.room_due = None;
        let api = api.clone();
        let link = room.link.clone();
        self.room_job.start(async move {
            let info = api.instance_info(&link).await?;
            Ok((link, info))
        });
    }

    pub fn finish_room_info(
        &mut self,
        current: Option<&Room>,
        result: Result<Result<(Launch, InstanceInfo), Failure>, &'static str>,
    ) -> Option<Failure> {
        match result {
            Ok(Ok((link, info))) => {
                if current.is_some_and(|r| r.link == link) {
                    self.room_cache = Some(CachedRoom {
                        link,
                        info,
                        fetched: Instant::now(),
                    });
                }
                None
            }
            Ok(Err(err)) => {
                if let Some(room) = current {
                    self.room_due = Some((room.link.clone(), Instant::now() + ROOM_INFO_REFRESH));
                }
                Some(err)
            }
            Err(_) => None,
        }
    }

    pub fn room_info(&self, current: Option<&Room>) -> Option<InstanceInfo> {
        let room = current?;
        self.room_cache
            .as_ref()
            .filter(|c| c.link == room.link)
            .map(|c| c.info.clone())
    }

    pub fn can_ask(&self, id: &UserId) -> bool {
        !self.request_job.busy()
            && self
                .asked_at
                .get(id)
                .is_none_or(|t| t.elapsed() >= ASK_COOLDOWN)
    }

    pub fn mark_asked(&mut self, id: UserId) {
        self.asked_at.insert(id, Instant::now());
    }

    pub fn recently_asked(&self, id: &UserId) -> bool {
        self.asked_at
            .get(id)
            .is_some_and(|t| t.elapsed() < ASK_COOLDOWN)
    }

    pub fn should_auto_accept_request(&mut self, notif_id: Option<Uuid>, sender: &UserId) -> bool {
        if let Some(id) = notif_id {
            if self.auto_seen.contains(&id) {
                return false;
            }
            if self.auto_seen.len() >= MAX_SEEN_NOTIFS {
                self.auto_seen.pop_front();
            }
            self.auto_seen.push_back(id);
        }
        if self
            .auto_at
            .get(sender)
            .is_some_and(|t| t.elapsed() < AUTO_REQUEST_COOLDOWN)
        {
            return false;
        }
        self.auto_at.insert(sender.clone(), Instant::now());
        true
    }

    pub fn set_queue_ready(&mut self, location: Launch, world_name: Option<String>) {
        let world = world_name.unwrap_or_else(|| "Queued world".into());
        self.queue_ready = Some(QueueNotice {
            link: location,
            world,
        });
    }

    pub async fn next_event(pipeline: &mut Option<Pipeline>) -> Option<PipelineEvent> {
        match pipeline {
            Some(pipe) => pipe.recv().await,
            None => std::future::pending().await,
        }
    }
}
