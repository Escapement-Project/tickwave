//! A recording read over HTTP with Range requests: the file's end first, which gives its size
//! and holds the footer, then 64 KiB pages, a page another thread is fetching waited for rather
//! than fetched again. A server that ignores Range sends the whole file, which goes to a spool
//! file. Any answer the reader can't trust is refused, and no answer makes it hold more than it
//! asked for.

use std::collections::HashMap;
use std::fmt;
use std::io::{self, BufWriter, Read, Write};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use escapement_tickwave_egui::view::Bytes;
use escapement_tickwave_import::zipped::Limits;
use tempfile::NamedTempFile;
use ureq::http::{Response, Uri, header};
use ureq::{Body, ResponseExt};

use escapement_tickwave_format::annotations;
use escapement_tickwave_format::record::MAX_BUNDLE;

use crate::sidecar::{Sidecar, check_name};
use crate::spool;

/// What a `Content-Range` header says: the bytes a 206 answer holds, or a 416's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentRange {
    /// `bytes first-last/total`.
    Part { first: u64, last: u64, total: u64 },
    /// `bytes */total`.
    Unsatisfied { total: u64 },
}

/// The largest size a reader takes from a server: 2^53, as far as a JavaScript number counts
/// exactly, which the Open page reads sizes into.
pub const MOST: u64 = 1 << 53;

/// `header` read strictly: the unit `bytes`, then whole numbers of digits alone with
/// `first <= last < total` and `total <= MOST`, and nothing after.
pub fn content_range(header: &str) -> Option<ContentRange> {
    let number = |digits: &str| {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse::<u64>().ok().filter(|&n| n <= MOST)
    };
    let (range, total) = header.strip_prefix("bytes ")?.split_once('/')?;
    let total = number(total)?;
    if range == "*" {
        return Some(ContentRange::Unsatisfied { total });
    }
    let (first, last) = range.split_once('-')?;
    let (first, last) = (number(first)?, number(last)?);
    (first <= last && last < total).then_some(ContentRange::Part { first, last, total })
}

/// How the reader asks.
#[derive(Clone, Debug)]
pub struct Options {
    /// How many of the file's last bytes the first request asks for.
    pub tail: u64,
    pub page: u64,
    /// The pages kept, in bytes, the least recently read going first.
    pub pages: u64,
    /// Read-ahead, in pages: a fetch that carries on from where one of the last few ended, for
    /// the second time or more in a row, also fetches the pages after it, `ahead.start()` of them
    /// at first and twice as many each time after, up to `ahead.end()`. `0..=0` reads only what
    /// is asked.
    pub ahead: RangeInclusive<u64>,
    /// The file's end is kept up to this: the first request's, and the rest of a footer longer
    /// than it read after.
    pub end: u64,
    /// The most a file a server sends whole may hold.
    pub whole: u64,
    /// Where a file sent whole is spooled.
    pub spools: PathBuf,
    pub connect: Duration,
    /// To an answer's status and headers.
    pub answer: Duration,
    /// Each read of an answer's body.
    pub read: Duration,
    /// Proxies from the environment (`HTTPS_PROXY` and the like).
    pub proxies: bool,
}

impl Options {
    /// The reader's own: a 32 KiB tail, 64 KiB pages kept to 32 MiB, read-ahead of 4 pages
    /// growing to 32, the end kept to 1 MiB, a file sent whole to 1 GiB as a zip's files are, and
    /// the timeouts 10 s to connect, 30 s to an answer and 30 s for each read.
    pub fn new(spools: PathBuf) -> Self {
        Self {
            tail: 32 << 10,
            page: 64 << 10,
            pages: 32 << 20,
            ahead: 4..=32,
            end: 1 << 20,
            whole: Limits::default().inflated,
            spools,
            connect: Duration::from_secs(10),
            answer: Duration::from_secs(30),
            read: Duration::from_secs(30),
            proxies: true,
        }
    }
}

/// Why a read over HTTP failed.
#[derive(Debug)]
pub enum HttpError {
    /// No answer: the name not found, no connection, TLS, a timeout.
    Network {
        name: String,
        host: String,
        why: String,
    },
    /// An answer other than 200, 206 or 416.
    Status { url: String, status: u16 },
    /// An answer the reader can't use.
    Refused { name: String, why: String },
    /// The file changed on the server between two reads.
    Changed { name: String },
    /// Stopped while a file sent whole was read.
    Stopped,
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network { name, host, why } => {
                write!(f, "{name}: no answer from {host} ({why})")
            }
            Self::Status { url, status } => write!(f, "{url}: HTTP {status}"),
            Self::Refused { name, why } => write!(f, "{name}: {why}"),
            Self::Changed { name } => {
                write!(
                    f,
                    "{name} changed on the server while it was read: open it again"
                )
            }
            Self::Stopped => write!(f, "Stopped"),
        }
    }
}

impl std::error::Error for HttpError {}

impl From<HttpError> for io::Error {
    fn from(error: HttpError) -> Self {
        let kind = match error {
            HttpError::Stopped => io::ErrorKind::Interrupted,
            _ => io::ErrorKind::Other,
        };
        io::Error::new(kind, error)
    }
}

/// One recording over HTTP, read by Range. Every `read_at` within the file is served from what
/// the reader keeps or by one request for the pages it needs that no other thread is fetching.
pub struct Http {
    url: String,
    name: String,
    host: String,
    agent: ureq::Agent,
    options: Options,
    size: u64,
    versions: Mutex<Versions>,
    /// The whole file, where the server sent it so.
    whole: Option<NamedTempFile>,
    kept: Mutex<Kept>,
    landed: Condvar,
}

impl fmt::Debug for Http {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Http")
            .field("url", &self.url)
            .field("size", &self.size)
            .finish()
    }
}

/// The file's versions, each by its strong ETag, else its Last-Modified. The last of `known` is the
/// `If-Range` of every request after the first, which a server that holds another version answers
/// with a 200. That can still be the same file: GitHub Pages gives every file a new ETag and date
/// each time a site is published.
#[derive(Debug, Default)]
struct Versions {
    known: Vec<String>,
    /// Those found to be another file.
    others: Vec<String>,
}

/// What the reader holds of the file.
#[derive(Default)]
struct Kept {
    /// The file's end, from `end_from`.
    end: Vec<u8>,
    end_from: u64,
    /// By page number: its bytes and when it was last read.
    pages: HashMap<u64, (Arc<[u8]>, u64)>,
    /// Pages a request is under way for.
    fetching: Vec<u64>,
    reads: u64,
    /// The last few fetches, the most recent last: the page after each, the read-ahead it
    /// took, and how many fetches in a row it carried on.
    runs: std::collections::VecDeque<Run>,
}

/// A fetch, as read-ahead remembers it.
#[derive(Clone, Copy)]
struct Run {
    after: u64,
    ahead: u64,
    in_a_row: u32,
}

impl Kept {
    /// How many fetches read-ahead remembers: reads of several channels' blocks interleave.
    const RUNS: usize = 8;

    /// For a fetch that starts at page `first`: the pages to fetch past those asked, as `ahead`
    /// says, and how many fetches in a row it carries on.
    fn read_ahead(&mut self, first: u64, ahead: &RangeInclusive<u64>) -> (u64, u32) {
        let found = self.runs.iter().position(|r| r.after == first);
        let Some(run) = found.and_then(|i| self.runs.remove(i)) else {
            return (0, 0);
        };
        let in_a_row = run.in_a_row + 1;
        if in_a_row < 2 {
            return (0, in_a_row);
        }
        let pages = (run.ahead * 2).max(*ahead.start()).min(*ahead.end());
        (pages, in_a_row)
    }

    fn ran(&mut self, run: Run) {
        if self.runs.len() == Self::RUNS {
            self.runs.pop_front();
        }
        self.runs.push_back(run);
    }
}

impl Http {
    /// Opens `url`: one request for its end, or the whole file where the server ignores Range.
    /// While a file sent whole is read, `progress` hears the bytes so far and the size stated,
    /// and `stop` stops it.
    pub fn open(
        url: &str,
        options: Options,
        stop: &AtomicBool,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Self, HttpError> {
        let uri: Uri = url.parse().map_err(|_| HttpError::Refused {
            name: url.to_owned(),
            why: "isn't an address".into(),
        })?;
        let host = uri.host().unwrap_or("the server").to_owned();
        let name = name_of(&uri).unwrap_or_else(|| url.to_owned());
        let mut http = Self {
            url: url.to_owned(),
            name,
            host,
            agent: agent(&options),
            options,
            size: 0,
            versions: Mutex::default(),
            whole: None,
            kept: Mutex::default(),
            landed: Condvar::new(),
        };
        let tail = http.options.tail;
        let mut res = http.get(&format!("bytes=-{tail}"), None)?;
        match res.status().as_u16() {
            200 => {
                let (file, size) = http.spool(&mut res, stop, progress)?;
                http.whole = Some(file);
                http.size = size;
            }
            206 => {
                http.encoded(&res)?;
                let (first, last, total) = match http.range(&res)? {
                    ContentRange::Part { first, last, total } => (first, last, total),
                    ContentRange::Unsatisfied { .. } => {
                        return Err(http.refused("a 206 without a range"));
                    }
                };
                if last + 1 != total || first != total.saturating_sub(tail) {
                    let said = header_of(&res, header::CONTENT_RANGE).unwrap_or_default();
                    return Err(
                        http.refused(&format!("asked for the last {tail} bytes, got {said}"))
                    );
                }
                http.versions().known.extend(validator(&res));
                http.size = total;
                let end = http.body(&mut res, last + 1 - first)?;
                let kept = http.kept.get_mut().unwrap_or_else(|e| e.into_inner());
                (kept.end, kept.end_from) = (end, first);
            }
            // A file shorter than the read: RFC 9110 sends it whole, but GitHub Pages answers 416
            // with its size, and the file is read from its start. Its end, as the first request
            // asked, where a 416 says the file is longer.
            416 => {
                let Some(ContentRange::Unsatisfied { total }) = http.range(&res).ok() else {
                    return Err(HttpError::Status {
                        url: http.url.clone(),
                        status: 416,
                    });
                };
                http.size = total;
                if total > 0 {
                    let from = total.saturating_sub(tail);
                    let (bytes, validator) = http.fetch(from, total)?;
                    http.versions().known.extend(validator);
                    let kept = http.kept.get_mut().unwrap_or_else(|e| e.into_inner());
                    (kept.end, kept.end_from) = (bytes, from);
                }
            }
            status => {
                return Err(HttpError::Status {
                    url: http.url.clone(),
                    status,
                });
            }
        }
        Ok(http)
    }

    #[cfg(test)]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The file's name as the viewer says it: the address's last part, its escapes undone.
    pub fn name(&self) -> &str {
        &self.name
    }

    fn refused(&self, why: &str) -> HttpError {
        HttpError::Refused {
            name: self.name.clone(),
            why: why.to_owned(),
        }
    }

    fn network(&self, why: impl fmt::Display) -> HttpError {
        HttpError::Network {
            name: self.name.clone(),
            host: self.host.clone(),
            why: why.to_string(),
        }
    }

    fn versions(&self) -> MutexGuard<'_, Versions> {
        self.versions.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self) -> HttpError {
        HttpError::Changed {
            name: self.name.clone(),
        }
    }

