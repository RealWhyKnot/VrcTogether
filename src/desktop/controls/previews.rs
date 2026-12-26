use super::super::job::Job;
use super::{
    protocol::{self, INVALID, Packet, Result},
    transport::Channel,
};
use std::{collections::VecDeque, sync::Arc, time::Duration};
use tokio::time::{Instant, sleep_until};
use vrctogether::api::{Failure, Library};

const LIMIT: usize = 4 * 1024 * 1024;
const SLOTS: usize = 96;

pub(super) struct Previews {
    task: Job<(u16, std::result::Result<Vec<u8>, Failure>)>,
    next: Instant,
    cache: VecDeque<(u16, String)>,
}

impl Previews {
    pub fn new() -> Self {
        Self {
            task: Job::default(),
            next: Instant::now(),
            cache: VecDeque::new(),
        }
    }

    pub fn cancel(&mut self) {
        self.task.cancel();
    }

    pub fn clear(&mut self) {
        self.cancel();
        self.cache.clear();
    }

    pub async fn request(
        &mut self,
        library: &Arc<Library>,
        channel: &mut Channel,
        slot: u16,
    ) -> Result<()> {
        let index = usize::from(slot);
        if self.task.busy() || !library.avatars.get(index).is_some_and(|a| a.has_image()) {
            return Err(INVALID.into());
        }
        if let Some((_, jpeg)) = self.cache.iter().find(|(key, _)| *key == slot) {
            return Packet::Image {
                slot,
                jpeg: jpeg.clone(),
            }
            .send(channel)
            .await;
        }
        let when = self.next;
        if when > Instant::now() + Duration::from_secs(1) {
            return Packet::Image {
                slot,
                jpeg: String::new(),
            }
            .send(channel)
            .await;
        }
        let library = Arc::clone(library);
        self.next = when.max(Instant::now()) + Duration::from_millis(300);
        self.task.start(async move {
            sleep_until(when).await;
            (slot, library.image(index).await)
        });
        Ok(())
    }

    pub async fn finish(&mut self) -> Result<Packet> {
        let (slot, bytes) = self.task.finish().await?;
        if let Err(Failure::RateLimited(wait)) = bytes {
            self.next = Instant::now() + Duration::from_secs(wait);
        }
        let jpeg = bytes.map_or_else(|_| String::new(), |data| protocol::jpeg(&data));
        if !jpeg.is_empty() {
            let mut size = jpeg.len() + self.cache.iter().map(|(_, s)| s.len()).sum::<usize>();
            while self.cache.len() >= SLOTS || size > LIMIT {
                size -= self.cache.pop_front().ok_or(INVALID)?.1.len();
            }
            self.cache.push_back((slot, jpeg.clone()));
        }
        Ok(Packet::Image { slot, jpeg })
    }
}
