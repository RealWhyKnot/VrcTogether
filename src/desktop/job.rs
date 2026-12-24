use std::future::{Future, pending};
use tokio::task::JoinHandle;

pub struct Job<Output>(Option<JoinHandle<Output>>);

impl<Output> Default for Job<Output> {
    fn default() -> Self {
        Self(None)
    }
}

impl<Output> Job<Output> {
    pub fn busy(&self) -> bool {
        self.0.is_some()
    }

    pub fn start(&mut self, work: impl Future<Output = Output> + Send + 'static)
    where
        Output: Send + 'static,
    {
        self.cancel();
        self.0 = Some(tokio::spawn(work));
    }

    pub fn cancel(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
        }
    }

    pub async fn finish(&mut self) -> Result<Output, &'static str> {
        let Some(task) = self.0.as_mut() else {
            return pending().await;
        };
        let result = task
            .await
            .map_err(|_| "The operation stopped unexpectedly. Try again.");
        self.0 = None;
        result
    }
}

impl<Output> Drop for Job<Output> {
    fn drop(&mut self) {
        self.cancel();
    }
}
