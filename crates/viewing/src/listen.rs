//! A viewer's end: it listens while it's open, and answers whoever asks.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crate::answer::Reply;
use crate::ends::Door;
use crate::places::Places;
use crate::wire;

/// The most askers answered at once. One more waits its turn.
pub const ASKERS: usize = 4;

/// A viewer listening for a question. Dropped, it stops, and its socket goes.
pub struct Listener {
    door: Arc<Door>,
    stop: Arc<AtomicBool>,
}

/// Why a viewer can't be asked what it shows.
#[derive(Debug)]
pub struct CantListen(pub(crate) String);

impl fmt::Display for CantListen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CantListen {}

impl Listener {
    /// Listens in the first of `places` that takes it. Each question calls `answer`, on a thread of
    /// the listener's, which may take [`wire::ANSWERED_WITHIN`] over it.
    ///
    /// It first removes the sockets there of viewers that died without removing them.
    pub fn start(
        places: &Places,
        answer: impl Fn() -> Reply + Send + Sync + 'static,
    ) -> Result<Self, CantListen> {
        let door = Arc::new(Door::open(places)?);
        let listener = Self {
            door: Arc::clone(&door),
            stop: Arc::default(),
        };
        let answer = Arc::new(answer);
        for _ in 0..ASKERS {
            let (door, stop, answer) = (
                Arc::clone(&door),
                Arc::clone(&listener.stop),
                Arc::clone(&answer),
            );
            thread::Builder::new()
                .name("tickwave viewing".into())
                .spawn(move || answer_all(&door, &stop, &*answer))
                .map_err(|e| CantListen(format!("no thread to answer on: {e}")))?;
        }
        Ok(listener)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Each thread waits for an asker: one for each lets it see that it's to stop.
        for _ in 0..ASKERS {
            self.door.knock();
        }
        self.door.close();
    }
}

fn answer_all(door: &Door, stop: &AtomicBool, answer: &dyn Fn() -> Reply) {
    let mut failed = 0;
    while !stop.load(Ordering::Relaxed) {
        match door.accept() {
            Ok(Some(mut stream)) if !stop.load(Ordering::Relaxed) => {
                failed = 0;
                // An asker that went, or asked nothing this reads, has nobody to tell.
                let _ = wire::serve(&mut stream, answer);
            }
            Ok(_) => {}
            // Out of files, say: wait for some, and give up on a socket that never works again.
            Err(_) if failed < 100 => {
                failed += 1;
                thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => return,
        }
    }
}