    /// One request for `range`, with `validator` as its `If-Range`; refused where a redirect took
    /// it from https to http.
    fn get(&self, range: &str, validator: Option<&str>) -> Result<Response<Body>, HttpError> {
        let mut request = self.agent.get(&self.url).header(header::RANGE, range);
        if let Some(validator) = validator {
            request = request.header(header::IF_RANGE, validator);
        }
        let res = request
            .call()
            .map_err(|e| unanswered(e, &self.name, &self.host))?;
        if res.get_redirect_history().is_some_and(downgraded) {
            return Err(self.refused("a redirect took it from https to http"));
        }
        Ok(res)
    }

    /// A 206's ranges count bytes of what it sends: compressed, they aren't the file's.
    fn encoded(&self, res: &Response<Body>) -> Result<(), HttpError> {
        match header_of(res, header::CONTENT_ENCODING) {
            Some(encoding) if !encoding.eq_ignore_ascii_case("identity") => {
                Err(self.refused(&format!(
                    "the server compresses it ({encoding}), so its byte ranges are unreliable"
                )))
            }
            _ => Ok(()),
        }
    }

    fn range(&self, res: &Response<Body>) -> Result<ContentRange, HttpError> {
        let said = header_of(res, header::CONTENT_RANGE)
            .ok_or_else(|| self.refused("the server's answer says no range"))?;
        content_range(&said)
            .ok_or_else(|| self.refused(&format!("the server's answer says the range {said:?}")))
    }

    /// Exactly `length` bytes of `res`'s body: refused where it ends sooner or goes on.
    fn body(&self, res: &mut Response<Body>, length: u64) -> Result<Vec<u8>, HttpError> {
        let mut out = vec![0; length as usize];
        let mut body = res.body_mut().as_reader();
        let mut got = 0;
        while got < out.len() {
            match body.read(&mut out[got..]) {
                Ok(0) => {
                    return Err(self.refused(&format!("asked for {length} bytes, got {got}")));
                }
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(self.network(e)),
            }
        }
        let mut more = [0; 1];
        match body.read(&mut more) {
            Ok(0) => Ok(out),
            Ok(_) => Err(self.refused(&format!("asked for {length} bytes, got more"))),
            Err(e) => Err(self.network(e)),
        }
    }

    /// Bytes `[from, to)`, by one request, or by one more where the server holds another version
    /// that is the same file. With the validator the answer gave.
    fn fetch(&self, from: u64, to: u64) -> Result<(Vec<u8>, Option<String>), HttpError> {
        let range = format!("bytes={from}-{}", to - 1);
        let sent = self.versions().known.last().cloned();
        let mut res = self.get(&range, sent.as_deref())?;
        if res.status() == 200 && sent.is_some() {
            let said = validator(&res);
            drop(res);
            let now = self.settle(said)?;
            res = self.get(&range, Some(&now))?;
            if res.status() == 200 {
                return Err(self.changed());
            }
        }
        self.part(res, from, to)
    }

    /// Settles whether the file is still the one read, once the server has answered an `If-Range`
    /// with another version, `said`, and gives the `If-Range` to go on with. A version not met
    /// before is this file where the end kept is still its end. The end holds the trailer and
    /// the footer's check just before it, so the footer is the same too: the content id, the top
    /// index and every length. The content id covers neither a decode record nor a bundled
    /// sidecar. One of the same length with other bytes passes, unless the end kept reaches them.
    ///
    /// One read asks at a time, and those that meet the version meanwhile wait for the answer.
    fn settle(&self, said: Option<String>) -> Result<String, HttpError> {
        let mut versions = self.versions();
        if let Some(said) = said {
            if versions.others.contains(&said) {
                return Err(self.changed());
            }
            if let Some(at) = versions.known.iter().position(|v| *v == said) {
                versions.known.remove(at);
                versions.known.push(said.clone());
                return Ok(said);
            }
        }
        let (from, end) = {
            let kept = self.kept();
            (kept.end_from, kept.end.clone())
        };
        let res = self.get(&format!("bytes={from}-{}", self.size - 1), None)?;
        let (bytes, now) = self.part(res, from, self.size)?;
        let now = now.ok_or_else(|| self.changed())?;
        if bytes != end {
            versions.others.push(now);
            return Err(self.changed());
        }
        versions.known.push(now.clone());
        Ok(now)
    }

    /// The bytes `[from, to)` that `res` brings, checked: a 206 for exactly those of a file of
    /// the size the first answer said, uncompressed. With the validator it gave.
    fn part(
        &self,
        mut res: Response<Body>,
        from: u64,
        to: u64,
    ) -> Result<(Vec<u8>, Option<String>), HttpError> {
        match res.status().as_u16() {
            206 => {}
            200 => {
                return Err(self.refused("the server sent the whole file where it had sent a part"));
            }
            status => {
                return Err(HttpError::Status {
                    url: self.url.clone(),
                    status,
                });
            }
        }
        self.encoded(&res)?;
        match self.range(&res)? {
            ContentRange::Part { total, .. } if total != self.size => {
                return Err(self.changed());
            }
            ContentRange::Part { first, last, .. } if first == from && last + 1 == to => {}
            _ => {
                let said = header_of(&res, header::CONTENT_RANGE).unwrap_or_default();
                return Err(
                    self.refused(&format!("asked for bytes {from} to {}, got {said}", to - 1))
                );
            }
        }
        let validator = validator(&res);
        Ok((self.body(&mut res, to - from)?, validator))
    }

    /// The whole file a 200 sends, into a spool file: refused past `options.whole`, before its
    /// body is read where it states its length.
    fn spool(
        &self,
        res: &mut Response<Body>,
        stop: &AtomicBool,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(NamedTempFile, u64), HttpError> {
        let limit = self.options.whole;
        let too_large = || {
            self.refused(&format!(
                "the server sends the whole file, which takes more than the {} MiB the viewer \
                 keeps: download it and open it from there",
                limit >> 20
            ))
        };
        let stated = header_of(res, header::CONTENT_LENGTH).and_then(|l| l.parse::<u64>().ok());
        if stated.is_some_and(|stated| stated > limit) {
            return Err(too_large());
        }
        let spool = |e: io::Error| self.refused(&format!("couldn't keep the file it sent: {e}"));
        let file = spool::create(&self.options.spools).map_err(spool)?;
        let mut out = BufWriter::new(file.as_file());
        let mut body = res.body_mut().as_reader().take(limit + 1);
        let mut chunk = vec![0; 1 << 16];
        let mut got = 0;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(HttpError::Stopped);
            }
            let n = match body.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(self.network(e)),
            };
            got += n as u64;
            if got > limit {
                return Err(too_large());
            }
            out.write_all(&chunk[..n]).map_err(spool)?;
            progress(got, stated);
        }
        out.flush().map_err(spool)?;
        drop(out);
        if stated.is_some_and(|stated| stated != got) {
            return Err(self.refused(&format!(
                "the server said {} bytes and sent {got}",
                stated.unwrap_or_default()
            )));
        }
        Ok((file, got))
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The pages `[first, last]` into `buf`, which starts at `offset`: each from the pages kept,
    /// or waited for while another read fetches it, or fetched, the missing ones that follow it
    /// in one request. A run stops at the end kept as it is when the run is asked for, which may
    /// be below where `buf` stops; `read_at` fills what lies past it from the end.
    fn paged(&self, offset: u64, buf: &mut [u8], first: u64, last: u64) -> io::Result<()> {
        let page = self.options.page;
        let copy = |buf: &mut [u8], at: u64, bytes: &[u8]| {
            let start = offset.max(at);
            let end = (offset + buf.len() as u64).min(at + bytes.len() as u64);
            if start < end {
                buf[(start - offset) as usize..(end - offset) as usize]
                    .copy_from_slice(&bytes[(start - at) as usize..(end - at) as usize]);
            }
        };
        let mut p = first;
        let mut kept = self.kept();
        while p <= last {
            kept.reads += 1;
            let now = kept.reads;
            if let Some((bytes, used)) = kept.pages.get_mut(&p) {
                *used = now;
                copy(buf, p * page, bytes);
                p += 1;
                continue;
            }
            if kept.fetching.contains(&p) {
                kept = self.landed.wait(kept).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let free =
                |kept: &Kept, n: u64| !kept.pages.contains_key(&n) && !kept.fetching.contains(&n);
            let mut q = p;
            while q < last && free(&kept, q + 1) {
                q += 1;
            }
            // Read-ahead goes on to pages nothing holds, short of the end kept.
            let (ahead, in_a_row) = kept.read_ahead(p, &self.options.ahead);
            let stop = (self.size.min(kept.end_from)).div_ceil(page);
            let mut r = q;
            while r < q + ahead && r + 1 < stop && free(&kept, r + 1) {
                r += 1;
            }
            // A page that runs into the end kept stops where it starts, and a run that starts in
            // it isn't fetched.
            let from = p * page;
            let to = ((r + 1) * page).min(self.size).min(kept.end_from);
            if to <= from {
                p = q + 1;
                continue;
            }
            kept.ran(Run {
                after: r + 1,
                ahead,
                in_a_row,
            });
            kept.fetching.extend(p..=r);
            drop(kept);
            let fetched = self.fetch(from, to);
            kept = self.kept();
            kept.fetching.retain(|f| !(p..=r).contains(f));
            self.landed.notify_all();
            let (bytes, _) = fetched?;
            copy(buf, from, &bytes);
            for (n, bytes) in (p..).zip(bytes.chunks(page as usize)) {
                kept.pages.insert(n, (bytes.into(), now));
            }
            let most = (self.options.pages / page).max(1) as usize;
            while kept.pages.len() > most {
                let Some(oldest) = (kept.pages.iter())
                    .min_by_key(|(_, (_, used))| *used)
                    .map(|(n, _)| *n)
                else {
                    break;
                };
                kept.pages.remove(&oldest);
            }
            p = q + 1;
        }
        Ok(())
    }
}

