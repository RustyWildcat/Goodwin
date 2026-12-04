use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const LIFETIME: Duration = Duration::from_secs(15 * 60);
const PAGE_SIZE: usize = 20;

type Entries<K, V> = VecDeque<(K, Instant, Arc<V>)>;

pub(crate) struct Cache<K, V, const N: usize>(Mutex<Entries<K, V>>);

impl<K, V, const N: usize> Default for Cache<K, V, N> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K: PartialEq, V, const N: usize> Cache<K, V, N> {
    pub fn get(&self, key: &K) -> Option<Arc<V>> {
        let mut entries = self.0.lock().expect("catalog cache");
        entries.retain(|(_, at, _)| at.elapsed() < LIFETIME);
        entries
            .iter()
            .find(|(k, _, _)| k == key)
            .map(|(_, _, v)| Arc::clone(v))
    }

    pub fn put(&self, key: K, value: Arc<V>) {
        let mut entries = self.0.lock().expect("catalog cache");
        entries.retain(|(k, _, _)| k != &key);
        if entries.len() == N {
            entries.pop_front();
        }
        entries.push_back((key, Instant::now(), value));
    }
}

#[derive(Default)]
pub(crate) struct Page {
    offset: Option<usize>,
    pub selected: Option<String>,
}

impl Page {
    pub fn parse(query: Option<&str>) -> Option<Self> {
        let mut page = Self::default();
        for (k, v) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
            match k.as_ref() {
                "offset" => page.offset = Some(v.parse().ok()?),
                "selected" if v.len() <= 256 => page.selected = Some(v.into_owned()),
                _ => return None,
            }
        }
        Some(page)
    }

    pub fn slice<'a, T>(&self, items: &'a [T]) -> (&'a [T], Option<usize>) {
        let Some(offset) = self.offset else {
            return (items, None);
        };
        let start = offset.min(items.len());
        let end = start.saturating_add(PAGE_SIZE).min(items.len());
        (&items[start..end], (end < items.len()).then_some(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_pages_cover_each_model_once_and_allow_the_legacy_list() {
        let models = (0..43).collect::<Vec<_>>();
        let load = |offset| {
            Page::parse(Some(&format!("offset={offset}")))
                .unwrap()
                .slice(&models)
        };
        assert_eq!(load(0), (&models[..20], Some(20)));
        assert_eq!(load(20), (&models[20..40], Some(40)));
        assert_eq!(load(40), (&models[40..], None));
        assert_eq!(load(usize::MAX), (&models[43..], None));
        assert_eq!(Page::default().slice(&models), (models.as_slice(), None));
        assert!(Page::parse(Some("offset=-1")).is_none());
        assert_eq!(
            Page::parse(Some("offset=0&selected=p%2Fm"))
                .unwrap()
                .selected
                .as_deref(),
            Some("p/m")
        );
    }

    #[test]
    fn repeated_reads_share_a_catalog_and_expired_or_evicted_entries_are_misses() {
        let cache = Cache::<_, _, 2>::default();
        let first = Arc::new(1);
        cache.put("a", first.clone());
        assert!(Arc::ptr_eq(&cache.get(&"a").unwrap(), &first));
        cache.put("b", Arc::new(2));
        cache.put("a", Arc::new(3));
        cache.put("c", Arc::new(4));
        assert!(cache.get(&"b").is_none());
        assert_eq!(*cache.get(&"a").unwrap(), 3);
        cache.0.lock().unwrap().front_mut().unwrap().1 = Instant::now() - LIFETIME;
        assert!(cache.get(&"a").is_none());
        assert_eq!(*cache.get(&"c").unwrap(), 4);
    }
}
