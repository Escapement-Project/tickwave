//! Decoded blocks, overview blocks, index pages and annotation parts, the least recently used
//! dropped first once they hold more than the cache's bytes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use escapement_tickwave_format::decode::{
    Block, BlockChannel, BlockRef, LevelRef, List, OverviewBlock,
};
use escapement_tickwave_format::index::Table;
use escapement_tickwave_format::samples::Values;
use lru::LruCache;

/// About the bytes a decoded block holds.
pub(crate) fn block_size(block: &Block) -> usize {
    64 + match &block.data {
        BlockChannel::Digital { edges, source, .. } => {
            (edges.len() + source.as_ref().map_or(0, Vec::len)) * 8
        }
        BlockChannel::Analog { values, .. } => match values {
            Values::F32(v) => v.len() * 4,
            _ => values.len() * 8,
        },
    }
}

/// About the bytes a list of entries holds.
pub(crate) fn list_size<T>(list: &[T]) -> usize {
    64 + std::mem::size_of_val(list)
}

/// A frame or a page by where it sits in the file. What is written never changes, so a key holds
/// across a live recording's snapshots, and across the same file finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Block(u64),
    Overview(u64),
    /// A directory page's record of channel `.0`'s table `.1`, by its offset: its bytes, which
    /// each read checks against the entry it comes by.
    Page(usize, Table, u64),
    /// Page `.2` at depth 0 of channel `.0`'s table `.1`: its blocks or rows, checked against
    /// where the table's shape puts it, so the same record listed at another place is checked
    /// there again.
    Leaf(usize, Table, u64),
    /// An annotation part's markers, by its frame's offset.
    Part(u64),
}

#[derive(Clone)]
pub(crate) enum Entry {
    Block(Arc<Block>),
    Overview(Arc<OverviewBlock>),
    Blocks(Arc<Vec<BlockRef>>),
    Rows(Arc<Vec<LevelRef>>),
    List(Arc<List>),
    Bytes(Arc<Vec<u8>>),
    Part(Arc<crate::markers::PartMarkers>),
}

struct Held {
    /// Each entry by its file's number and its place there.
    lru: LruCache<(u32, Key), (Entry, usize)>,
    /// How many files share the cache.
    files: u32,
    bytes: usize,
    limit: usize,
    /// The blocks reads that keep nothing decoded, found while a cursor still holds them: a
    /// window read where a pass reads takes the pass's block, not a decode of its own.
    passing: HashMap<(u32, Key), Weak<Block>>,
}

impl Held {
    /// Drops the least recently used entries until the rest fit.
    fn fit(&mut self) {
        while self.bytes > self.limit {
            let Some((_, (_, size))) = self.lru.pop_lru() else {
                break;
            };
            self.bytes -= size;
        }
    }
}

/// Decoded blocks, overview blocks and index pages of one file, least recently used out, by
/// bytes held. Give each file its own, or `another_file` of one: entries are keyed by where they
/// sit in it. A clone is the same file's.
#[derive(Clone)]
pub struct Cache {
    held: Arc<Mutex<Held>>,
    file: u32,
}

impl Cache {
    /// A cache that holds about `bytes` of decoded data. An entry larger than that is handed out
    /// and not kept.
    pub fn new(bytes: usize) -> Self {
        Self {
            held: Arc::new(Mutex::new(Held {
                lru: LruCache::unbounded(),
                files: 1,
                bytes: 0,
                limit: bytes,
                passing: HashMap::new(),
            })),
            file: 0,
        }
    }

    /// This cache for another file: the two hold about `bytes` between them, whichever file's
    /// entries were used last.
    pub fn another_file(&self) -> Self {
        let mut held = self.lock();
        let file = held.files;
        held.files += 1;
        Self {
            held: Arc::clone(&self.held),
            file,
        }
    }

    /// Holds about `bytes` from now on, dropping the least recently used entries past it.
    pub fn resize(&self, bytes: usize) {
        let mut held = self.lock();
        held.limit = bytes;
        held.fit();
    }