impl Bytes for Http {
    fn size(&self) -> io::Result<u64> {
        Ok(self.size)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let end = offset.checked_add(buf.len() as u64);
        if end.is_none_or(|end| end > self.size) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let end = offset + buf.len() as u64;
        if buf.is_empty() {
            return Ok(());
        }
        if let Some(whole) = &self.whole {
            return Bytes::read_at(whole.as_file(), offset, buf);
        }
        let kept = self.kept();
        if offset >= kept.end_from {
            let at = (offset - kept.end_from) as usize;
            buf.copy_from_slice(&kept.end[at..at + buf.len()]);
            return Ok(());
        }
        // The rest of a footer the first request didn't hold, or a read that reaches into the
        // end: it joins what is kept of the end, within its bound. What the pages kept hold of
        // it, from `offset` on, comes from them, and only the rest is fetched.
        let end_from = kept.end_from;
        if end >= end_from && kept.end.len() as u64 + (end_from - offset) <= self.options.end {
            let page = self.options.page;
            let mut bytes = Vec::new();
            let mut at = offset;
            while let Some((held, _)) = (at < end_from)
                .then(|| kept.pages.get(&(at / page)))
                .flatten()
            {
                let start = (at % page) as usize;
                let take = held
                    .len()
                    .saturating_sub(start)
                    .min((end_from - at) as usize);
                if take == 0 {
                    break;
                }
                bytes.extend_from_slice(&held[start..start + take]);
                at += take as u64;
            }
            drop(kept);
            if at < end_from {
                bytes.extend(self.fetch(at, end_from)?.0);
            }
            let mut kept = self.kept();
            let (head, rest) = buf.split_at_mut(bytes.len());
            head.copy_from_slice(&bytes);
            let at = (end_from - kept.end_from) as usize;
            rest.copy_from_slice(&kept.end[at..at + rest.len()]);
            // Unless another read joined bytes before the same end meanwhile.
            if kept.end_from == end_from {
                let mut joined = bytes;
                joined.extend_from_slice(&kept.end);
                (kept.end, kept.end_from) = (joined, offset);
            }
            return Ok(());
        }
        drop(kept);
        // Below the end kept, by pages. Another read may join the end meanwhile, and the pages
        // then stop lower: every byte at or past the end as it is at the last comes from it.
        let below = (end.min(end_from) - offset) as usize;
        let page = self.options.page;
        self.paged(
            offset,
            &mut buf[..below],
            offset / page,
            (offset + below as u64 - 1) / page,
        )?;
        let kept = self.kept();
        if end > kept.end_from {
            let cut = offset.max(kept.end_from);
            let at = (cut - kept.end_from) as usize;
            let rest = &mut buf[(cut - offset) as usize..];
            rest.copy_from_slice(&kept.end[at..at + rest.len()]);
        }
        Ok(())
    }
}

/// The reader's agent: timeouts and proxies as `options` say, redirects followed and kept, no
/// compression asked for, and TLS through rustls over ring with the system's certificates.
fn agent(options: &Options) -> ureq::Agent {
    let mut config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(5)
        .save_redirect_history(true)
        .accept_encoding("")
        .user_agent(concat!("tickwave-viewer/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(options.connect))
        .timeout_recv_response(Some(options.answer))
        .timeout_per_read(Some(options.read))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(ring()))
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        );
    if !options.proxies {
        config = config.proxy(None);
    }
    config.build().into()
}

/// The sidecar at `url` and the files it includes, each at the same address with its name in
/// place of the sidecar's: each read whole, together no more than a sidecar holds
/// (`MAX_BUNDLE`), as a local sidecar's files are read.
pub fn sidecar(url: &str, options: &Options) -> Result<Sidecar, HttpError> {
    let uri: Uri = url.parse().map_err(|_| HttpError::Refused {
        name: url.to_owned(),
        why: "isn't an address".into(),
    })?;
    let name = name_of(&uri).unwrap_or_else(|| url.to_owned());
    let agent = agent(options);
    let mut left = MAX_BUNDLE as u64;
    let mut whole = |url: &str, name: &str| -> Result<String, HttpError> {
        let refused = |why: String| HttpError::Refused {
            name: name.to_owned(),
            why,
        };
        let host = uri.host().unwrap_or("the server");
        let mut res = (agent.get(url).call()).map_err(|e| unanswered(e, name, host))?;
        if res.get_redirect_history().is_some_and(downgraded) {
            return Err(refused("a redirect took it from https to http".into()));
        }
        let status = res.status().as_u16();
        if status != 200 {
            return Err(HttpError::Status {
                url: url.to_owned(),
                status,
            });
        }
        let mut bytes = Vec::new();
        (res.body_mut().as_reader().take(left + 1))
            .read_to_end(&mut bytes)
            .map_err(|e| HttpError::Network {
                name: name.to_owned(),
                host: uri.host().unwrap_or("the server").to_owned(),
                why: e.to_string(),
            })?;
        if bytes.len() as u64 > left {
            return Err(refused(format!(
                "the sidecar and its includes take more than the {} MiB a sidecar holds",
                MAX_BUNDLE >> 20
            )));
        }
        left -= bytes.len() as u64;
        String::from_utf8(bytes).map_err(|_| refused("isn't UTF-8 text".into()))
    };
    let hand = whole(url, &name)?;
    let mut files: Vec<(String, String)> = Vec::new();
    for include in annotations::include_order(&hand).unwrap_or_default() {
        check_name(&include).map_err(|why| HttpError::Refused {
            name: name.clone(),
            why,
        })?;
        if files.iter().any(|(n, _)| *n == include) {
            continue;
        }
        let text = whole(&beside(&uri, &include), &include)?;
        files.push((include, text));
    }
    Ok(Sidecar {
        path: PathBuf::from(&name),
        hand,
        files,
    })
}

/// A request to the file `name` at `host` that brought no answer it can use: none at all, from
/// a name not found to a timeout, or one it can't read.
fn unanswered(error: ureq::Error, name: &str, host: &str) -> HttpError {
    match error {
        ureq::Error::Io(_)
        | ureq::Error::Timeout(_)
        | ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::Tls(_)
        | ureq::Error::Rustls(_) => HttpError::Network {
            name: name.to_owned(),
            host: host.to_owned(),
            why: error.to_string(),
        },
        other => HttpError::Refused {
            name: name.to_owned(),
            why: format!("the server's answer can't be read ({other})"),
        },
    }
}

/// The address of the file `name` beside `uri`: its path's last part in place of `uri`'s, its
/// query and fragment dropped, the name percent-escaped where it has to be.
fn beside(uri: &Uri, name: &str) -> String {
    let path = uri.path();
    let folder = &path[..path.rfind('/').map_or(0, |at| at + 1)];
    let mut escaped = String::new();
    for b in name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                escaped.push(b as char)
            }
            other => escaped.push_str(&format!("%{other:02X}")),
        }
    }
    let scheme = uri.scheme_str().unwrap_or("https");
    let authority = uri.authority().map_or("", |a| a.as_str());
    format!("{scheme}://{authority}{folder}{escaped}")
}

/// rustls's cryptography over ring.
#[expect(
    deprecated,
    reason = "ring has no post-quantum key exchange; aws-lc-rs, which has, needs NASM to build on \
              Windows"
)]
fn ring() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Whether a redirect in `history` went from https to anything else.
fn downgraded(history: &[Uri]) -> bool {
    (history.windows(2))
        .any(|hop| hop[0].scheme_str() == Some("https") && hop[1].scheme_str() != Some("https"))
}

/// `res`'s header `name`, where it is text.
fn header_of(res: &Response<Body>, name: header::HeaderName) -> Option<String> {
    res.headers().get(name)?.to_str().ok().map(str::to_owned)
}

/// What `If-Range` may carry from `res`: a strong ETag, else Last-Modified.
fn validator(res: &Response<Body>) -> Option<String> {
    let etag = header_of(res, header::ETAG).filter(|e| !e.starts_with("W/"));
    etag.or_else(|| header_of(res, header::LAST_MODIFIED))
}

/// The name of the file at `url`, as the viewer says it: its address's last part, its escapes
/// undone, or the address itself where it has no last part.
pub fn name_of_address(url: &str) -> String {
    (url.parse::<Uri>().ok().as_ref())
        .and_then(name_of)
        .unwrap_or_else(|| url.to_owned())
}

