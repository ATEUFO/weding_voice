use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct SlidingRateLimiter {
    buckets: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl SlidingRateLimiter {
    /// Vérifie si la clé (ex. "public:1.2.3.4") reste sous `max_requests` dans `window`.
    /// Retourne `Ok(())` ou `Err(retry_after_secs)`.
    pub fn check(&self, key: &str, max_requests: usize, window: Duration) -> Result<(), i64> {
        let now = Instant::now();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let queue = map.entry(key.to_string()).or_default();

        while let Some(&front) = queue.front() {
            if now.duration_since(front) >= window {
                queue.pop_front();
            } else {
                break;
            }
        }

        if queue.len() >= max_requests {
            let retry_after = queue
                .front()
                .map(|&oldest| {
                    let elapsed = now.duration_since(oldest);
                    window.saturating_sub(elapsed).as_secs().max(1) as i64
                })
                .unwrap_or(60);
            return Err(retry_after);
        }

        queue.push_back(now);

        // Nettoyage opportuniste pour éviter une croissance mémoire infinie
        if map.len() > 2000 {
            map.retain(|_, q| {
                q.back()
                    .map(|&t| now.duration_since(t) < window)
                    .unwrap_or(false)
            });
        }

        Ok(())
    }
}
