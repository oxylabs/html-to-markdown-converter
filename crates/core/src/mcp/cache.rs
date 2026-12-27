//! Pages fetched through the Oxylabs Web API, kept for a while, so that the next part of a long
//! page, another mode or other options cost no new request.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a fetched page is kept.
pub(crate) const KEEP: Duration = Duration::from_secs(30 * 60);

/// The most pages kept, and the most bytes of HTML.
const MAX_PAGES: usize = 20;
const MAX_BYTES: usize = 128 * 1024 * 1024;

/// What identifies a fetch: the URL and the options that change what comes back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    pub(crate) url: String,
    pub(crate) js_render: Option<bool>,
    pub(crate) location: Option<String>,
}

/// A fetched page.
pub(crate) struct Page {
    /// The page's bytes, which read the way they did when it was fetched.
    pub(crate) html: Vec<u8>,
    /// The page's URL after redirects.
    pub(crate) final_url: String,
    /// The status the page's server answered with.
    pub(crate) status_code: Option<u16>,
    pub(crate) request_id: Option<String>,
    pub(crate) fetched_at: Instant,
}

/// One fetch at a time per key, so that calls made together for the same page pay once.
type Gate = Arc<tokio::sync::Mutex<()>>;

#[derive(Default)]
pub(crate) struct Cache {
    pages: Mutex<VecDeque<(Key, Arc<Page>)>>,
    fetching: Mutex<Vec<(Key, Gate)>>,
}

impl Cache {
    /// The gate a fetch for `key` passes; a second call for the same page waits at it and then
    /// finds the page kept.
    pub(crate) fn gate(&self, key: &Key) -> Gate {
        let Ok(mut fetching) = self.fetching.lock() else {
            return Gate::default();
        };
        // Gates no call holds any more are dropped.
        fetching.retain(|(_, gate)| Arc::strong_count(gate) > 1);
        if let Some((_, gate)) = fetching.iter().find(|(stored, _)| stored == key) {
            return Arc::clone(gate);
        }
        let gate = Gate::default();
        fetching.push((key.clone(), Arc::clone(&gate)));
        gate
    }

    /// The page fetched for `key`, if it is recent enough.
    pub(crate) fn get(&self, key: &Key) -> Option<Arc<Page>> {
        let mut pages = self.pages.lock().ok()?;
        pages.retain(|(_, page)| page.fetched_at.elapsed() < KEEP);
        pages
            .iter()
            .find(|(stored, _)| stored == key)
            .map(|(_, page)| Arc::clone(page))
    }

    /// Forgets the page fetched for `key`.
    pub(crate) fn remove(&self, key: &Key) {
        if let Ok(mut pages) = self.pages.lock() {
            pages.retain(|(stored, _)| stored != key);
        }
    }

    /// Keeps `page`, dropping the oldest pages beyond the limits.
    pub(crate) fn put(&self, key: Key, page: Page) {
        let Ok(mut pages) = self.pages.lock() else {
            return;
        };
        pages.retain(|(stored, _)| *stored != key);
        pages.push_back((key, Arc::new(page)));
        while pages.len() > MAX_PAGES
            || pages.iter().map(|(_, page)| page.html.len()).sum::<usize>() > MAX_BYTES
        {
            if pages.pop_front().is_none() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(url: &str) -> Key {
        Key {
            url: url.to_owned(),
            js_render: None,
            location: None,
        }
    }

    fn page(bytes: usize) -> Page {
        Page {
            html: vec![b'a'; bytes],
            final_url: "https://example.com/".to_owned(),
            status_code: Some(200),
            request_id: None,
            fetched_at: Instant::now(),
        }
    }

    #[test]
    fn pages_are_found_by_url_and_options_and_the_oldest_go_first() {
        let cache = Cache::default();
        cache.put(key("https://a.example/"), page(10));
        assert!(cache.get(&key("https://a.example/")).is_some());
        let with_js = Key {
            js_render: Some(true),
            ..key("https://a.example/")
        };
        assert!(cache.get(&with_js).is_none());
        for n in 0..MAX_PAGES {
            cache.put(key(&format!("https://{n}.example/")), page(10));
        }
        assert!(cache.get(&key("https://a.example/")).is_none());
        assert!(cache.get(&key("https://0.example/")).is_some());
    }
}