    /// About the bytes the cache holds, of every file that shares it.
    pub fn bytes(&self) -> usize {
        self.lock().bytes
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Held> {
        // A thread that panicked holding the lock left the map whole: every change to it is one
        // call.
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The entry for `key`, made by `make` if the cache neither holds it nor finds it passing,
    /// and not kept: only found while whoever took it holds it.
    fn pass<E>(
        &self,
        key: Key,
        make: impl FnOnce() -> Result<(Entry, usize), E>,
    ) -> Result<Entry, E> {
        let key = (self.file, key);
        {
            let mut held = self.lock();
            if let Some((entry, _)) = held.lru.get(&key) {
                return Ok(entry.clone());
            }
            if let Some(block) = held.passing.get(&key).and_then(Weak::upgrade) {
                return Ok(Entry::Block(block));
            }
        }
        let (entry, _) = make()?;
        if let Entry::Block(block) = &entry {
            let mut held = self.lock();
            held.passing.retain(|_, w| w.strong_count() > 0);
            held.passing.insert(key, Arc::downgrade(block));
        }
        Ok(entry)
    }

    /// The entry for `key`, made by `make` if the cache doesn't hold it, nor finds it passing.
    /// `make` runs without the lock, so two threads can make the same entry; both get one.
    pub(crate) fn get_or_make<E>(
        &self,
        key: Key,
        make: impl FnOnce() -> Result<(Entry, usize), E>,
    ) -> Result<Entry, E> {
        let key = (self.file, key);
        let passed = {
            let mut held = self.lock();
            if let Some((entry, _)) = held.lru.get(&key) {
                return Ok(entry.clone());
            }
            (held.passing.remove(&key).and_then(|w| w.upgrade()))
                .map(|block| (block_size(&block), Entry::Block(block)))
        };
        let (entry, size) = match passed {
            Some((size, entry)) => (entry, size),
            None => make()?,
        };
        let mut held = self.lock();
        if let Some((_, old)) = held.lru.put(key, (entry.clone(), size)) {
            held.bytes -= old;
        }
        held.bytes += size;
        held.fit();
        Ok(entry)
    }
}

/// What one read of a recording (a query, or a call such as `edges`) has taken, held until it
/// ends whatever the cache drops meanwhile, so it reads and decodes each frame and page once
/// however many of its parts need it.
pub(crate) struct Reading<'a> {
    pub cancel: &'a std::sync::atomic::AtomicBool,
    pins: RefCell<HashMap<Key, Entry>>,
    /// Whether the blocks it decodes go into the cache (`Budget::keep`).
    keep: bool,
    /// Told how many edges or samples each part of a render's read took (`read`).
    progress: Option<&'a dyn Fn(u64)>,
}

impl<'a> Reading<'a> {
    pub fn new(cancel: &'a std::sync::atomic::AtomicBool) -> Self {
        Self {
            cancel,
            pins: RefCell::new(HashMap::new()),
            keep: true,
            progress: None,
        }
    }

    /// The same, telling `progress` how many items each part of a render's read took.
    pub fn with_progress(mut self, progress: &'a dyn Fn(u64)) -> Self {
        self.progress = Some(progress);
        self
    }

    /// How many entries it holds.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.pins.borrow().len()
    }

    /// Says that a part of a render's read took `n` edges or samples.
    pub fn read(&self, n: u64) {
        if let Some(progress) = self.progress {
            progress(n);
        }
    }

    /// The same, the blocks it decodes kept in the cache or not.
    pub fn keeping(mut self, keep: bool) -> Self {
        self.keep = keep;
        self
    }

    /// The entry for `key`: the one this read took already, else the cache's, else made by
    /// `make`.
    pub fn get_or_make<E>(
        &self,
        cache: &Cache,
        key: Key,
        make: impl FnOnce() -> Result<(Entry, usize), E>,
    ) -> Result<Entry, E> {
        if let Some(entry) = self.pins.borrow().get(&key) {
            return Ok(entry.clone());
        }
        let entry = match (self.keep, key) {
            (false, Key::Block(_)) => cache.pass(key, make)?,
            _ => cache.get_or_make(key, make)?,
        };
        self.pins.borrow_mut().insert(key, entry.clone());
        Ok(entry)
    }
}
