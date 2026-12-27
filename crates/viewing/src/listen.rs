//! A viewer's end: it listens while it's open, and answers whoever asks.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crate::answer::Reply;
use crate::ends::{Door, Stream};
use crate::places::{Places, Way};
use crate::wire;

/// The most askers answered at once. One more waits its turn.
pub const ASKERS: usize = 4;

/// A viewer listening for a question, or for a recording to open
/// ([`open::listen`](crate::open::listen)). Dropped, it stops, and its socket goes.
pub struct Listener {
    door: Arc<Door>,
    stop: Arc<AtomicBool>,
}

/// Why a viewer can't listen.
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
        Self::at(places, Way::Viewing, move |stream| {
            wire::serve(stream, &answer)
        })
    }

    /// Listens for `way` in the first of `places` that takes it, and has `serve` hear each program
    /// that connects, on a thread of the listener's.
    pub(crate) fn at(
        places: &Places,
        way: Way,
        serve: impl Fn(&mut Stream) -> io::Result<()> + Send + Sync + 'static,
    ) -> Result<Self, CantListen> {
        let door = Arc::new(Door::open(places, way)?);
        let listener = Self {
            door: Arc::clone(&door),
            stop: Arc::default(),
        };
        let serve = Arc::new(serve);
        for _ in 0..ASKERS {
            let (door, stop, serve) = (
                Arc::clone(&door),
                Arc::clone(&listener.stop),
                Arc::clone(&serve),
            );
            thread::Builder::new()
                .name("tickwave viewing".into())
                .spawn(move || serve_all(&door, &stop, &*serve))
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

fn serve_all(door: &Door, stop: &AtomicBool, serve: &dyn Fn(&mut Stream) -> io::Result<()>) {
    let mut failed = 0;
    while !stop.load(Ordering::Relaxed) {
        match door.accept() {
            Ok(Some(mut stream)) if !stop.load(Ordering::Relaxed) => {
                failed = 0;
                // One that went, or said nothing this reads, has nobody to tell.
                let _ = serve(&mut stream);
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