/// The last part of `uri`'s path, its percent escapes undone, as the Open page names a file by
/// its address (web/src/wasm/bytes.ts); None where the path ends in `/`.
fn name_of(uri: &Uri) -> Option<String> {
    let last = uri.path().rsplit('/').next().filter(|l| !l.is_empty())?;
    let mut bytes = Vec::with_capacity(last.len());
    let mut rest = last.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b, tail) {
            (b'%', [h, l, more @ ..]) if hex(*h).is_some() && hex(*l).is_some() => {
                bytes.push((hex(*h)? * 16 + hex(*l)?) as u8);
                rest = more;
            }
            _ => {
                bytes.push(b);
                rest = tail;
            }
        }
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicU64;

    use escapement_tickwave_egui::view::{Answer, Cache, Query, Recording};

    use super::*;

    /// A request the test server took.
    #[derive(Clone, Debug, Default)]
    pub struct Asked {
        pub path: String,
        pub range: Option<String>,
        pub if_range: Option<String>,
    }

    /// What the test server answers: a head and a body, written as they are, or nothing while
    /// the connection is held.
    pub enum Reply {
        Answer {
            head: String,
            body: Vec<u8>,
        },
        Silent,
        /// A status line a byte every 300 ms, for 3 s.
        Trickle,
        /// A head, then a body 4 KiB every 50 ms.
        Dribble {
            head: String,
            body: Vec<u8>,
        },
    }

    /// A server on 127.0.0.1 at a port the system picks, answering each request as `answer`
    /// says, each on a connection of its own. It keeps what it was asked and counts the body
    /// bytes it sent.
    pub struct Server {
        pub base: String,
        pub asked: Arc<Mutex<Vec<Asked>>>,
        pub sent: Arc<AtomicU64>,
    }

    impl Server {
        pub fn url(&self, path: &str) -> String {
            format!("{}{path}", self.base)
        }

        pub fn asked(&self) -> Vec<Asked> {
            self.asked.lock().unwrap().clone()
        }

        /// Requests taken so far and body bytes sent.
        pub fn counts(&self) -> (usize, u64) {
            (
                self.asked.lock().unwrap().len(),
                self.sent.load(Ordering::SeqCst),
            )
        }
    }

    pub fn serve(answer: impl Fn(&Asked) -> Reply + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let sent = Arc::new(AtomicU64::new(0));
        let answer = Arc::new(answer);
        let (log, count) = (Arc::clone(&asked), Arc::clone(&sent));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (answer, log, count) =
                    (Arc::clone(&answer), Arc::clone(&log), Arc::clone(&count));
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut request = Asked::default();
                    let mut line = String::new();
                    let mut first = true;
                    loop {
                        line.clear();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let text = line.trim_end();
                        if text.is_empty() {
                            break;
                        }
                        if first {
                            request.path = text.split(' ').nth(1).unwrap_or_default().to_owned();
                            first = false;
                        } else if let Some((name, value)) = text.split_once(':') {
                            let value = Some(value.trim().to_owned());
                            match name.to_ascii_lowercase().as_str() {
                                "range" => request.range = value,
                                "if-range" => request.if_range = value,
                                _ => {}
                            }
                        }
                    }
                    log.lock().unwrap().push(request.clone());
                    match answer(&request) {
                        Reply::Answer { head, body } => {
                            count.fetch_add(body.len() as u64, Ordering::SeqCst);
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(&body);
                            let _ = stream.flush();
                        }
                        Reply::Silent => std::thread::sleep(Duration::from_secs(3)),
                        Reply::Dribble { head, body } => {
                            let _ = stream.write_all(head.as_bytes());
                            for chunk in body.chunks(4096) {
                                count.fetch_add(chunk.len() as u64, Ordering::SeqCst);
                                if stream.write_all(chunk).is_err() {
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(50));
                            }
                        }
                        Reply::Trickle => {
                            for b in b"HTTP/1.1 200 OK" {
                                if stream.write_all(&[*b]).is_err() {
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(300));
                            }
                        }
                    }
                });
            }
        });
        Server { base, asked, sent }
    }

    /// A head of `status` with `headers`, then the connection closed after the body.
    pub fn head(status: &str, headers: &[(&str, String)]) -> String {
        let mut out = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
        for (name, value) in headers {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
        out + "\r\n"
    }

    /// The bytes `range` asks of a file `size` long: `bytes=-n` or `bytes=a-b`, as the reader asks.
    pub fn asked_for(range: &str, size: u64) -> Option<(u64, u64)> {
        let spec = range.strip_prefix("bytes=")?;
        let (a, b) = spec.split_once('-')?;
        if a.is_empty() {
            let n: u64 = b.parse().ok()?;
            return (size > 0).then(|| (size.saturating_sub(n), size - 1));
        }
        let (a, b): (u64, u64) = (a.parse().ok()?, b.parse().ok()?);
        (a <= b && a < size).then(|| (a, b.min(size - 1)))
    }

    /// `file`'s answer to `asked` from a server that keeps to RFC 9110: a 206 for the range,
    /// with `etag`, or the whole file where `If-Range` names another version.
    pub fn ranged(file: &[u8], asked: &Asked, etag: &str) -> Reply {
        let size = file.len() as u64;
        let tagged = ("ETag", etag.to_owned());
        let whole = || Reply::Answer {
            head: head(
                "200 OK",
                &[("Content-Length", size.to_string()), tagged.clone()],
            ),
            body: file.to_vec(),
        };
        if asked.if_range.as_deref().is_some_and(|v| v != etag) {
            return whole();
        }
        let Some(range) = &asked.range else {
            return whole();
        };
        match asked_for(range, size) {
            Some((a, b)) => Reply::Answer {
                head: head(
                    "206 Partial Content",
                    &[
                        ("Content-Range", format!("bytes {a}-{b}/{size}")),
                        ("Content-Length", (b + 1 - a).to_string()),
                        tagged,
                    ],
                ),
                body: file[a as usize..=b as usize].to_vec(),
            },
            None => Reply::Answer {
                head: head(
                    "416 Range Not Satisfiable",
                    &[
                        ("Content-Range", format!("bytes */{size}")),
                        ("Content-Length", "0".into()),
                    ],
                ),
                body: Vec::new(),
            },
        }
    }

    /// Bytes no two runs of which repeat soon: `n` of them.
    pub fn noise(n: usize) -> Vec<u8> {
        let mut x = 0x2545_f491_4f6c_dd1du64;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect()
    }

    /// The reader's own options, but for spools in `spools`, timeouts of a second, and no
    /// proxy from the environment.
    pub fn options(spools: &std::path::Path) -> Options {
        Options {
            connect: Duration::from_secs(1),
            answer: Duration::from_secs(1),
            read: Duration::from_secs(1),
            proxies: false,
            ..Options::new(spools.to_owned())
        }
    }

    pub fn open(url: &str, options: Options) -> Result<Http, HttpError> {
        Http::open(url, options, &AtomicBool::new(false), &mut |_, _| {})
    }

    fn read(http: &Http, from: u64, len: usize) -> io::Result<Vec<u8>> {
        let mut out = vec![0; len];
        http.read_at(from, &mut out)?;
        Ok(out)
    }

    /// An open's error, in words.
    fn refusal(result: Result<Http, HttpError>) -> String {
        match result {
            Ok(_) => panic!("opened"),
            Err(e) => e.to_string(),
        }
    }

    #[test]
    fn a_content_range_is_read_strictly() {
        let part = |first, last, total| Some(ContentRange::Part { first, last, total });
        assert_eq!(content_range("bytes 0-99/100"), part(0, 99, 100));
        assert_eq!(content_range("bytes 5-5/6"), part(5, 5, 6));
        assert_eq!(
            content_range("bytes 007-9/10"),
            part(7, 9, 10),
            "leading zeros"
        );
        assert_eq!(
            content_range("bytes 0-9007199254740991/9007199254740992"),
            part(0, (1 << 53) - 1, 1 << 53)
        );
        assert_eq!(
            content_range("bytes */4700"),
            Some(ContentRange::Unsatisfied { total: 4700 })
        );
        assert_eq!(
            content_range("bytes */0"),
            Some(ContentRange::Unsatisfied { total: 0 })
        );
        for hostile in [
            "",
            "bytes",
            "bytes ",
            "bytes 0-99",
            "bytes 0-99/",
            "bytes -99/100",
            "bytes 0-/100",
            "bytes 0-99/*",
            "bytes */",
            "bytes */-1",
            "bytes */+1",
            "bytes +0-99/100",
            "bytes 0-+99/100",
            "bytes 0-99/+100",
            "bytes -0-99/100",
            "bytes 0 -99/100",
            "bytes 0- 99/100",
            "bytes 0-99 /100",
            "bytes 0-99/ 100",
            " bytes 0-99/100",
            "bytes  0-99/100",
            "bytes 0-99/100 ",
            "bytes 0-99/100\0",
            "bytes 0-99/100x",
            "bytes 0-99/100/100",
            "bytes 0-99-100/200",
            "Bytes 0-99/100",
            "items 0-99/100",
            "bytes=0-99/100",
            "bytes 0x0-99/100",
            "bytes 1e2-99/100",
            "bytes ٠-٩/١٠",
            "bytes 99-0/100",
            "bytes 0-100/100",
            "bytes 100-100/100",
            "bytes 0-0/0",
            "bytes 0-9/9007199254740993",
            "bytes */9007199254740993",
            "bytes 0-1/123456789012345678901",
            "bytes 123456789012345678901-1/2",
            "bytes 0-18446744073709551616/18446744073709551617",
            "bytes 0-99/100,0-99/100",
        ] {
            assert_eq!(content_range(hostile), None, "{hostile:?}");
        }
    }

    const TAG: &str = "\"v1\"";

    /// A server keeping to RFC 9110 serving `file` at /f.tickwave, with the ETag `TAG`.
    fn honest(file: Vec<u8>) -> Server {
        serve(move |asked| ranged(&file, asked, TAG))
    }

    /// The ranges the server was asked for, in order.
    fn ranges(server: &Server) -> Vec<String> {
        (server.asked().into_iter())
            .map(|a| a.range.unwrap_or_default())
            .collect()
    }

    /// The first request asks for the file's last 32 KiB, which gives its size; a read is served
    /// from what was kept or by pages, every byte as the file holds it; every later request
    /// carries `If-Range` with the first answer's ETag.
    #[test]
    fn an_honest_server_answers_every_read_as_the_file_holds() {
        let file = noise((1 << 20) + 12_345);
        let len = file.len() as u64;
        let server = honest(file.clone());
        let spools = tempfile::tempdir().unwrap();
        let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
        assert_eq!(http.size().unwrap(), len);
        assert_eq!(http.name(), "f.tickwave");
        assert_eq!(http.url(), server.url("/f.tickwave"));
        assert_eq!(ranges(&server), ["bytes=-32768"]);
        assert_eq!(server.asked()[0].if_range, None);
        for (from, n) in [
            (0, 8),
            (100_000, 70_000),
            (len - 10, 10),
            (len - 40_000, 100),
            (len - 1, 1),
        ] {
            let got = read(&http, from, n).unwrap();
            assert!(
                got == file[from as usize..from as usize + n],
                "{from} + {n}"
            );
        }
        let asked = server.asked();
        assert_eq!(
            ranges(&server),
            [
                "bytes=-32768",
                "bytes=0-65535",
                "bytes=65536-196607",
                "bytes=983040-1028152"
            ]
        );
        assert!(
            asked[1..]
                .iter()
                .all(|a| a.if_range.as_deref() == Some(TAG)),
            "{asked:?}"
        );
        let counts = server.counts();
        read(&http, 120_000, 1000).unwrap();
        read(&http, 3, 5).unwrap();
        assert_eq!(server.counts(), counts, "read again from the pages kept");
    }

    /// A read that reaches into the end kept fetches the bytes before it, which join the end,
    /// as the rest of a footer longer than the first request joins it; past the end's bound, a
    /// read goes through pages.
    #[test]
    fn the_rest_of_a_footer_joins_the_end_kept() {
        let file = noise(300_000);
        let len = file.len() as u64;
        let server = honest(file.clone());
        let spools = tempfile::tempdir().unwrap();
        let options = Options {
            end: 64 << 10,
            ..options(spools.path())
        };
        let http = open(&server.url("/f.tickwave"), options).unwrap();
        let tail = len - 32_768;
        assert!(
            read(&http, len - 40_000, 10_000).unwrap()
                == file[len as usize - 40_000..len as usize - 30_000]
        );
        assert_eq!(
            ranges(&server)[1],
            format!("bytes={}-{}", len - 40_000, tail - 1)
        );
        let counts = server.counts();
        assert!(
            read(&http, len - 39_000, 100).unwrap()
                == file[len as usize - 39_000..len as usize - 38_900]
        );
        assert_eq!(server.counts(), counts, "joined");
        // 40,000 kept and 60,000 more would pass the 64 KiB bound: pages instead.
        let (from, n) = (len - 100_000, 70_000);
        assert!(read(&http, from, n).unwrap() == file[from as usize..(from as usize + n)]);
        // Pages 3 and 4, up to the end kept, from which the rest comes.
        assert_eq!(ranges(&server)[2], "bytes=196608-259999");
    }

    /// A read that joins the end takes what the pages kept hold of it from them: a cut-off file
    /// whose first page reaches past where its last records start fetches only the bytes from
    /// that page's end, and one whose first page holds them all fetches nothing more.
    #[test]
    fn a_join_takes_the_bytes_the_pages_kept_hold() {
        for (len, from, asked) in [
            (123_982u64, 54_148u64, Some("bytes=65536-91213")),
            (74_766, 36_553, None),
        ] {
            let file = noise(len as usize);
            let server = honest(file.clone());
            let spools = tempfile::tempdir().unwrap();
            let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
            read(&http, 0, 8).unwrap();
            let before = server.asked().len();
            let n = (len - from) as usize;
            assert!(
                read(&http, from, n).unwrap() == file[from as usize..],
                "{len}"
            );
            let after = ranges(&server)[before..].to_vec();
            assert_eq!(after, asked.into_iter().collect::<Vec<_>>(), "{len}");
            let counts = server.counts();
            assert!(
                read(&http, from, n).unwrap() == file[from as usize..],
                "{len}"
            );
            assert_eq!(server.counts(), counts, "{len}: joined");
        }
    }

    /// Two reads that reach into the end at once each get their bytes, whichever lands first;
    /// the end kept takes one of them.
    #[test]
    fn two_reads_joining_the_end_at_once_each_get_their_bytes() {
        let file = noise(300_000);
        let len = file.len();
        let server = {
            let file = file.clone();
            serve(move |asked| {
                // The farther read lands last.
                let wait = match asked.range.as_deref() {
                    Some(r) if r.starts_with(&format!("bytes={}-", len - 40_000)) => 400,
                    Some(r) if r.starts_with(&format!("bytes={}-", len - 35_000)) => 100,
                    _ => 0,
                };
                std::thread::sleep(Duration::from_millis(wait));
                ranged(&file, asked, TAG)
            })
        };
        let spools = tempfile::tempdir().unwrap();
        let http = Arc::new(open(&server.url("/f.tickwave"), options(spools.path())).unwrap());
        let readers: Vec<_> = [(len - 40_000, 10_000), (len - 35_000, 5_000)]
            .into_iter()
            .map(|(from, n)| {
                let http = Arc::clone(&http);
                std::thread::spawn(move || (from, read(&http, from as u64, n).unwrap()))
            })
            .collect();
        for r in readers {
            let (from, got) = r.join().unwrap();
            assert!(got == file[from..from + got.len()], "{from}");
        }
        assert!(read(&http, len as u64 - 35_000, 35_000).unwrap() == file[len - 35_000..]);
    }

    /// `file` served honestly, each request whose range starts with one of `slow`'s keys held
    /// that many milliseconds first.
    fn delayed(file: Vec<u8>, slow: Vec<(String, u64)>) -> Server {
        serve(move |asked| {
            let range = asked.range.as_deref().unwrap_or_default();
            if let Some((_, wait)) = slow.iter().find(|(key, _)| range.starts_with(key.as_str())) {
                std::thread::sleep(Duration::from_millis(*wait));
            }
            ranged(&file, asked, TAG)
        })
    }

    /// `options`, but waiting 5 s for an answer and for each read: longer than `delayed`'s
    /// servers hold one.
    fn patient(spools: &std::path::Path) -> Options {
        Options {
            answer: Duration::from_secs(5),
            read: Duration::from_secs(5),
            ..options(spools)
        }
    }

    /// `read`s of `http` started `after` milliseconds from now, each on a thread of its own, and
    /// what each gave, in order.
    fn at_once(http: &Arc<Http>, reads: &[(u64, u64, usize)]) -> Vec<io::Result<Vec<u8>>> {
        let threads: Vec<_> = (reads.iter())
            .map(|&(after, from, n)| {
                let http = Arc::clone(http);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(after));
                    read(&http, from, n)
                })
            })
            .collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    }

    /// A paged read that reaches into the end, split where the end started when it began, gets
    /// every byte though another read joins the end while it waits on a page: the pages it then
    /// fetches stop at the new end, and the rest comes from the end.
    #[test]
    fn a_paged_read_gets_every_byte_though_a_join_lands_meanwhile() {
        let file = noise(300_000);
        let len = file.len() as u64;
        let e1 = len - 32_768;
        // D fetches page 2 slowly; B joins from 245,000, landing while A waits on page 2.
        let server = delayed(
            file.clone(),
            vec![
                ("bytes=131072-".into(), 1000),
                ("bytes=245000-".into(), 300),
            ],
        );
        let spools = tempfile::tempdir().unwrap();
        let options = Options {
            end: 64 << 10,
            ..patient(spools.path())
        };
        let http = Arc::new(open(&server.url("/f.tickwave"), options).unwrap());
        let (a, n) = (150_000, 125_000);
        assert!(a + n as u64 > e1, "A reaches into the end");
        let got = at_once(
            &http,
            &[(0, 140_000, 10), (0, 245_000, 25_000), (100, a, n)],
        );
        for ((from, n), got) in [(140_000, 10), (245_000, 25_000), (a, n)]
            .into_iter()
            .zip(got)
        {
            assert!(
                got.unwrap() == file[from as usize..from as usize + n],
                "{from} + {n}"
            );
        }
        assert!(read(&http, 196_608, 100).unwrap() == file[196_608..196_708]);
    }

    /// The same where the join reaches the file's start: a page run whose start is at or past
    /// the end's is fetched not at all, and its bytes come from the end.
    #[test]
    fn a_page_run_past_an_end_joined_to_the_start_is_not_fetched() {
        let file = noise(100_000);
        let server = delayed(
            file.clone(),
            vec![
                ("bytes=0-65535".into(), 1000),
                ("bytes=0-67231".into(), 300),
            ],
        );
        let spools = tempfile::tempdir().unwrap();
        let http = Arc::new(open(&server.url("/f.tickwave"), patient(spools.path())).unwrap());
        let got = at_once(&http, &[(0, 10, 10), (0, 0, 70_000), (100, 60_000, 6_000)]);
        for ((from, n), got) in [(10, 10), (0, 70_000), (60_000, 6_000)]
            .into_iter()
            .zip(got)
        {
            assert!(got.unwrap() == file[from..from + n], "{from} + {n}");
        }
        let asked = ranges(&server);
        assert!(
            !asked.iter().any(|r| r.starts_with("bytes=65536-")),
            "{asked:?}"
        );
    }

    /// The missing pages a read needs, in a row, are one request; a page kept breaks the row.
    #[test]
    fn missing_pages_in_a_row_are_one_request() {
        let file = noise(600_000);
        let server = honest(file.clone());
        let spools = tempfile::tempdir().unwrap();
        let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
        read(&http, 70_000, 10).unwrap();
        let (from, n) = (10, 4 * 65_536 - 20);
        assert!(read(&http, from, n).unwrap() == file[from as usize..from as usize + n]);
        assert_eq!(
            ranges(&server)[1..],
            ["bytes=65536-131071", "bytes=0-65535", "bytes=131072-262143"]
        );
    }

    /// Reads that carry on one from another read ahead from the second that does, 4 pages and
    /// then 8, short of the end kept; reads scattered over the file, or carrying on only once,
    /// fetch only their pages.
    #[test]
    fn only_reads_that_carry_on_read_ahead() {
        let file = noise(4 << 20);
        let server = honest(file);
        let spools = tempfile::tempdir().unwrap();
        let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
        let page = |n: u64| read(&http, n * 65_536, 1).unwrap();
        let fetched = |server: &Server, from: usize| ranges(server)[from..].to_vec();
        for n in [40, 3, 21, 9, 30, 14, 4, 50] {
            page(n);
        }
        let pages = |list: &[u64]| {
            (list.iter())
                .map(|n| format!("bytes={}-{}", n * 65_536, n * 65_536 + 65_535))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            fetched(&server, 1),
            pages(&[40, 3, 21, 9, 30, 14, 4, 50]),
            "scattered"
        );
        let before = server.asked().len();
        for n in 51..=60 {
            page(n);
        }
        let span = |a: u64, b: u64| format!("bytes={}-{}", a * 65_536, (b + 1) * 65_536 - 1);
        // 51 carries on from 50 once, and reads only itself; 52 carries on a second time and
        // reads 4 more; 57 reads 8 more, up to where the end kept starts.
        let end_from = (4 << 20) - 32_768;
        assert_eq!(
            fetched(&server, before),
            [
                span(51, 51),
                span(52, 56),
                format!("bytes={}-{}", 57 * 65_536, end_from - 1)
            ],
            "carrying on"
        );
    }

    /// Pages are kept to their bound, the least recently read going first.
    #[test]
    fn pages_are_kept_to_their_bound_the_least_recently_read_going_first() {
        let file = noise(600_000);
        let server = honest(file);
        let spools = tempfile::tempdir().unwrap();
        let options = Options {
            pages: 2 * 65_536,
            ahead: 0..=0,
            ..options(spools.path())
        };
        let http = open(&server.url("/f.tickwave"), options).unwrap();
        let page = |n: u64| read(&http, n * 65_536, 1).unwrap();
        page(0);
        page(1);
        page(0);
        page(2);
        let counts = server.counts().0;
        page(0);
        page(2);
        assert_eq!(server.counts().0, counts, "0 and 2 kept");
        page(1);
        assert_eq!(server.counts().0, counts + 1, "1 went");
    }

    /// A page another read is fetching is waited for, not asked for again.
    #[test]
    fn a_page_another_read_is_fetching_is_waited_for() {
        let file = noise(600_000);
        let server = serve(move |asked| {
            if asked.range.as_deref() != Some("bytes=-32768") {
                std::thread::sleep(Duration::from_millis(300));
            }
            ranged(&file, asked, TAG)
        });
        let spools = tempfile::tempdir().unwrap();
        let http = Arc::new(open(&server.url("/f.tickwave"), options(spools.path())).unwrap());
        let readers: Vec<_> = (0..4)
            .map(|i| {
                let http = Arc::clone(&http);
                std::thread::spawn(move || read(&http, 100 + i, 10).unwrap())
            })
            .collect();
        for r in readers {
            r.join().unwrap();
        }
        assert_eq!(ranges(&server), ["bytes=-32768", "bytes=0-65535"]);
    }

    /// A server that ignores Range sends the whole file, which goes to a spool file of the
    /// viewer's and serves every read, until the reader goes. Past the bound it is refused:
    /// before its body is read where it states its length, else as it passes the bound.
    /// Progress hears it, and Stop stops it, leaving no spool file.
    #[test]
    fn a_server_that_ignores_range_sends_the_file_whole_to_a_spool() {
        let file = noise(200_000);
        let len = file.len();
        let stated = Arc::new(AtomicBool::new(true));
        let server = {
            let (file, stated) = (file.clone(), Arc::clone(&stated));
            serve(move |_| {
                let length = [("Content-Length", file.len().to_string())];
                let headers: &[(&str, String)] = if stated.load(Ordering::SeqCst) {
                    &length
                } else {
                    &[]
                };
                Reply::Answer {
                    head: head("200 OK", headers),
                    body: file.clone(),
                }
            })
        };
        let url = server.url("/f.tickwave");
        let spools = tempfile::tempdir().unwrap();
        let spooled = || std::fs::read_dir(spools.path()).unwrap().count();
        let mut heard = Vec::new();
        let http = Http::open(
            &url,
            options(spools.path()),
            &AtomicBool::new(false),
            &mut |got, of| heard.push((got, of)),
        )
        .unwrap();
        assert_eq!(heard.last(), Some(&(len as u64, Some(len as u64))));
        assert!(heard.windows(2).all(|w| w[0].0 < w[1].0), "{heard:?}");
        assert_eq!(http.size().unwrap(), len as u64);
        for (from, n) in [(0, 8), (150_000, 50_000), (len - 1, 1)] {
            assert!(read(&http, from as u64, n).unwrap() == file[from..from + n]);
        }
        assert_eq!(server.counts().0, 1, "one request");
        assert_eq!(spooled(), 1);
        assert!(std::fs::read_dir(spools.path()).unwrap().all(|e| {
            e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(spool::PREFIX)
        }));
        drop(http);
        assert_eq!(spooled(), 0, "removed with the reader");
        let small = || Options {
            whole: len as u64 - 1,
            ..options(spools.path())
        };
        let words = "f.tickwave: the server sends the whole file, which takes more than the 0 MiB the \
                     viewer keeps: download it and open it from there";
        let mut heard = 0;
        let stated_too_large = Http::open(&url, small(), &AtomicBool::new(false), &mut |_, _| {
            heard += 1
        });
        assert_eq!(refusal(stated_too_large), words, "stated");
        assert_eq!(heard, 0, "refused before its body is read");
        stated.store(false, Ordering::SeqCst);
        assert_eq!(refusal(open(&url, small())), words, "not stated");
        assert_eq!(spooled(), 0);
        let stopped = Http::open(
            &url,
            options(spools.path()),
            &AtomicBool::new(true),
            &mut |_, _| {},
        );
        assert!(matches!(stopped, Err(HttpError::Stopped)));
        assert_eq!(spooled(), 0);
    }

    /// `file` served honestly but where `bend` changes the answer to the request it takes.
    fn bent(
        file: Vec<u8>,
        bend: impl Fn(&Asked, String, Vec<u8>) -> Reply + Send + Sync + 'static,
    ) -> Server {
        serve(move |asked| match ranged(&file, asked, TAG) {
            Reply::Answer { head, body } => bend(asked, head, body),
            silent => silent,
        })
    }

    /// The head of an honest 206 for `a..=b` of `size`, with other headers in place of its own.
    fn part(headers: &[(&str, String)]) -> String {
        head("206 Partial Content", headers)
    }

    fn is_tail(asked: &Asked) -> bool {
        asked.range.as_deref() == Some("bytes=-32768")
    }

    /// A 206 must say which bytes it holds: without a Content-Range, or with one that doesn't
    /// parse, it is refused.
    #[test]
    fn a_206_without_its_range_is_refused() {
        let spools = tempfile::tempdir().unwrap();
        let server = bent(noise(1000), |_, _, body| Reply::Answer {
            head: part(&[("Content-Length", body.len().to_string())]),
            body,
        });
        assert_eq!(
            refusal(open(&server.url("/f.tickwave"), options(spools.path()))),
            "f.tickwave: the server's answer says no range"
        );
        let server = bent(noise(1000), |_, _, body| Reply::Answer {
            head: part(&[
                ("Content-Range", "bytes 0-999/+1000".into()),
                ("Content-Length", body.len().to_string()),
            ]),
            body,
        });
        assert_eq!(
            refusal(open(&server.url("/f.tickwave"), options(spools.path()))),
            "f.tickwave: the server's answer says the range \"bytes 0-999/+1000\""
        );
    }

    /// A 206 for bytes other than those asked for is refused: another start or end of the
    /// file's end, another start or end of a page.
    #[test]
    fn a_range_for_other_bytes_is_refused() {
        let spools = tempfile::tempdir().unwrap();
        let tail = |range: &'static str| {
            bent(noise(1000), move |_, _, body| Reply::Answer {
                head: part(&[
                    ("Content-Range", range.into()),
                    ("Content-Length", "999".into()),
                ]),
                body: body[1..].to_vec(),
            })
        };
        for (range, said) in [
            (
                "bytes 1-999/1000",
                "f.tickwave: asked for the last 32768 bytes, got bytes 1-999/1000",
            ),
            (
                "bytes 0-998/1000",
                "f.tickwave: asked for the last 32768 bytes, got bytes 0-998/1000",
            ),
        ] {
            let server = tail(range);
            assert_eq!(
                refusal(open(&server.url("/f.tickwave"), options(spools.path()))),
                said
            );
        }
        let file = noise(200_000);
        for (range, said) in [
            (
                "bytes 1-65535/200000",
                "asked for bytes 0 to 65535, got bytes 1-65535/200000",
            ),
            (
                "bytes 0-65534/200000",
                "asked for bytes 0 to 65535, got bytes 0-65534/200000",
            ),
        ] {
            let server = bent(file.clone(), move |asked, head, body| {
                if is_tail(asked) {
                    return Reply::Answer { head, body };
                }
                let length = range
                    .split(['-', '/'])
                    .nth(1)
                    .unwrap()
                    .parse::<usize>()
                    .unwrap()
                    + 1
                    - range[6..]
                        .split('-')
                        .next()
                        .unwrap()
                        .parse::<usize>()
                        .unwrap();
                Reply::Answer {
                    head: part(&[
                        ("Content-Range", range.into()),
                        ("Content-Length", length.to_string()),
                    ]),
                    body: body[..length].to_vec(),
                }
            });
            let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
            let err = read(&http, 0, 8).unwrap_err();
            assert_eq!(err.to_string(), format!("f.tickwave: {said}"));
        }
    }

    /// A body shorter than its range is refused, and so is one longer, whether its length is
    /// stated or the connection's close ends it; the reader reads one byte past what it asked
    /// for, and no further.
    #[test]
    fn a_body_shorter_or_longer_than_its_range_is_refused() {
        let spools = tempfile::tempdir().unwrap();
        type Change = fn(Vec<u8>) -> (Option<usize>, Vec<u8>);
        let cases: [(&str, Change); 3] = [
            ("asked for 1000 bytes, got 900", |b| {
                (Some(900), b[..900].to_vec())
            }),
            ("asked for 1000 bytes, got more", |b| {
                (Some(1005), [b, vec![0; 5]].concat())
            }),
            ("asked for 1000 bytes, got more", |b| {
                (None, [b, vec![0; 5]].concat())
            }),
        ];
        for (said, change) in cases {
            let server = bent(noise(1000), move |_, _, body| {
                let (length, body) = change(body);
                let mut headers = vec![("Content-Range", "bytes 0-999/1000".to_owned())];
                headers.extend(length.map(|l| ("Content-Length", l.to_string())));
                Reply::Answer {
                    head: part(&headers),
                    body,
                }
            });
            assert_eq!(
                refusal(open(&server.url("/f.tickwave"), options(spools.path()))),
                format!("f.tickwave: {said}")
            );
        }
    }

    /// `If-Range` carries a strong ETag, else Last-Modified, never a weak ETag, which RFC 9110
    /// forbids there.
    #[test]
    fn if_range_carries_a_strong_validator_only() {
        let spools = tempfile::tempdir().unwrap();
        let date = "Wed, 09 Dec 2026 10:00:00 GMT";
        for (etag, said) in [("\"s\"", "\"s\""), ("W/\"w\"", date)] {
            let file = noise(100_000);
            let server = serve(move |asked| {
                // What the reader sends is what's checked here, not what the server makes of it.
                let asked = Asked {
                    if_range: None,
                    ..asked.clone()
                };
                match ranged(&file, &asked, etag) {
                    Reply::Answer { head, body } => Reply::Answer {
                        head: head
                            .replace("\r\n\r\n", &format!("\r\nLast-Modified: {date}\r\n\r\n")),
                        body,
                    },
                    silent => silent,
                }
            });
            let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
            read(&http, 0, 8).unwrap();
            assert_eq!(server.asked()[1].if_range.as_deref(), Some(said), "{etag}");
        }
    }

    /// A file replaced on the server while it is read is refused: by its size where the server
    /// sent no validator, and by the 200 its `If-Range` brings back where it did.
    #[test]
    fn a_file_replaced_while_it_is_read_is_refused() {
        let spools = tempfile::tempdir().unwrap();
        let (old, new) = (noise(200_000), noise(210_000));
        let by_size = {
            let (old, new) = (old.clone(), new.clone());
            serve(move |asked| {
                let mut asked = asked.clone();
                asked.if_range = None;
                let (file, tag) = if is_tail(&asked) {
                    (&old, "")
                } else {
                    (&new, "")
                };
                match ranged(file, &asked, tag) {
                    Reply::Answer { head, body } => Reply::Answer {
                        head: head.replace("ETag: \r\n", ""),
                        body,
                    },
                    silent => silent,
                }
            })
        };
        let http = open(&by_size.url("/f.tickwave"), options(spools.path())).unwrap();
        assert!(http.versions().known.is_empty());
        let err = read(&http, 0, 8).unwrap_err();
        assert_eq!(
            err.to_string(),
            "f.tickwave changed on the server while it was read: open it again"
        );
        let by_tag = serve(move |asked| {
            if is_tail(asked) {
                ranged(&old, asked, TAG)
            } else {
                ranged(&new, asked, "\"v2\"")
            }
        });
        let http = open(&by_tag.url("/f.tickwave"), options(spools.path())).unwrap();
        let err = read(&http, 0, 8).unwrap_err();
        assert_eq!(
            err.to_string(),
            "f.tickwave changed on the server while it was read: open it again"
        );
        assert_eq!(by_tag.asked()[1].if_range.as_deref(), Some(TAG));
    }

    /// A server that answers as RFC 9110 says with the file and the ETag `now` holds.
    fn publishing(now: &Arc<Mutex<(Vec<u8>, &'static str)>>) -> Server {
        let now = Arc::clone(now);
        serve(move |asked| {
            let (file, tag) = &*now.lock().unwrap();
            ranged(file, asked, tag)
        })
    }

    /// A site published again gives an unchanged file another ETag. The file's end is asked for
    /// once, and either version is then read on.
    #[test]
    fn a_file_published_again_as_it_was_is_read_on() {
        let file = noise(400_000);
        let spools = tempfile::tempdir().unwrap();
        let now = Arc::new(Mutex::new((file.clone(), TAG)));
        let server = publishing(&now);
        let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
        now.lock().unwrap().1 = "\"v2\"";
        assert_eq!(read(&http, 0, 8).unwrap(), file[..8]);
        assert_eq!(read(&http, 200_000, 8).unwrap(), file[200_000..200_008]);
        now.lock().unwrap().1 = TAG;
        assert_eq!(read(&http, 100_000, 8).unwrap(), file[100_000..100_008]);
        let asked: Vec<_> = (server.asked().into_iter())
            .map(|a| (a.range.unwrap(), a.if_range))
            .collect();
        let asked: Vec<_> = (asked.iter())
            .map(|(range, tag)| (range.as_str(), tag.as_deref()))
            .collect();
        assert_eq!(
            asked,
            [
                ("bytes=-32768", None),
                ("bytes=0-65535", Some(TAG)),
                ("bytes=367232-399999", None),
                ("bytes=0-65535", Some("\"v2\"")),
                ("bytes=196608-262143", Some("\"v2\"")),
                ("bytes=65536-131071", Some("\"v2\"")),
                ("bytes=65536-131071", Some(TAG)),
            ]
        );
    }

    /// Reads that meet the new version at once ask for the file's end once between them.
    #[test]
    fn reads_at_once_of_a_file_published_again_ask_for_its_end_once() {
        let file = noise(1_000_000);
        let spools = tempfile::tempdir().unwrap();
        let now = Arc::new(Mutex::new((file.clone(), TAG)));
        let server = publishing(&now);
        let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
        now.lock().unwrap().1 = "\"v2\"";
        let start = std::sync::Barrier::new(6);
        std::thread::scope(|scope| {
            for n in 0..6 {
                let (http, file, start) = (&http, &file, &start);
                scope.spawn(move || {
                    let from = n * 131_072;
                    start.wait();
                    assert_eq!(read(http, from, 8).unwrap(), file[from as usize..][..8]);
                });
            }
        });
        let ends = (ranges(&server).into_iter())
            .filter(|r| r == "bytes=967232-999999")
            .count();
        assert_eq!(ends, 1);
    }

    /// Another file of the same size is refused, its end asked for once however often it is read,
    /// and the first one read on once it is back.
    #[test]
    fn a_file_replaced_by_one_of_its_size_is_refused_by_its_end() {
        let file = noise(400_000);
        let mut other = file.clone();
        other[399_990] ^= 1;
        let spools = tempfile::tempdir().unwrap();
        let now = Arc::new(Mutex::new((file.clone(), TAG)));
        let server = publishing(&now);
        let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
        *now.lock().unwrap() = (other, "\"v2\"");
        for _ in 0..2 {
            assert_eq!(
                read(&http, 0, 8).unwrap_err().to_string(),
                "f.tickwave changed on the server while it was read: open it again"
            );
        }
        assert_eq!(
            ranges(&server),
            [
                "bytes=-32768",
                "bytes=0-65535",
                "bytes=367232-399999",
                "bytes=0-65535"
            ]
        );
        *now.lock().unwrap() = (file.clone(), TAG);
        assert_eq!(read(&http, 0, 8).unwrap(), file[..8]);
    }

    /// A redirect is followed, each request starting again from the address given, so a target
    /// that is signed and expires still works. A redirect from https to anything else is refused.
    #[test]
    fn a_redirect_is_followed_from_the_address_given_each_time() {
        let file = noise(200_000);
        let spools = tempfile::tempdir().unwrap();
        let server = serve(move |asked| {
            if asked.path == "/a.tickwave" {
                Reply::Answer {
                    head: head(
                        "302 Found",
                        &[
                            ("Location", "/b.tickwave".into()),
                            ("Content-Length", "0".into()),
                        ],
                    ),
                    body: Vec::new(),
                }
            } else {
                ranged(&file, asked, TAG)
            }
        });
        let http = open(&server.url("/a.tickwave"), options(spools.path())).unwrap();
        read(&http, 0, 8).unwrap();
        let paths: Vec<String> = server.asked().into_iter().map(|a| a.path).collect();
        assert_eq!(
            paths,
            ["/a.tickwave", "/b.tickwave", "/a.tickwave", "/b.tickwave"]
        );
        assert_eq!(http.name(), "a.tickwave");
        let uri = |u: &str| u.parse::<Uri>().unwrap();
        assert!(downgraded(&[uri("https://a.org/x"), uri("http://b.org/x")]));
        assert!(downgraded(&[
            uri("http://a.org/x"),
            uri("https://a.org/x"),
            uri("http://a.org/y")
        ]));
        assert!(!downgraded(&[
            uri("http://a.org/x"),
            uri("https://b.org/x")
        ]));
        assert!(!downgraded(&[
            uri("https://a.org/x"),
            uri("https://b.org/x")
        ]));
    }

    /// A 416 to the first request, GitHub Pages' answer for a file shorter than it, gives the
    /// file's size, and the file is read whole from its start; an empty file is read as empty. A
    /// 416 that says no size is the status.
    #[test]
    fn a_416_to_the_first_request_reads_the_file_whole_by_its_size() {
        let spools = tempfile::tempdir().unwrap();
        let pages = |file: Vec<u8>| {
            serve(move |asked| {
                if is_tail(asked) {
                    Reply::Answer {
                        head: head(
                            "416 Range Not Satisfiable",
                            &[
                                ("Content-Range", format!("bytes */{}", file.len())),
                                ("Content-Length", "0".into()),
                            ],
                        ),
                        body: Vec::new(),
                    }
                } else {
                    ranged(&file, asked, TAG)
                }
            })
        };
        let file = noise(1000);
        let server = pages(file.clone());
        let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
        assert_eq!(ranges(&server), ["bytes=-32768", "bytes=0-999"]);
        assert!(read(&http, 0, 1000).unwrap() == file);
        assert_eq!(server.counts().0, 2, "kept");
        assert_eq!(http.versions().known, [TAG]);
        // A 416 that says the file is longer than the first request: its end, as asked.
        let longer = noise(100_000);
        let server = pages(longer.clone());
        let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
        assert_eq!(ranges(&server), ["bytes=-32768", "bytes=67232-99999"]);
        assert!(read(&http, 70_000, 30_000).unwrap() == longer[70_000..]);
        assert_eq!(server.counts().0, 2, "kept");
        // A size past what any file holds asks for no more than the first request did.
        let huge = serve(|asked| {
            if is_tail(asked) {
                Reply::Answer {
                    head: head(
                        "416 Range Not Satisfiable",
                        &[
                            ("Content-Range", format!("bytes */{MOST}")),
                            ("Content-Length", "0".into()),
                        ],
                    ),
                    body: Vec::new(),
                }
            } else {
                ranged(&[], asked, TAG)
            }
        });
        let url = huge.url("/f.tickwave");
        assert_eq!(
            refusal(open(&url, options(spools.path()))),
            format!("{url}: HTTP 416")
        );
        assert_eq!(
            ranges(&huge)[1],
            format!("bytes={}-{}", MOST - 32_768, MOST - 1)
        );
        let empty = pages(Vec::new());
        let http = open(&empty.url("/f.tickwave"), options(spools.path())).unwrap();
        assert_eq!(http.size().unwrap(), 0);
        assert_eq!(empty.counts().0, 1);
        let bare = serve(|_| Reply::Answer {
            head: head(
                "416 Range Not Satisfiable",
                &[("Content-Length", "0".into())],
            ),
            body: Vec::new(),
        });
        let url = bare.url("/f.tickwave");
        assert_eq!(
            refusal(open(&url, options(spools.path()))),
            format!("{url}: HTTP 416")
        );
    }

    /// A 206 whose body is compressed is refused, since its ranges count the compressed bytes;
    /// "identity" is no compression.
    #[test]
    fn a_compressed_206_is_refused() {
        let spools = tempfile::tempdir().unwrap();
        for (encoding, refused) in [("gzip", true), ("identity", false)] {
            let server = bent(noise(1000), move |_, head, body| Reply::Answer {
                head: head.replace(
                    "\r\n\r\n",
                    &format!("\r\nContent-Encoding: {encoding}\r\n\r\n"),
                ),
                body,
            });
            let opened = open(&server.url("/f.tickwave"), options(spools.path()));
            if refused {
                assert_eq!(
                    refusal(opened),
                    "f.tickwave: the server compresses it (gzip), so its byte ranges are unreliable"
                );
            } else {
                opened.unwrap();
            }
        }
    }

    /// No answer, from a port nothing listens on or a server that never answers, is the network
    /// case; a status other than 200, 206 or 416 is the status case.
    #[test]
    fn no_answer_and_another_status_are_their_cases() {
        let spools = tempfile::tempdir().unwrap();
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let closed = open(
            &format!("http://127.0.0.1:{port}/f.tickwave"),
            options(spools.path()),
        );
        assert!(
            matches!(&closed, Err(HttpError::Network { host, .. }) if host == "127.0.0.1"),
            "{:?}",
            closed.err()
        );
        let silent = serve(|_| Reply::Silent);
        let t = std::time::Instant::now();
        let waited = open(&silent.url("/f.tickwave"), options(spools.path()));
        assert!(
            matches!(waited, Err(HttpError::Network { .. })),
            "{:?}",
            waited.err()
        );
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
        // An answer that comes a byte at a time, each sooner than a read's timeout, runs into
        // the answer's.
        let trickle = serve(|_| Reply::Trickle);
        let t = std::time::Instant::now();
        let waited = open(&trickle.url("/f.tickwave"), options(spools.path()));
        assert!(
            matches!(waited, Err(HttpError::Network { .. })),
            "{:?}",
            waited.err()
        );
        assert!(
            t.elapsed() < Duration::from_millis(2500),
            "{:?}",
            t.elapsed()
        );
        for status in [
            "404 Not Found",
            "500 Internal Server Error",
            "403 Forbidden",
        ] {
            let server = serve(move |_| Reply::Answer {
                head: head(status, &[("Content-Length", "0".into())]),
                body: Vec::new(),
            });
            let url = server.url("/f.tickwave");
            let code: u16 = status[..3].parse().unwrap();
            match open(&url, options(spools.path())) {
                Err(HttpError::Status { url: said, status }) => {
                    assert_eq!((said, status), (url.clone(), code))
                }
                other => panic!("{status}: {:?}", other.err()),
            }
        }
        // A redirect with nowhere to go is an answer that can't be read, not no answer.
        let lost = serve(|_| Reply::Answer {
            head: head("301 Moved Permanently", &[("Content-Length", "0".into())]),
            body: Vec::new(),
        });
        assert_eq!(
            refusal(open(&lost.url("/f.tickwave"), options(spools.path()))),
            "f.tickwave: the server's answer can't be read (protocol: missing a location header)"
        );
    }

    /// A read past the file's end is refused without a request; an empty one asks nothing.
    #[test]
    fn a_read_past_the_end_is_refused() {
        let file = noise(100_000);
        let server = honest(file);
        let spools = tempfile::tempdir().unwrap();
        let http = open(&server.url("/f.tickwave"), options(spools.path())).unwrap();
        let counts = server.counts();
        assert_eq!(
            read(&http, 99_999, 2).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert_eq!(
            read(&http, u64::MAX, 2).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert_eq!(read(&http, 100_000, 0).unwrap(), Vec::<u8>::new());
        assert_eq!(server.counts(), counts);
    }

    /// A recording of many small blocks, a few MiB: V and I, analog, sampled every 10 ticks, P
    /// their product, and D, digital, an edge every 10 ticks, over 800,000 ticks.
    pub fn written() -> Vec<u8> {
        written_with(1, 80_000, false)
    }

    /// The same channels, `n` samples each, blocks closing at `block_bytes`, and V and I at
    /// random where `noisy`, so that compression leaves them near their size.
    pub fn written_with(block_bytes: usize, n: u64, noisy: bool) -> Vec<u8> {
        use escapement_tickwave_format::header::{
            AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, IntCoding,
            SourceFormat, SourceHeader,
        };
        use escapement_tickwave_format::model::Ratio;
        use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
        let timebase = Ratio::integer(1_000_000).unwrap();
        let analog = |name: &str, shift| {
            DeclaredChannel::new(
                name.into(),
                DeclaredKind::analog(
                    "V".into(),
                    Ratio::integer(10).unwrap(),
                    AnalogCoding::Int(IntCoding::new(32, false)),
                ),
            )
            .with_source_name(name.to_lowercase())
            .with_overview_shift(Some(shift))
        };
        let d = Declaration::new(
            timebase,
            vec![
                analog("V", 4),
                analog("I", 8),
                DeclaredChannel::new("D".into(), DeclaredKind::digital(false))
                    .with_source_name("d".into()),
            ],
            vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
        )
        .with_derived(vec![Derived::multiply("P", "W", "I", "V")])
        .with_overview_shift(6);
        let options = WriteOptions::default()
            .with_block_bytes(block_bytes)
            .with_promise_with_items(true)
            .with_level(1);
        let mut w = Writer::new(d, options).unwrap();
        let mut file = w.take_output();
        w.run(0, 0, 0).unwrap();
        w.run(1, 0, 0).unwrap();
        for i in 0..n {
            if i < n / 8 * 7 {
                w.edge(2, 10 * i as i64).unwrap();
            }
            if noisy {
                let r = i.wrapping_mul(6_364_136_223_846_793_005) >> 33;
                w.sample(0, 3300 + r % 4096).unwrap();
                w.sample(1, 1_000_000 + (r >> 12) % 100_000).unwrap();
            } else {
                w.sample(0, 3300 + i % 17).unwrap();
                w.sample(1, 1_000_000 + (i * 7919) % 100_000).unwrap();
            }
            if i % 1000 == 0 {
                file.extend(w.take_output());
            }
        }
        file.extend(w.take_output());
        file.extend(
            &w.finish(10 * n as i64, &[10 * n as i64], Finish::default())
                .unwrap()
                .tail,
        );
        file
    }

    /// A query over `recording`'s whole extent: every channel, the strip, the statistics and up
    /// to 10,000 markers.
    fn whole(recording: &Recording) -> Answer {
        recording.load_markers().unwrap();
        let extent = recording.extent().unwrap_or(0..1);
        let mut query = Query::new(extent.clone(), 1000);
        query.channels = (0..recording.channels().len()).collect();
        query.strip = (!query.channels.is_empty()).then_some((0, 1000));
        query.statistics = vec![extent];
        query.markers.limit = 10_000;
        recording.query(&query, &AtomicBool::new(false)).unwrap()
    }

    /// Every fixture, and a recording of many blocks written here, opened by its address answers
    /// as opened by its path: a query over its whole extent. One that doesn't open fails in the
    /// same words.
    #[test]
    fn every_fixture_by_its_address_answers_as_by_its_path() {
        let spools = tempfile::tempdir().unwrap();
        let dir = crate::testing::fixtures();
        let dir = dir.as_path();
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "tickwave"))
            .collect();
        paths.sort();
        assert!(paths.len() >= 10, "{paths:?}");
        // The large recordings kept out of the repository, where they are here.
        let local = dir.with_file_name("fixtures-local");
        if let Ok(read) = std::fs::read_dir(local) {
            let mut more: Vec<PathBuf> = (read.map(|e| e.unwrap().path()))
                .filter(|p| p.extension().is_some_and(|e| e == "tickwave") && p.is_file())
                .collect();
            more.sort();
            paths.extend(more);
        }
        let written = spools.path().join("written.tickwave");
        std::fs::write(&written, written_once()).unwrap();
        paths.push(written);
        let mut compared = 0;
        for path in &paths {
            let server = honest(std::fs::read(path).unwrap());
            let cache = || Cache::new(64 << 20);
            let by_path = Recording::open(Arc::new(std::fs::File::open(path).unwrap()), cache());
            let http = open(&server.url("/r.tickwave"), options(spools.path())).unwrap();
            let by_url = Recording::open(Arc::new(http), cache());
            match (by_path, by_url) {
                (Ok(by_path), Ok(by_url)) => {
                    let (a, mut b) = (whole(&by_path), whole(&by_url));
                    b.revision = a.revision;
                    assert!(a == b, "{path:?}");
                    compared += 1;
                }
                (Err(a), Err(b)) => assert_eq!(a.to_string(), b.to_string(), "{path:?}"),
                (a, b) => panic!("{path:?}: {:?} by path, {:?} by address", a.err(), b.err()),
            }
        }
        assert!(compared >= 10, "{compared}");
    }

    /// `written`, written once for every test that reads it.
    pub fn written_once() -> &'static [u8] {
        static WRITTEN: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        WRITTEN.get_or_init(written)
    }

    /// A sidecar by its address is read whole with the files it includes, each at the same
    /// address with its own name, escaped; an include that names another folder is refused, and
    /// so is a status other than 200.
    #[test]
    fn a_sidecar_by_its_address_reads_its_includes_beside_it() {
        let hand = "format = \"tickwave-annotations/1\"\ninclude = [\"a b.jsonl\", \"c.jsonl\"]\n";
        let server = serve(move |asked| {
            let body = match asked.path.as_str() {
                "/x/s.annotations.toml?v=2" => hand.as_bytes().to_vec(),
                "/x/a%20b.jsonl" => b"{\"a\":1}\n".to_vec(),
                "/x/c.jsonl" => b"{\"c\":1}\n".to_vec(),
                "/y/bad.toml" => b"include = [\"../c.jsonl\"]\n".to_vec(),
                _ => {
                    return Reply::Answer {
                        head: head("404 Not Found", &[("Content-Length", "0".into())]),
                        body: Vec::new(),
                    };
                }
            };
            Reply::Answer {
                head: head("200 OK", &[("Content-Length", body.len().to_string())]),
                body,
            }
        });
        let spools = tempfile::tempdir().unwrap();
        let read = sidecar(
            &server.url("/x/s.annotations.toml?v=2"),
            &options(spools.path()),
        )
        .unwrap();
        assert_eq!(read.path, PathBuf::from("s.annotations.toml"));
        assert_eq!(read.hand, hand);
        assert_eq!(
            read.files,
            [
                ("a b.jsonl".to_owned(), "{\"a\":1}\n".to_owned()),
                ("c.jsonl".to_owned(), "{\"c\":1}\n".to_owned())
            ]
        );
        let bad = sidecar(&server.url("/y/bad.toml"), &options(spools.path())).unwrap_err();
        assert_eq!(
            bad.to_string(),
            "bad.toml: include \"../c.jsonl\" must name a file beside the sidecar"
        );
        let url = server.url("/z/none.toml");
        assert!(matches!(
            sidecar(&url, &options(spools.path())),
            Err(HttpError::Status { status: 404, .. })
        ));
    }

    /// A file is named by its address's last part, its escapes undone, as the Open page names it.
    #[test]
    fn a_file_is_named_by_its_address() {
        let name = |u: &str| name_of(&u.parse::<Uri>().unwrap());
        assert_eq!(
            name("https://e.org/x/a%20b.tickwave").as_deref(),
            Some("a b.tickwave")
        );
        assert_eq!(
            name("https://e.org/caf%C3%A9.tickwave").as_deref(),
            Some("café.tickwave")
        );
        assert_eq!(
            name("https://e.org/f.tickwave?x=1").as_deref(),
            Some("f.tickwave")
        );
        assert_eq!(
            name("https://e.org/50%25.tickwave").as_deref(),
            Some("50%.tickwave")
        );
        assert_eq!(name("https://e.org/a%zz%2").as_deref(), Some("a%zz%2"));
        assert_eq!(name("https://e.org/x/"), None);
        assert_eq!(name("https://e.org"), None);
    }
}
