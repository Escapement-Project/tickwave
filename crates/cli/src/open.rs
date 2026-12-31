//! `tickwave open` starts the app, tickwave-viewer, where that is installed. Else, or where it's
//! asked for, it serves the viewer's page, a recording and its sidecar on 127.0.0.1 until the process
//! is stopped.
//!
//! The site is served at the root. The named files are served under a token drawn for this run,
//! each by its own name, and nothing else from their directories. The browser is started on a
//! launch address that works once and redirects to the viewer, so the token never shows in a
//! command line that another user on the machine could list. A request must name a loopback host
//! and the port this server bound (against DNS rebinding), and no response carries CORS headers,
//! so another site open in the browser can't read the files.
//!
//! The page may save the sidecar's hand-written file in place, by PUT to its name under the token.
//! A save must come from the server's own origin, as `application/toml`, which a cross-site form
//! can't send. It names the file it replaces by the ETag its GET gave, or `If-None-Match: *` to
//! create it, so an edit made meanwhile in a text editor isn't overwritten. The text must check
//! as `annotations check` checks it, and include the files served and no others. The first sidecar of a
//! recording that bundles one has the files which that includes put beside it.
//!
//! While it serves, a program of the same user can ask what its pages show (`tickwave viewing`):
//! this process answers for them (`pages`). A page says so over a WebSocket it opens at the token's
//! own path, from the server's own origin, and only when it's asked.

mod pages;

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, anyhow, bail};
use axum::Router;
use axum::body::Body;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use escapement_tickwave_files::{Update, held};
use escapement_tickwave_format::annotations::include_order;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::sidecar::is_beside;
use escapement_tickwave_viewing::{Listener, Places, app};
use http_body_util::{BodyExt, LengthLimitError, Limited};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use tower_http::services::ServeFile;
use tracing::{info, warn};

use self::pages::{MAX_REPORT, Pages};
use crate::input::read_footer;
use crate::sidecar::{
    SidecarFiles, bundled, read_sidecar, resolve_files, resolve_sidecar, say_later, say_unread,
    sidecar_beside, with_includes,
};
use crate::words::annotations;
use crate::{OpenArgs, TARGET};

/// The viewer's site: each file's contents and media type, by its path from the site's root.
pub trait Site: Send + Sync {
    fn get(&self, path: &str) -> Option<(Cow<'static, [u8]>, String)>;
}

#[cfg(feature = "viewer")]
#[derive(rust_embed::Embed)]
#[folder = "../../web/dist/site"]
struct Embedded;

#[cfg(feature = "viewer")]
impl Site for Embedded {
    fn get(&self, path: &str) -> Option<(Cow<'static, [u8]>, String)> {
        let file = <Embedded as rust_embed::Embed>::get(path)?;
        let mime = file.metadata.mimetype().to_owned();
        Some((file.data, mime))
    }
}

/// The site this binary carries.
#[cfg(feature = "viewer")]
fn site() -> Result<Box<dyn Site>> {
    Ok(Box::new(Embedded))
}

/// The site this binary carries: none.
#[cfg(not(feature = "viewer"))]
fn site() -> Result<Box<dyn Site>> {
    bail!(
        "this tickwave was built without the browser viewer: run \
         crates/wasm/build.sh, crates/convert-wasm/build.sh and crates/decode-wasm/build.sh, then \
         `npm run build` in web/, then build the CLI with `--features viewer`"
    )
}

/// Which viewer a command asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// The app where it's installed and has a screen, else the page.
    Either,
    App,
    /// The page, served on `port`, any that's free where it's 0, and opened in a `browser`.
    Page {
        port: u16,
        browser: bool,
    },
}

impl Wanted {
    /// The page where something was said of it, else either.
    pub fn page(asked: bool, port: Option<u16>, no_browser: bool) -> Self {
        match asked || port.is_some() || no_browser {
            true => Self::Page {
                port: port.unwrap_or(0),
                browser: !no_browser,
            },
            false => Self::Either,
        }
    }
}

/// What opens a recording.
pub enum Viewer {
    /// tickwave-viewer, the program at this path.
    App(PathBuf),
    /// The page this program carries, served on `port` and opened in a `browser`.
    Page {
        site: Box<dyn Site>,
        port: u16,
        browser: bool,
    },
}

impl Viewer {
    /// The viewer `wanted`, or why there isn't one.
    pub fn find(wanted: Wanted) -> Result<Self> {
        let (port, browser) = match wanted {
            Wanted::App => return Ok(Self::App(app::find().with_context(no_app)?)),
            Wanted::Either => match app::find().filter(|_| has_screen()) {
                Some(app) => return Ok(Self::App(app)),
                None => (0, true),
            },
            Wanted::Page { port, browser } => (port, browser),
        };
        Ok(Self::Page {
            site: site()?,
            port,
            browser,
        })
    }

    /// Opens the file `recording`, with `sidecar` or the one beside it. The app is left to itself; the
    /// page is served until the process is stopped.
    pub fn open(self, recording: &Path, sidecar: Option<&Path>, at: &At) -> Result<()> {
        match self {
            Self::App(app) => {
                let sidecar = sidecar.map(Path::as_os_str);
                let (recording, new_window) = (recording.as_os_str(), at.new_window);
                app::start(&app, recording, sidecar, &at.in_app(), new_window)
                    .with_context(|| format!("starting {}", app.display()))
            }
            Self::Page {
                site,
                port,
                browser,
            } => open_file(site, recording, sidecar, at, port, browser),
        }
    }
}

/// Opens the recording `args` names.
pub fn run(args: OpenArgs) -> Result<()> {
    let wanted = args.wanted();
    let OpenArgs {
        recording,
        new_window,
        sidecar,
        at,
        window,
        cursors,
        persistence,
        modules,
        ..
    } = args;
    if cursors.len() > 2 {
        bail!("--cursor marks one time or two, A and B");
    }
    // Said here rather than in what opens, which loads them itself.
    modules.check()?;
    let at = At {
        annotation: at,
        window,
        cursors,
        persistence,
        modules: modules.files(),
        new_window,
    };
    let address = is_address(&recording);
    if !address {
        // Said here rather than in a window of the app's.
        fs::metadata(&recording).with_context(|| format!("reading {}", recording.display()))?;
    }
    let viewer = Viewer::find(wanted);
    if address && wanted != Wanted::App && !matches!(viewer, Ok(Viewer::App(_))) {
        bail!(
            "tickwave open serves recordings from this computer: open {} on the Open \
             page, or with --native",
            recording.display()
        )
    }
    viewer?.open(&recording, sidecar.as_deref(), &at)
}

/// Where the viewer opens a recording: at an annotation or a decoded citation, over a window, on
/// a persistence view. And with which decoders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct At {
    pub annotation: Option<String>,
    /// The window's start and end, each in ticks or with time units, as given.
    pub window: Option<(String, String)>,
    /// Cursors A and B, or A alone, each in ticks or with a unit, as given.
    pub cursors: Vec<String>,
    /// The id of the sidecar's persistence view to show in place of the plot.
    pub persistence: Option<String>,
    /// WASM modules of decoders to load.
    pub modules: Vec<PathBuf>,
    /// In a window of its own, where it's the app that opens it.
    pub new_window: bool,
}

impl At {
    /// The place as the app is given it.
    fn in_app(&self) -> app::Place {
        let window = self.window.as_ref();
        app::Place {
            at: self.annotation.clone(),
            window: window.map(|(start, end)| format!("{start}..{end}")),
            cursors: self.cursors.clone(),
            persistence: self.persistence.clone(),
            modules: self.modules.clone(),
        }
    }
}

fn no_app() -> String {
    format!(
        "tickwave-viewer{} was not found beside tickwave or on PATH. It's the app, a download of its \
         own in tickwave's releases. Without --native the recording opens in your browser",
        std::env::consts::EXE_SUFFIX
    )
}

/// Whether a window opened from here is seen: not over SSH, and on Linux and the BSDs not without a
/// desktop, which says so in the environment.
fn has_screen() -> bool {
    let said = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    let desktop = cfg!(any(windows, target_os = "macos"));
    !said("SSH_CONNECTION") && (desktop || said("WAYLAND_DISPLAY") || said("DISPLAY"))
}

/// A file served under the token by `name`, read from `path`.
pub struct Named {
    pub name: String,
    pub path: PathBuf,
}

/// Checks a hand-written file's text the page saves: the files to be put beside it first, by their paths,
/// or the problems, if there are any.
pub type Check = Box<dyn Fn(&str) -> Result<Vec<(PathBuf, String)>, Vec<String>> + Send + Sync>;

/// A sidecar's hand-written file and the files it includes.
pub struct Sidecar {
    pub hand: Named,
    pub included: Vec<Named>,
    /// False when there is no file yet: the page starts one, and its first save creates it.
    pub exists: bool,
    /// None when the page may not save, as when the file has problems a save would overwrite.
    pub check: Option<Check>,
}

/// What the viewer opens: a recording, its sidecar, and the modules of decoders to read it with.
pub struct Files {
    pub recording: Named,
    pub sidecar: Option<Sidecar>,
    pub modules: Vec<Named>,
}

/// The most the page may save, in bytes.
const MAX_SAVE: usize = 1 << 20;

/// A path segment's characters, with everything else escaped.
pub(crate) const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');
/// A query value made of path segments.
const QUERY: &AsciiSet = &SEGMENT.remove(b'/');

/// 128 bits from the system's generator, in hex.
fn random() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| anyhow!("drawing a token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A file's ETag: its bytes' BLAKE3, quoted.
fn etag(bytes: &[u8]) -> String {
    format!("\"{}\"", blake3::hash(bytes).to_hex())
}

/// The sidecar's hand-written file, as the page saves it.
struct Save {
    name: String,
    path: PathBuf,
    check: Check,
    /// Held from reading the file for the precondition until the new one is in place.
    lock: Mutex<()>,
}

struct Served {
    site: Box<dyn Site>,
    /// The port bound, which a request's Host must name.
    port: u16,
    /// `/<token>/`.
    files_at: String,
    files: HashMap<String, PathBuf>,
    /// The hand-written file's name, whose GET carries its ETag.
    hand: Option<String>,
    save: Option<Arc<Save>>,
    /// `/<code>`: redirects to `page` once.
    launch: String,
    launched: AtomicBool,
    /// The viewer's path and query.
    page: String,
    /// The pages open on it.
    pages: Arc<Pages>,
}

impl Served {
    fn new(
        site: Box<dyn Site>,
        token: &str,
        launch: String,
        files: Files,
        port: u16,
    ) -> Result<Self> {
        let at = |name: &str| {
            let at = format!("{token}/{}", utf8_percent_encode(name, SEGMENT));
            utf8_percent_encode(&at, QUERY).to_string()
        };
        let mut page = format!("/open.html?src={}", at(&files.recording.name));
        if let Some(sidecar) = &files.sidecar {
            if sidecar.exists {
                page += &format!("&annotations={}", at(&sidecar.hand.name));
            }
            if sidecar.check.is_some() {
                page += &format!("&save={}", at(&sidecar.hand.name));
            }
        }
        // Each in a folder of its own: two builds of one have one name.
        let mut modules = Vec::new();
        for (n, module) in files.modules.into_iter().enumerate() {
            let address = format!("{token}/{n}/{}", utf8_percent_encode(&module.name, SEGMENT));
            page += &format!("&module={}", utf8_percent_encode(&address, QUERY));
            modules.push((format!("{n}/{}", module.name), module.path));
        }
        page += "&local";
        let pages = Arc::new(Pages::new(&files.recording.path, &files.recording.name));
        let (hand, save, named) = match files.sidecar {
            Some(sidecar) => {
                let save = sidecar.check.map(|check| {
                    Arc::new(Save {
                        name: sidecar.hand.name.clone(),
                        path: sidecar.hand.path.clone(),
                        check,
                        lock: Mutex::new(()),
                    })
                });
                let hand = sidecar.hand.name.clone();
                let named = [sidecar.hand].into_iter().chain(sidecar.included);
                (Some(hand), save, named.collect())
            }
            None => (None, None, Vec::new()),
        };
        let mut by_name: HashMap<_, _> = modules.into_iter().collect();
        for named in [files.recording].into_iter().chain(named) {
            if by_name.contains_key(&named.name) {
                bail!(
                    "two files named {} to serve: the recording, its sidecar and the files that \
                     includes need names of their own",
                    named.name
                );
            }
            by_name.insert(named.name, named.path);
        }
        Ok(Self {
            site,
            port,
            files_at: format!("/{token}/"),
            files: by_name,
            hand,
            save,
            launch,
            launched: AtomicBool::new(false),
            page,
            pages,
        })
    }
}

impl Served {
    /// The page opens at `at`: its `annotation`, its `window` and its `persistence`, the Open
    /// page's names for them, the window's ends as the page reads them, a space between.
    fn open_at(&mut self, at: &At) {
        let mut query = String::new();
        if let Some(annotation) = &at.annotation {
            query += &format!("&annotation={}", utf8_percent_encode(annotation, SEGMENT));
        }
        if let Some((start, end)) = &at.window {
            let window = format!("{start} {end}");
            query += &format!("&window={}", utf8_percent_encode(&window, SEGMENT));
        }
        if !at.cursors.is_empty() {
            let cursors = at.cursors.join(" ");
            query += &format!("&cursors={}", utf8_percent_encode(&cursors, SEGMENT));
        }
        if let Some(id) = &at.persistence {
            query += &format!("&persistence={}", utf8_percent_encode(id, SEGMENT));
        }
        // Before `&local`, which the page reads by its presence.
        let at = self.page.rfind("&local").unwrap_or(self.page.len());
        self.page.insert_str(at, &query);
    }

    /// The file `name`, where the sidecar includes it as it is on disk now: a program may have added
    /// one since this began.
    fn included(&self, name: &str) -> Option<PathBuf> {
        let hand = self.files.get(self.hand.as_ref()?)?;
        let includes = is_beside(name) && includes_of(hand).iter().any(|has| has == name);
        includes.then(|| hand.with_file_name(name))
    }

    /// Where the page at `at` is to go instead: it was opened with no sidecar, to start one, and a
    /// program has written one since, which its reload would otherwise miss.
    fn with_sidecar(&self, at: &Uri) -> Option<String> {
        let query = at.query().filter(|_| at.path() == "/open.html")?;
        let parts = || query.split('&');
        let sidecar = parts().find_map(|part| part.strip_prefix("save="))?;
        let hand = self.files.get(self.hand.as_ref()?)?;
        let missed = !parts().any(|part| part.starts_with("annotations=")) && hand.is_file();
        missed.then(|| format!("/open.html?annotations={sidecar}&{query}"))
    }
}

/// The files that the sidecar at `hand` includes, as it is on disk.
fn includes_of(hand: &Path) -> Vec<String> {
    let text = fs::read_to_string(hand).ok();
    text.and_then(|text| include_order(&text))
        .unwrap_or_default()
}

/// A Host or Origin authority's host and port. The port is 80 when none is given.
fn authority(text: &str) -> Option<(&str, u16)> {
    match text.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            Some((name, port.parse().ok()?))
        }
        _ => Some((text, 80)),
    }
}

fn loopback(name: &str) -> bool {
    name.eq_ignore_ascii_case("localhost") || name == "127.0.0.1" || name == "[::1]"
}

/// Whether a Host header names this machine's loopback interface and `port`.
fn on_port(host: &str, port: u16) -> bool {
    authority(host).is_some_and(|(name, p)| loopback(name) && p == port)
}

/// Whether an Origin header names the page this server serves to a request for `host`.
fn same_origin(origin: &str, host: &str, port: u16) -> bool {
    let Some(at) = origin.strip_prefix("http://") else {
        return false;
    };
    on_port(at, port)
        && on_port(host, port)
        && authority(at)
            .zip(authority(host))
            .is_some_and(|((a, _), (h, _))| a.eq_ignore_ascii_case(h))
}

/// Whether a Content-Type is `application/toml`, with at most a UTF-8 charset.
fn toml_type(value: &str) -> bool {
    let mut parts = value.split(';');
    let essence = parts.next().unwrap_or_default().trim();
    essence.eq_ignore_ascii_case("application/toml")
        && parts.all(|p| {
            p.split_once('=').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("charset")
                    && v.trim().trim_matches('"').eq_ignore_ascii_case("utf-8")
            })
        })
}

async fn answer(State(served): State<Arc<Served>>, req: Request) -> Response {
    let mut response = route(&served, req).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn text(status: StatusCode, why: &str) -> Response {
    (status, format!("{why}\n")).into_response()
}

async fn route(served: &Served, req: Request) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok());
    if !host.is_some_and(|h| on_port(h, served.port)) {
        return text(
            StatusCode::FORBIDDEN,
            "tickwave open answers requests to 127.0.0.1 and localhost on its own port only",
        );
    }
    match *req.method() {
        Method::GET | Method::HEAD => {}
        Method::PUT => return put(served, req).await,
        _ => return StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
    let path = req.uri().path().to_owned();
    if path == served.files_at {
        return listen(served, req).await;
    }
    if let Some(name) = path.strip_prefix(&served.files_at) {
        let Ok(name) = percent_decode_str(name).decode_utf8() else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let named = served.files.get(&*name).cloned();
        let Some(file) = named.or_else(|| served.included(&name)) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        if served.hand.as_deref() == Some(&*name) {
            return serve_hand(file).await;
        }
        return match ServeFile::new(file).try_call(req).await {
            Ok(response) => response.map(Body::new),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e}\n")).into_response(),
        };
    }
    if path == served.launch {
        return if served.launched.swap(true, Ordering::Relaxed) {
            (
                StatusCode::GONE,
                "This launch address works once. The terminal that ran tickwave shows the \
                 viewer's address.\n",
            )
                .into_response()
        } else {
            (
                StatusCode::SEE_OTHER,
                [(header::LOCATION, served.page.clone())],
            )
                .into_response()
        };
    }
    if let Some(at) = served.with_sidecar(req.uri()) {
        return (StatusCode::SEE_OTHER, [(header::LOCATION, at)]).into_response();
    }
    let Ok(file) = percent_decode_str(&path[1..]).decode_utf8() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let file = if file.is_empty() || file.ends_with('/') {
        format!("{file}index.html")
    } else {
        file.into_owned()
    };
    match served.site.get(&file) {
        Some((data, mime)) => ([(header::CONTENT_TYPE, mime)], data).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A page's WebSocket, over which it's asked what it shows. As with a save, only the page this
/// server serves opens one: a browser lets a page of any origin try, and names its origin.
async fn listen(served: &Served, req: Request) -> Response {
    let headers = req.headers();
    let host = header_text(headers, header::HOST).unwrap_or_default();
    if !header_text(headers, header::ORIGIN).is_some_and(|o| same_origin(o, host, served.port)) {
        return text(
            StatusCode::FORBIDDEN,
            "only the page this server serves says what it shows",
        );
    }
    let (mut parts, _) = req.into_parts();
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(upgrade) => upgrade,
        Err(why) => return why.into_response(),
    };
    let Some(page) = served.pages.join() else {
        return text(StatusCode::SERVICE_UNAVAILABLE, "too many pages are open");
    };
    upgrade
        .max_message_size(MAX_REPORT)
        .max_frame_size(MAX_REPORT)
        .on_upgrade(|socket| page.talk(socket))
}

/// The hand-written file, whole, with the ETag a save names it by.
async fn serve_hand(path: PathBuf) -> Response {
    match tokio::task::spawn_blocking(move || fs::read(path)).await {
        Ok(Ok(bytes)) => (
            [
                (header::CONTENT_TYPE, "application/toml".to_owned()),
                (header::ETAG, etag(&bytes)),
            ],
            bytes,
        )
            .into_response(),
        Ok(Err(e)) if e.kind() == io::ErrorKind::NotFound => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(e)) => text(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
        Err(e) => text(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

fn header_text(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// A save of the hand-written file.
async fn put(served: &Served, req: Request) -> Response {
    let headers = req.headers();
    let host = header_text(headers, header::HOST).unwrap_or_default();
    if !header_text(headers, header::ORIGIN).is_some_and(|o| same_origin(o, host, served.port)) {
        return text(
            StatusCode::FORBIDDEN,
            "a save must come from the page this server serves",
        );
    }
    let Some(name) = req.uri().path().strip_prefix(&served.files_at) else {
        return text(
            StatusCode::FORBIDDEN,
            "a save names a file under this run's token",
        );
    };
    let save = match (&served.save, percent_decode_str(name).decode_utf8()) {
        (Some(save), Ok(name)) if name == save.name => Arc::clone(save),
        _ => {
            return (
                StatusCode::METHOD_NOT_ALLOWED,
                [(header::ALLOW, "GET, HEAD")],
                "only the sidecar's hand-written file can be saved, and only when it checks\n",
            )
                .into_response();
        }
    };
    if !header_text(headers, header::CONTENT_TYPE).is_some_and(toml_type) {
        return text(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "a save is sent as application/toml",
        );
    }
    let if_match = header_text(headers, header::IF_MATCH).map(str::to_owned);
    let if_none_match = header_text(headers, header::IF_NONE_MATCH).map(str::to_owned);
    if if_match.is_none() && if_none_match.is_none() {
        return text(
            StatusCode::PRECONDITION_REQUIRED,
            "a save names the file it replaces with If-Match and its ETag, or sends \
             If-None-Match: * to create it",
        );
    }
    let too_big = || text(StatusCode::PAYLOAD_TOO_LARGE, "a sidecar is at most 1 MiB");
    let length = header_text(headers, header::CONTENT_LENGTH).and_then(|n| n.parse::<u64>().ok());
    if length.is_some_and(|n| n > MAX_SAVE as u64) {
        return too_big();
    }
    let body = match Limited::new(req.into_body(), MAX_SAVE).collect().await {
        Ok(body) => body.to_bytes(),
        Err(e) if e.downcast_ref::<LengthLimitError>().is_some() => return too_big(),
        Err(e) => return text(StatusCode::BAD_REQUEST, &e.to_string()),
    };
    let Ok(new) = String::from_utf8(body.to_vec()) else {
        return text(StatusCode::BAD_REQUEST, "a sidecar's text is UTF-8");
    };
    let saved = tokio::task::spawn_blocking(move || {
        save.put(&new, if_match.as_deref(), if_none_match.as_deref())
    })
    .await;
    saved.unwrap_or_else(|e| text(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))
}

impl Save {
    /// The ETag of the file there now; None where there's none.
    fn current(&self) -> io::Result<Option<String>> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(etag(&bytes))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Writes `new` over the file whose ETag is `expected`, or where there's none, as a new one, with
    /// each `beside` it first. False, and the file as it is, where an editor has saved another
    /// meanwhile, or a program has changed a file it includes so that `new` doesn't check any more.
    fn write(
        &self,
        new: &str,
        expected: Option<&str>,
        beside: &[(PathBuf, String)],
    ) -> io::Result<bool> {
        let update = Update::new(&self.path, expected.is_some(), new.as_bytes())?;
        for (path, text) in beside {
            if !Update::new(path, false, text.as_bytes())?.place_if(|| Ok(true))? {
                return Ok(false);
            }
        }
        update.place_if(|| Ok(self.current()?.as_deref() == expected && (self.check)(new).is_ok()))
    }

    fn put(&self, new: &str, if_match: Option<&str>, if_none_match: Option<&str>) -> Response {
        let _held = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let current = match self.current() {
            Ok(tag) => tag,
            Err(e) => return text(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
        };
        let changed = || {
            text(
                StatusCode::PRECONDITION_FAILED,
                "the sidecar on disk is not the one the page read",
            )
        };
        // Strong comparison: no `*` and no weak tag matches, so a save always names the bytes it
        // replaces.
        let matched = if_match.is_none_or(|tags| {
            current
                .as_deref()
                .is_some_and(|now| tags.split(',').any(|t| t.trim() == now))
        });
        let absent = if_none_match.is_none_or(|v| v.trim() == "*" && current.is_none());
        if !(matched && absent) {
            return changed();
        }
        let beside = match (self.check)(new) {
            Ok(beside) => beside,
            Err(problems) => {
                return (StatusCode::BAD_REQUEST, problems.join("\n") + "\n").into_response();
            }
        };
        match self.write(new, current.as_deref(), &beside) {
            Ok(true) => {}
            Ok(false) => return changed(),
            Err(e) => {
                warn!("saving {}: {e}", self.path.display());
                return text(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("saving the sidecar: {e}"),
                );
            }
        }
        info!("saved {}", self.path.display());
        let status = match current {
            Some(_) => StatusCode::OK,
            None => StatusCode::CREATED,
        };
        (status, [(header::ETAG, etag(new.as_bytes()))]).into_response()
    }
}

fn router(served: Served) -> Router {
    Router::new().fallback(answer).with_state(Arc::new(served))
}

/// Serves `files` and the viewer on 127.0.0.1 at `port` (0 lets the system choose) until the
/// process is stopped, and opens the viewer in the default browser if `browser`.
pub fn serve(site: Box<dyn Site>, files: Files, at: &At, port: u16, browser: bool) -> Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|e| anyhow!("listening on 127.0.0.1:{port}: {e}"))?;
    listener.set_nonblocking(true)?;
    let bound = listener.local_addr()?;
    let origin = format!("http://{bound}");
    let launch = format!("/{}", random()?);
    let mut served = Served::new(site, &random()?, launch.clone(), files, bound.port())?;
    served.open_at(at);
    // The browser has it all the same where nobody reads it here.
    let _ = writeln!(io::stdout(), "{origin}{}", served.page);
    info!("serving the viewer until Ctrl-C");
    // Until this process ends.
    let pages = Arc::clone(&served.pages);
    let _listener = match Listener::start(&Places::of_user(), move || pages.show()) {
        Ok(listener) => {
            info!("`tickwave viewing` reads what its pages show while they're open");
            Some(listener)
        }
        Err(why) => {
            warn!("`tickwave viewing` can't read what its pages show: {why}");
            None
        }
    };
    if browser {
        let url = format!("{origin}{launch}");
        std::thread::spawn(move || {
            if let Err(e) = webbrowser::open(&url) {
                warn!("couldn't start a browser ({e}): open the address above");
            }
        });
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener)?;
            axum::serve(listener, router(served)).await?;
            Ok(())
        })
}

/// A file's name, as the viewer is given it.
fn file_name(path: &Path) -> Result<String> {
    Ok(path
        .file_name()
        .with_context(|| format!("{} names no file", path.display()))?
        .to_string_lossy()
        .into_owned())
}

/// Serves `recording` and its sidecar with `site` until the process is stopped: the sidecar given,
/// or the one beside the recording by its name.
fn open_file(
    site: Box<dyn Site>,
    recording: &Path,
    sidecar: Option<&Path>,
    at: &At,
    port: u16,
    browser: bool,
) -> Result<()> {
    let (mut file, _, head) = read_footer(recording)?;
    let inside = || Ok(bundled(recording, &mut file, &head)?.map(|(_, files)| files));
    let named = |path: &Path| {
        let (name, path) = (file_name(path)?, path.to_owned());
        anyhow::Ok(Named { name, path })
    };
    let files = Files {
        recording: named(recording)?,
        sidecar: sidecar_for(&head.header, recording, sidecar, inside)?,
        modules: (at.modules.iter().map(|m| named(m))).collect::<Result<_>>()?,
    };
    serve(site, files, at, port, browser)
}

/// Whether `path` is an address: http:// or https://, as the viewer takes one.
fn is_address(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let scheme = text.get(..8).unwrap_or(&text).to_ascii_lowercase();
    scheme.starts_with("http://") || scheme.starts_with("https://")
}

/// The sidecar `open` serves with `recording`: the one `given`, or `<stem>.annotations.toml`
/// beside the recording. The page may save it when it checks, or when there is none beside the
/// recording, which the page then starts, from the one that the recording has `inside` where it does.
fn sidecar_for(
    header: &Header,
    recording: &Path,
    given: Option<&Path>,
    inside: impl FnOnce() -> Result<Option<SidecarFiles>>,
) -> Result<Option<Sidecar>> {
    let (path, exists) = match given {
        Some(given) => (given.to_owned(), true),
        None => {
            let beside = sidecar_beside(recording);
            match fs::metadata(&beside) {
                Ok(m) if m.is_file() => (beside, true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (beside, false),
                _ => return Ok(None),
            }
        }
    };
    let hand = Named {
        name: file_name(&path)?,
        path: path.clone(),
    };
    if !exists {
        info!(
            target: TARGET,
            "{}: no sidecar beside it. Annotations saved on the page go to {}",
            recording.display(),
            path.display()
        );
        let included = (inside()?.into_iter().flatten().skip(1)).collect();
        let check = save_check(header.clone(), recording.to_owned(), path, included);
        return Ok(Some(Sidecar {
            hand,
            included: Vec::new(),
            exists,
            check: Some(check),
        }));
    }
    let read = read_sidecar(&path)?;
    say_later(&path, &read);
    let checks = match resolve_sidecar(header, recording, &path, &read) {
        Ok(resolved) => {
            info!(
                target: TARGET,
                "{}: with its sidecar {}, {}",
                recording.display(),
                path.display(),
                annotations((resolved.annotations.len() + resolved.pending.len()) as u64)
            );
            true
        }
        Err(e) => {
            warn!(
                target: TARGET,
                "{}: {e}, so the viewer shows the recording without what breaks a rule, and the \
                 page can't save over the file",
                path.display()
            );
            false
        }
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    let included: Vec<Named> = read[1..]
        .iter()
        .map(|(name, _)| Named {
            name: name.clone(),
            path: dir.join(name),
        })
        .collect();
    Ok(Some(Sidecar {
        hand,
        included,
        exists,
        check: checks.then(|| save_check(header.clone(), recording.to_owned(), path, Vec::new())),
    }))
}

/// Checks a text the page saves as the sidecar at `sidecar` as `annotations check` does, with its
/// includes read from disk. It must include the files that the one on disk does and no others, as
/// this server gives the page whatever that one includes. Where there is none on disk, those are the
/// files that the one in the recording includes, `inside`, which are to be put beside it.
fn save_check(header: Header, recording: PathBuf, sidecar: PathBuf, inside: SidecarFiles) -> Check {
    Box::new(move |text| {
        let new = !sidecar.exists();
        if let Some(mut names) = include_order(text) {
            let (mut there, whose) = match new {
                true => (
                    inside.iter().map(|(name, _)| name.clone()).collect(),
                    "in the recording",
                ),
                false => (includes_of(&sidecar), "on disk"),
            };
            for names in [&mut names, &mut there] {
                names.sort();
                names.dedup();
            }
            if names != there {
                return Err(vec![format!(
                    "it includes {names:?}, and the sidecar {whose} {there:?}, which the page can't \
                     change. Change that in the file itself, then reload the page"
                )]);
            }
        }
        let mut beside = Vec::new();
        for (name, text) in inside.iter().filter(|_| new) {
            let path = sidecar.with_file_name(name);
            match held(&path) {
                _ if !is_beside(name) => {
                    return Err(vec![format!(
                        "the recording has a file named {name:?} inside, which can't go beside it"
                    )]);
                }
                Ok(None) => beside.push((path, text.clone())),
                Ok(Some(there)) if there == text.as_bytes() => {}
                Ok(Some(_)) => {
                    return Err(vec![format!(
                        "the recording has a file named {name:?} inside, which goes beside it with \
                         the sidecar, and another is there. Move that away"
                    )]);
                }
                Err(e) => return Err(vec![format!("reading {}: {e}", path.display())]),
            }
        }
        let mut read = with_includes(&sidecar, text.to_owned());
        read.unread
            .retain(|(name, _)| !(new && inside.iter().any(|(has, _)| has == name)));
        let mut files = say_unread(&sidecar, read);
        let of = |path: &PathBuf| path.file_name().map(|n| n.to_string_lossy().into_owned());
        files.extend(
            beside
                .iter()
                .filter_map(|(path, text)| Some((of(path)?, text.clone()))),
        );
        resolve_files(&header, &recording, &files).map(|_| beside)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use escapement_tickwave_format::header::{ChannelHeader, ChannelKind, SourceHeader};
    use escapement_tickwave_format::model::SourceFormat;
    use tower::ServiceExt;

    struct Fake;

    impl Site for Fake {
        fn get(&self, path: &str) -> Option<(Cow<'static, [u8]>, String)> {
            match path {
                "index.html" => Some((Cow::Borrowed(b"index"), "text/html".into())),
                "open.html" => Some((Cow::Borrowed(b"open"), "text/html".into())),
                "docs/index.html" => Some((Cow::Borrowed(b"docs"), "text/html".into())),
                _ => None,
            }
        }
    }

    pub(super) const TOKEN: &str = "0123456789abcdef0123456789abcdef";
    const LAUNCH: &str = "/fedcba9876543210fedcba9876543210";
    const PORT: u16 = 4000;

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> Named {
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        Named {
            name: name.into(),
            path,
        }
    }

    /// A recording of 0..=255 named `rec 1.tickwave`, a sidecar the page may not save, an
    /// included file, and a file beside them that nothing names.
    fn served() -> (tempfile::TempDir, Router) {
        let (dir, served) = served_at(PORT);
        (dir, router(served))
    }

    /// The same, on `port`.
    pub(super) fn served_at(port: u16) -> (tempfile::TempDir, Served) {
        let dir = tempfile::tempdir().unwrap();
        let bytes: Vec<u8> = (0..=255).collect();
        let files = Files {
            recording: write(dir.path(), "rec 1.tickwave", &bytes),
            sidecar: Some(Sidecar {
                hand: write(dir.path(), "rec 1.annotations.toml", b"hand"),
                included: vec![write(dir.path(), "rec 1.swd.jsonl", b"generated")],
                exists: true,
                check: None,
            }),
            modules: vec![write(dir.path(), "one wire.wasm", b"module")],
        };
        write(dir.path(), "secret.txt", b"secret");
        let served = Served::new(Box::new(Fake), TOKEN, LAUNCH.into(), files, port).unwrap();
        (dir, served)
    }

    const ID: &str = "blake3:00ff000000000000000000000000000000000000000000000000000000000000";

    /// A sidecar that checks against `header()`.
    fn hand(include: &str, annotation: &str) -> String {
        format!(
            "format = \"tickwave-annotations/1\"\nrecording = \"rec 1.tickwave\"\nrecording_id = \
             \"{ID}\"\ninclude = [{include}]\n\n[[annotation]]\n{annotation}\n"
        )
    }

    fn swd() -> String {
        hand(
            r#""rec 1.swd.jsonl""#,
            "id = \"first\"\nstart = 10\nend = 20",
        )
    }

    fn generated(source: &str) -> String {
        format!(
            "{{\"format\": \"tickwave-annotations/1\", \"source\": \"{source}\", \"recording_id\": \
             \"{ID}\"}}\n{{\"id\": \"read/100\", \"start\": 100, \"end\": 200}}\n"
        )
    }

    /// A sidecar the page may save, with the real check: `rec 1.annotations.toml` holding
    /// `swd()` if `exists`, the generator file it includes, and another generator file beside
    /// them that nothing serves. The sidecar is written through `link`, a symlink, if given.
    fn writable(exists: bool) -> (tempfile::TempDir, Router) {
        let dir = tempfile::tempdir().unwrap();
        let swd = write(dir.path(), "rec 1.swd.jsonl", generated("swd").as_bytes());
        let router = served_in(dir.path(), exists.then_some(swd), Vec::new());
        (dir, router)
    }

    /// As `writable`, the generator file `beside` the recording, or `inside` it with a sidecar.
    fn served_in(path: &Path, beside: Option<Named>, inside: SidecarFiles) -> Router {
        let exists = beside.is_some();
        let recording = write(path, "rec 1.tickwave", b"not read");
        write(path, "rec 1.other.jsonl", generated("other").as_bytes());
        let name = "rec 1.annotations.toml";
        if exists {
            fs::write(path.join(name), swd()).unwrap();
        }
        let check = save_check(header(), recording.path.clone(), path.join(name), inside);
        let files = Files {
            recording,
            sidecar: Some(Sidecar {
                hand: Named {
                    name: name.into(),
                    path: path.join(name),
                },
                included: beside.into_iter().collect(),
                exists,
                check: Some(check),
            }),
            modules: Vec::new(),
        };
        router(Served::new(Box::new(Fake), TOKEN, LAUNCH.into(), files, PORT).unwrap())
    }

    /// The status, the headers and the body of a request with exactly `headers`.
    async fn send(
        router: &Router,
        method: Method,
        path: &str,
        headers: &[(&str, &str)],
        body: impl Into<Body>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut req = Request::builder().method(method).uri(path);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let response = router
            .clone()
            .oneshot(req.body(body.into()).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap().to_vec();
        (parts.status, parts.headers, body)
    }

    /// The status, the headers and the body of a GET for `path`, with `headers`.
    async fn get(
        router: &Router,
        path: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut all = vec![("host", "127.0.0.1:4000")];
        all.extend_from_slice(headers);
        send(router, Method::GET, path, &all, Body::empty()).await
    }

    const HAND_AT: &str = "/0123456789abcdef0123456789abcdef/rec%201.annotations.toml";

    /// What the page sends with a save, and `more`.
    fn page_headers<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
        let mut all = vec![
            ("host", "127.0.0.1:4000"),
            ("origin", "http://127.0.0.1:4000"),
            ("content-type", "application/toml"),
        ];
        all.extend_from_slice(more);
        all
    }

    /// The status and the body of a save of `body` to `path` with `headers`.
    async fn put(
        router: &Router,
        path: &str,
        headers: &[(&str, &str)],
        body: impl Into<Body>,
    ) -> (StatusCode, HeaderMap, String) {
        let (status, headers, body) = send(router, Method::PUT, path, headers, body).await;
        (status, headers, String::from_utf8(body).unwrap())
    }

    fn quoted_hash(text: &str) -> String {
        format!("\"{}\"", blake3::hash(text.as_bytes()).to_hex())
    }

    pub(super) fn run<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn the_page_names_the_files_under_the_token() {
        let (_dir, router) = served();
        run(async {
            let (status, headers, _) = get(&router, LAUNCH, &[]).await;
            assert_eq!(status, StatusCode::SEE_OTHER);
            let page = headers[header::LOCATION].to_str().unwrap();
            assert_eq!(
                page,
                format!(
                    "/open.html?src={TOKEN}/rec%25201.tickwave\
                     &annotations={TOKEN}/rec%25201.annotations.toml\
                     &module={TOKEN}/0/one%2520wire.wasm&local"
                )
            );
        });
    }

    #[test]
    fn the_page_may_save_a_sidecar_that_checks_or_start_one() {
        for (exists, wanted) in [
            (
                true,
                format!(
                    "/open.html?src={TOKEN}/rec%25201.tickwave\
                     &annotations={TOKEN}/rec%25201.annotations.toml\
                     &save={TOKEN}/rec%25201.annotations.toml&local"
                ),
            ),
            (
                false,
                format!(
                    "/open.html?src={TOKEN}/rec%25201.tickwave\
                     &save={TOKEN}/rec%25201.annotations.toml&local"
                ),
            ),
        ] {
            let (_dir, router) = writable(exists);
            run(async {
                let (_, headers, _) = get(&router, LAUNCH, &[]).await;
                assert_eq!(headers[header::LOCATION].to_str().unwrap(), wanted);
            });
        }
    }

    #[test]
    fn launches_once() {
        let (_dir, router) = served();
        run(async {
            assert_eq!(get(&router, LAUNCH, &[]).await.0, StatusCode::SEE_OTHER);
            assert_eq!(get(&router, LAUNCH, &[]).await.0, StatusCode::GONE);
        });
    }

    #[test]
    fn serves_ranges_of_the_named_files_only() {
        let (_dir, router) = served();
        run(async {
            let at = |name: &str| format!("/{TOKEN}/{name}");
            let (status, headers, body) =
                get(&router, &at("rec%201.tickwave"), &[("range", "bytes=4-7")]).await;
            assert_eq!(status, StatusCode::PARTIAL_CONTENT);
            assert_eq!(body, [4, 5, 6, 7]);
            assert_eq!(headers[header::CACHE_CONTROL], "no-store");
            assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
            let (status, _, body) =
                get(&router, &at("rec%201.tickwave"), &[("range", "bytes=-4")]).await;
            assert_eq!(status, StatusCode::PARTIAL_CONTENT);
            assert_eq!(body, [252, 253, 254, 255]);
            // Past the file's start: refused with its size, as GitHub Pages does, and the
            // reader then asks for the whole file.
            let (status, headers, _) = get(
                &router,
                &at("rec%201.tickwave"),
                &[("range", "bytes=-1000")],
            )
            .await;
            assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
            assert_eq!(headers[header::CONTENT_RANGE], "bytes */256");
            assert_eq!(
                get(&router, &at("rec%201.swd.jsonl"), &[]).await.2,
                b"generated"
            );
            assert_eq!(
                get(&router, &at("0/one%20wire.wasm"), &[]).await.2,
                b"module"
            );
            assert_eq!(
                get(&router, &at("secret.txt"), &[]).await.0,
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                get(&router, &at("..%2Fsecret.txt"), &[]).await.0,
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                get(&router, "/0123/rec%201.tickwave", &[]).await.0,
                StatusCode::NOT_FOUND
            );
        });
    }

    #[test]
    fn the_sidecars_get_carries_its_etag() {
        let (_dir, router) = served();
        run(async {
            let (status, headers, body) = get(&router, HAND_AT, &[]).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, b"hand");
            // From Python's blake3 package, not this crate's.
            assert_eq!(
                headers[header::ETAG],
                "\"a31d0563e11e02681c5f0b67b4d23af73538448b7afc460cb4f92aaedac32d1e\""
            );
            assert_eq!(headers[header::ETAG], quoted_hash("hand").as_str());
            assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        });
    }

    /// The page opens at `--at`, over `--window`, with each `--cursor` and on `--persistence` by the
    /// Open page's own names for them, `annotation`, `window`, `cursors` and `persistence`, a window's
    /// ends and the cursors a space apart as the page reads them, escaped.
    #[test]
    fn the_page_opens_at_the_annotation_window_and_persistence_view_given() {
        let dir = tempfile::tempdir().unwrap();
        let files = || Files {
            recording: write(dir.path(), "rec 1.tickwave", b"rec"),
            sidecar: None,
            modules: Vec::new(),
        };
        let page = |at: &At| {
            let mut served =
                Served::new(Box::new(Fake), TOKEN, LAUNCH.into(), files(), PORT).unwrap();
            served.open_at(at);
            served.page
        };
        // The recording's address is escaped twice, as a path in a query value.
        let plain = format!("/open.html?src={TOKEN}/rec%25201.tickwave&local");
        assert_eq!(page(&At::default()), plain);
        let at = At {
            annotation: Some("swd/read/377094557".into()),
            window: Some(("377.1 ms".into(), "378ms".into())),
            persistence: Some("rails & rises".into()),
            ..At::default()
        };
        assert_eq!(
            page(&at),
            format!(
                "/open.html?src={TOKEN}/rec%25201.tickwave&annotation=swd%2Fread%2F377094557\
                 &window=377.1%20ms%20378ms&persistence=rails%20%26%20rises&local"
            )
        );
        let only_window = At {
            window: Some(("1000".into(), "2000".into())),
            cursors: vec!["1.5us".into(), "-20".into()],
            ..At::default()
        };
        assert_eq!(
            page(&only_window),
            format!(
                "/open.html?src={TOKEN}/rec%25201.tickwave&window=1000%202000&cursors=1.5us%20-20&local"
            )
        );
    }

    #[test]
    fn serves_the_site_at_the_root() {
        let (_dir, router) = served();
        run(async {
            let (status, headers, body) = get(&router, "/open.html", &[]).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(headers[header::CONTENT_TYPE], "text/html");
            assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
            assert_eq!(body, b"open");
            assert_eq!(get(&router, "/", &[]).await.2, b"index");
            assert_eq!(get(&router, "/docs/", &[]).await.2, b"docs");
            assert_eq!(
                get(&router, "/secret.txt", &[]).await.0,
                StatusCode::NOT_FOUND
            );
        });
    }

    #[test]
    fn answers_loopback_hosts_on_its_port_only() {
        assert!(on_port("127.0.0.1:4000", PORT));
        assert!(on_port("localhost:4000", PORT));
        assert!(on_port("LocalHost:4000", PORT));
        assert!(on_port("[::1]:4000", PORT));
        assert!(on_port("[::1]", 80));
        assert!(on_port("localhost", 80));
        assert!(!on_port("[::1]", PORT));
        assert!(!on_port("localhost", PORT));
        assert!(!on_port("127.0.0.1:4001", PORT));
        assert!(!on_port("127.0.0.1:99999", PORT));
        assert!(!on_port("evil.example:4000", PORT));
        assert!(!on_port("127.0.0.1.evil.example:4000", PORT));
        assert!(!on_port("localhost.evil.example:4000", PORT));
        let (_dir, router) = writable(true);
        run(async {
            for host in [
                &[("host", "evil.example:4000")][..],
                &[("host", "127.0.0.1:4001")],
                &[],
            ] {
                let (status, ..) =
                    send(&router, Method::GET, "/open.html", host, Body::empty()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{host:?}");
                let (status, ..) = send(&router, Method::GET, HAND_AT, host, Body::empty()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{host:?}");
            }
            let mut wrong = page_headers(&[("if-match", "\"x\"")]);
            wrong[0] = ("host", "127.0.0.1:4001");
            wrong[1] = ("origin", "http://127.0.0.1:4001");
            assert_eq!(
                put(&router, HAND_AT, &wrong, swd()).await.0,
                StatusCode::FORBIDDEN
            );
        });
    }

    #[test]
    fn refuses_two_files_of_one_name() {
        let named = |name: &str| Named {
            name: name.into(),
            path: PathBuf::from(name),
        };
        let files = Files {
            recording: named("rec.tickwave"),
            sidecar: Some(Sidecar {
                hand: named("rec.toml"),
                included: vec![named("rec.tickwave")],
                exists: true,
                check: None,
            }),
            modules: vec![],
        };
        assert!(Served::new(Box::new(Fake), TOKEN, LAUNCH.into(), files, PORT).is_err());
    }

    /// Two builds of a module have one file name, and each its own address.
    #[test]
    fn modules_of_one_name_are_each_served() {
        let dir = tempfile::tempdir().unwrap();
        let build = |of: &str| {
            fs::create_dir(dir.path().join(of)).unwrap();
            write(&dir.path().join(of), "one wire.wasm", of.as_bytes())
        };
        let files = Files {
            recording: write(dir.path(), "rec.tickwave", b"rec"),
            sidecar: None,
            modules: vec![build("debug"), build("release")],
        };
        let served = Served::new(Box::new(Fake), TOKEN, LAUNCH.into(), files, PORT).unwrap();
        let module = |n| format!("&module={TOKEN}/{n}/one%2520wire.wasm");
        let ends = module(0) + &module(1) + "&local";
        assert!(served.page.ends_with(&ends), "{}", served.page);
        let router = router(served);
        run(async {
            for (n, of) in ["debug", "release"].into_iter().enumerate() {
                let at = format!("/{TOKEN}/{n}/one%20wire.wasm");
                assert_eq!(get(&router, &at, &[]).await.2, of.as_bytes());
            }
        });
    }

    /// The sidecar's text, and its ETag from a GET.
    async fn current(router: &Router) -> (String, String) {
        let (status, headers, body) = get(router, HAND_AT, &[]).await;
        assert_eq!(status, StatusCode::OK);
        let etag = headers[header::ETAG].to_str().unwrap().to_owned();
        (String::from_utf8(body).unwrap(), etag)
    }

    #[test]
    fn a_save_replaces_the_sidecar_and_answers_its_new_etag() {
        let (dir, router) = writable(true);
        run(async {
            let (text, etag) = current(&router).await;
            assert_eq!(
                (text.as_str(), etag.as_str()),
                (swd().as_str(), quoted_hash(&swd()).as_str())
            );
            let new = hand(r#""rec 1.swd.jsonl""#, "id = \"renamed\"\nstart = 11");
            let (status, headers, _) = put(
                &router,
                HAND_AT,
                &page_headers(&[("if-match", &etag)]),
                new.clone(),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            let saved = headers[header::ETAG].to_str().unwrap().to_owned();
            assert_ne!(saved, etag);
            assert_eq!(current(&router).await, (new.clone(), saved.clone()));
            assert_eq!(
                fs::read_to_string(dir.path().join("rec 1.annotations.toml")).unwrap(),
                new
            );
            // The page's copy is now stale; the new ETag saves, with a charset.
            let (status, ..) = put(
                &router,
                HAND_AT,
                &page_headers(&[("if-match", &etag)]),
                swd(),
            )
            .await;
            assert_eq!(status, StatusCode::PRECONDITION_FAILED);
            let with_charset = [
                ("host", "localhost:4000"),
                ("origin", "http://localhost:4000"),
                ("content-type", "application/toml; charset=UTF-8"),
                ("if-match", &saved),
            ];
            assert_eq!(
                put(&router, HAND_AT, &with_charset, swd()).await.0,
                StatusCode::OK
            );
            assert_eq!(current(&router).await.0, swd());
            // No temporary file is left beside it.
            let mut names: Vec<String> = fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            assert_eq!(
                names,
                [
                    "rec 1.annotations.toml",
                    "rec 1.other.jsonl",
                    "rec 1.swd.jsonl",
                    "rec 1.tickwave"
                ]
            );
        });
    }

    #[test]
    fn a_save_creates_a_sidecar_that_is_not_there() {
        let (dir, router) = writable(false);
        run(async {
            assert_eq!(get(&router, HAND_AT, &[]).await.0, StatusCode::NOT_FOUND);
            let new = hand("", "id = \"first\"\nstart = 10");
            let (status, ..) = put(
                &router,
                HAND_AT,
                &page_headers(&[("if-match", "\"x\"")]),
                new.clone(),
            )
            .await;
            assert_eq!(status, StatusCode::PRECONDITION_FAILED);
            let (status, headers, _) = put(
                &router,
                HAND_AT,
                &page_headers(&[("if-none-match", "*")]),
                new.clone(),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED);
            let etag = headers[header::ETAG].to_str().unwrap().to_owned();
            assert_eq!(current(&router).await, (new.clone(), etag));
            assert_eq!(
                fs::read_to_string(dir.path().join("rec 1.annotations.toml")).unwrap(),
                new
            );
            let (status, ..) = put(
                &router,
                HAND_AT,
                &page_headers(&[("if-none-match", "*")]),
                new,
            )
            .await;
            assert_eq!(status, StatusCode::PRECONDITION_FAILED);
        });
    }

    /// Asserts a save of `body` with `headers` to `path` is refused with `status`, and that the
    /// sidecar is as it was.
    async fn refused(
        router: &Router,
        path: &str,
        headers: &[(&str, &str)],
        body: impl Into<Body>,
        status: StatusCode,
    ) -> String {
        let before = current(router).await;
        let (got, _, why) = put(router, path, headers, body).await;
        assert_eq!(got, status, "{headers:?}: {why}");
        assert_eq!(current(router).await, before);
        why
    }

    #[test]
    fn a_save_from_another_origin_is_refused() {
        let (_dir, router) = writable(true);
        run(async {
            let etag = current(&router).await.1;
            for origin in [
                None,
                Some("null"),
                Some("http://evil.example:4000"),
                Some("http://127.0.0.1:4001"),
                Some("https://127.0.0.1:4000"),
                Some("http://127.0.0.1:4000/"),
                // Loopback and the right port, but not the host the request names.
                Some("http://localhost:4000"),
            ] {
                let mut headers = page_headers(&[("if-match", &etag)]);
                headers.remove(1);
                if let Some(origin) = origin {
                    headers.push(("origin", origin));
                }
                refused(&router, HAND_AT, &headers, swd(), StatusCode::FORBIDDEN).await;
            }
        });
    }

    #[test]
    fn a_save_outside_the_token_is_refused() {
        let (_dir, router) = writable(true);
        run(async {
            let etag = current(&router).await.1;
            let headers = page_headers(&[("if-match", &etag)]);
            for path in [
                "/00000000000000000000000000000000/rec%201.annotations.toml",
                "/rec%201.annotations.toml",
                "/open.html",
            ] {
                refused(&router, path, &headers, swd(), StatusCode::FORBIDDEN).await;
            }
        });
    }

    #[test]
    fn a_save_to_any_file_but_the_sidecar_is_refused() {
        let (dir, router) = writable(true);
        run(async {
            let etag = current(&router).await.1;
            let headers = page_headers(&[("if-match", &etag)]);
            for name in [
                "rec%201.tickwave",
                "rec%201.swd.jsonl",
                "rec%201.other.jsonl",
                "new.toml",
            ] {
                let path = format!("/{TOKEN}/{name}");
                refused(
                    &router,
                    &path,
                    &headers,
                    swd(),
                    StatusCode::METHOD_NOT_ALLOWED,
                )
                .await;
            }
            assert_eq!(
                fs::read(dir.path().join("rec 1.tickwave")).unwrap(),
                b"not read"
            );
            assert!(!dir.path().join("new.toml").exists());
        });
        // A sidecar with problems: the page can't save over it.
        let (dir, router) = served();
        run(async {
            let etag = quoted_hash("hand");
            let headers = page_headers(&[("if-match", &etag)]);
            let (status, ..) = put(&router, HAND_AT, &headers, swd()).await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
            assert_eq!(
                fs::read(dir.path().join("rec 1.annotations.toml")).unwrap(),
                b"hand"
            );
        });
    }

    #[test]
    fn a_save_is_toml_by_its_content_type() {
        let (_dir, router) = writable(true);
        run(async {
            let etag = current(&router).await.1;
            for kind in [
                None,
                Some("text/plain"),
                Some("application/x-www-form-urlencoded"),
                Some("multipart/form-data; boundary=x"),
                Some("application/toml; charset=latin1"),
                Some("application/toml; boundary=x"),
                Some("application/tomlx"),
            ] {
                let mut headers = page_headers(&[("if-match", &etag)]);
                headers.remove(2);
                if let Some(kind) = kind {
                    headers.push(("content-type", kind));
                }
                refused(
                    &router,
                    HAND_AT,
                    &headers,
                    swd(),
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                )
                .await;
            }
        });
    }

    #[test]
    fn a_save_is_at_most_a_mebibyte() {
        let (_dir, router) = writable(true);
        run(async {
            let etag = current(&router).await.1;
            let headers = page_headers(&[("if-match", &etag)]);
            let over = vec![b'#'; MAX_SAVE + 1];
            refused(
                &router,
                HAND_AT,
                &headers,
                over,
                StatusCode::PAYLOAD_TOO_LARGE,
            )
            .await;
            let declared = [headers.as_slice(), &[("content-length", "1048577")]].concat();
            refused(
                &router,
                HAND_AT,
                &declared,
                Body::empty(),
                StatusCode::PAYLOAD_TOO_LARGE,
            )
            .await;
            // 1 MiB exactly passes the cap and reaches the check.
            let at = vec![b'x'; 1 << 20];
            let why = refused(&router, HAND_AT, &headers, at, StatusCode::BAD_REQUEST).await;
            assert!(why.starts_with("the TOML file: "), "{why}");
            let why = refused(
                &router,
                HAND_AT,
                &headers,
                vec![0xff, 0xfe],
                StatusCode::BAD_REQUEST,
            )
            .await;
            assert_eq!(why, "a sidecar's text is UTF-8\n");
        });
    }

    #[test]
    fn a_save_needs_a_precondition_that_holds() {
        let (_dir, router) = writable(true);
        run(async {
            let etag = current(&router).await.1;
            refused(
                &router,
                HAND_AT,
                &page_headers(&[]),
                swd(),
                StatusCode::PRECONDITION_REQUIRED,
            )
            .await;
            let weak = format!("W/{etag}");
            for precondition in [
                [("if-match", "\"0000\"")],
                [("if-match", "*")],
                [("if-match", &weak)],
                [("if-none-match", "*")],
                [("if-none-match", "\"0000\"")],
            ] {
                let headers = page_headers(&precondition);
                refused(
                    &router,
                    HAND_AT,
                    &headers,
                    swd(),
                    StatusCode::PRECONDITION_FAILED,
                )
                .await;
            }
            // Both: the file exists, so If-None-Match fails.
            let both = page_headers(&[("if-match", &etag), ("if-none-match", "*")]);
            refused(
                &router,
                HAND_AT,
                &both,
                swd(),
                StatusCode::PRECONDITION_FAILED,
            )
            .await;
            // One of a list.
            let list = format!("\"0000\", {etag}");
            let (status, ..) = put(
                &router,
                HAND_AT,
                &page_headers(&[("if-match", &list)]),
                swd(),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
        });
    }

    #[test]
    fn a_save_keeps_the_include_list_on_disk() {
        let (_dir, router) = writable(true);
        run(async {
            let etag = current(&router).await.1;
            let headers = page_headers(&[("if-match", &etag)]);
            let annotation = "id = \"first\"\nstart = 10";
            for include in [
                "",
                r#""rec 1.swd.jsonl", "rec 1.other.jsonl""#,
                r#""rec 1.other.jsonl""#,
            ] {
                let why = refused(
                    &router,
                    HAND_AT,
                    &headers,
                    hand(include, annotation),
                    StatusCode::BAD_REQUEST,
                )
                .await;
                assert!(
                    why.contains("the sidecar on disk [\"rec 1.swd.jsonl\"]"),
                    "{why}"
                );
            }
        });
    }

    /// The first sidecar of a recording that has one inside goes beside it with the files it includes.
    #[test]
    fn a_first_save_puts_what_the_recording_has_inside_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let inside = vec![("rec 1.swd.jsonl".to_owned(), generated("swd"))];
        let router = served_in(dir.path(), None, inside);
        let new = page_headers(&[("if-none-match", "*")]);
        let refused = async |text: String| {
            let (status, _, why) = put(&router, HAND_AT, &new, text).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            why
        };
        run(async {
            // It has to include them, as the page can't take one out.
            let none = hand("", "id = \"first\"\nstart = 10");
            let why = refused(none).await;
            assert!(
                why.contains("the sidecar in the recording [\"rec 1.swd.jsonl\"]"),
                "{why}"
            );
            fs::write(at("rec 1.swd.jsonl"), "another").unwrap();
            let why = refused(swd()).await;
            assert!(why.contains("another is there"), "{why}");
            assert!(!at("rec 1.annotations.toml").exists());

            fs::remove_file(at("rec 1.swd.jsonl")).unwrap();
            let (status, headers, _) = put(&router, HAND_AT, &new, swd()).await;
            assert_eq!(status, StatusCode::CREATED);
            assert_eq!(
                fs::read_to_string(at("rec 1.annotations.toml")).unwrap(),
                swd()
            );
            let there = fs::read_to_string(at("rec 1.swd.jsonl")).unwrap();
            assert_eq!(there, generated("swd"));
            let file = format!("/{TOKEN}/rec%201.swd.jsonl");
            assert_eq!(get(&router, &file, &[]).await.0, StatusCode::OK);

            // From then on what is on disk counts.
            fs::write(at("rec 1.swd.jsonl"), there + "\n").unwrap();
            let etag = headers["etag"].to_str().unwrap();
            let (status, ..) = put(
                &router,
                HAND_AT,
                &page_headers(&[("if-match", etag)]),
                swd(),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
        });
    }

    /// What an agent's first note leaves: its file, and the person's with a line that includes it.
    fn agent_adds(dir: &Path, includes: &str) -> String {
        fs::write(dir.join("rec 1.agent.jsonl"), generated("agent")).unwrap();
        let hand = hand(includes, "id = \"first\"\nstart = 10\nend = 20");
        fs::write(dir.join("rec 1.annotations.toml"), &hand).unwrap();
        hand
    }

    #[test]
    fn a_save_and_a_programs_notes_are_both_kept() {
        let (dir, router) = writable(true);
        let agents = format!("/{TOKEN}/rec%201.agent.jsonl");
        run(async {
            // There, and not the page's to read until the sidecar includes it.
            fs::write(dir.path().join("rec 1.agent.jsonl"), generated("agent")).unwrap();
            assert_eq!(get(&router, &agents, &[]).await.0, StatusCode::NOT_FOUND);
            let etag = current(&router).await.1;
            let with = agent_adds(dir.path(), r#""rec 1.swd.jsonl", "rec 1.agent.jsonl""#);
            let headers = page_headers(&[("if-match", &etag)]);
            let (status, ..) = put(&router, HAND_AT, &headers, swd()).await;
            assert_eq!(status, StatusCode::PRECONDITION_FAILED);

            let (text, etag) = current(&router).await;
            assert_eq!(text, with);
            assert_eq!(get(&router, &agents, &[]).await.0, StatusCode::OK);
            // The program's next note is in its own file alone.
            let more = generated("agent") + "{\"id\": \"runt/7\", \"start\": 7}\n";
            fs::write(dir.path().join("rec 1.agent.jsonl"), &more).unwrap();
            let headers = page_headers(&[("if-match", &etag)]);
            let alias = |id| format!("{with}\n[[annotation]]\nid = \"it\"\nref = \"agent/{id}\"\n");
            let gone = alias("runt/8");
            refused(&router, HAND_AT, &headers, gone, StatusCode::BAD_REQUEST).await;
            let (status, ..) = put(&router, HAND_AT, &headers, alias("runt/7")).await;
            assert_eq!(status, StatusCode::OK);
            let agent = fs::read_to_string(dir.path().join("rec 1.agent.jsonl")).unwrap();
            assert_eq!(agent, more);
        });
    }

    /// A sidecar can come from anyone: what it names is served from beside it or not at all.
    #[test]
    fn an_include_elsewhere_is_not_served() {
        let (dir, router) = writable(true);
        let folder = dir.path().join("sub");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("x.jsonl"), "secret").unwrap();
        agent_adds(
            dir.path(),
            r#""rec 1.swd.jsonl", "sub/x.jsonl", "rec 1.agent.jsonl""#,
        );
        run(async {
            let at = |name: &str| format!("/{TOKEN}/{name}");
            let status = get(&router, &at("rec%201.agent.jsonl"), &[]).await.0;
            assert_eq!(status, StatusCode::OK);
            for name in ["sub/x.jsonl", "sub%2Fx.jsonl"] {
                let status = get(&router, &at(name), &[]).await.0;
                assert_eq!(status, StatusCode::NOT_FOUND, "{name}");
            }
        });
    }

    /// A program can take out a note that a save refers to after `put` has checked the save.
    #[test]
    fn a_save_is_checked_again_as_it_takes_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rec.annotations.toml");
        fs::write(&path, "old").unwrap();
        for (checks, holds) in [(false, "old"), (true, "new")] {
            let save = Save {
                name: String::new(),
                path: path.clone(),
                check: Box::new(move |_| {
                    if checks {
                        Ok(Vec::new())
                    } else {
                        Err(Vec::new())
                    }
                }),
                lock: Mutex::new(()),
            };
            assert_eq!(save.write("new", Some(&etag(b"old")), &[]).unwrap(), checks);
            assert_eq!(fs::read_to_string(&path).unwrap(), holds);
        }
    }

    #[test]
    fn a_page_opened_with_no_sidecar_reloads_with_the_one_there_since() {
        let (dir, router) = writable(false);
        run(async {
            let at = get(&router, LAUNCH, &[]).await.1[header::LOCATION].clone();
            let at = at.to_str().unwrap();
            assert_eq!(get(&router, at, &[]).await.0, StatusCode::OK);
            agent_adds(dir.path(), r#""rec 1.agent.jsonl""#);
            let headers = page_headers(&[("if-none-match", "*")]);
            let (status, ..) = put(
                &router,
                HAND_AT,
                &headers,
                hand("", "id = \"mine\"\nstart = 1"),
            )
            .await;
            assert_eq!(status, StatusCode::PRECONDITION_FAILED);
            let (status, headers, _) = get(&router, at, &[]).await;
            assert_eq!(status, StatusCode::SEE_OTHER);
            let to = headers[header::LOCATION].to_str().unwrap();
            let sidecar = format!("{TOKEN}/rec%25201.annotations.toml");
            assert!(to.contains(&format!("annotations={sidecar}&src=")), "{to}");
            assert!(to.contains(&format!("&save={sidecar}&local")), "{to}");
            assert_eq!(get(&router, to, &[]).await.0, StatusCode::OK);
        });
    }

    #[test]
    fn a_save_that_does_not_check_is_refused_with_its_problems() {
        let (_dir, router) = writable(true);
        run(async {
            let etag = current(&router).await.1;
            let headers = page_headers(&[("if-match", &etag)]);
            let bad = hand(
                r#""rec 1.swd.jsonl""#,
                "id = \"first\"\nstart = 2000000\nchannels = [\"NOPE\"]",
            );
            let why = refused(&router, HAND_AT, &headers, bad, StatusCode::BAD_REQUEST).await;
            assert_eq!(
                why,
                "annotation 1: ticks 2000000 to 2000000 fall outside the capture, 0..1000000\n\
                 annotation 1: no channel \"NOPE\"\n"
            );
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_save_through_a_symlink_keeps_the_link_and_the_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, router) = writable(true);
        let path = dir.path();
        let real = path.join("kept");
        fs::create_dir(&real).unwrap();
        fs::rename(path.join("rec 1.annotations.toml"), real.join("real.toml")).unwrap();
        fs::set_permissions(real.join("real.toml"), fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink("kept/real.toml", path.join("rec 1.annotations.toml")).unwrap();
        run(async {
            let etag = current(&router).await.1;
            let new = hand(r#""rec 1.swd.jsonl""#, "id = \"through\"\nstart = 12");
            let (status, ..) = put(
                &router,
                HAND_AT,
                &page_headers(&[("if-match", &etag)]),
                new.clone(),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            let link = path.join("rec 1.annotations.toml");
            assert!(
                fs::symlink_metadata(&link)
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            assert_eq!(fs::read_link(&link).unwrap(), Path::new("kept/real.toml"));
            assert_eq!(fs::read_to_string(real.join("real.toml")).unwrap(), new);
            let mode = fs::metadata(real.join("real.toml"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o7777, 0o640);
            let left: Vec<_> = fs::read_dir(&real)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            assert_eq!(left, ["real.toml"]);
        });
    }

    /// An editor's save that lands after the page's is taken and before it is written, as the check
    /// between them runs: the page's is refused and the editor's stays, over a file and as the
    /// first there.
    #[test]
    fn an_editors_save_during_the_pages_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.toml");
        let editor = path.clone();
        let save = Save {
            name: "a.toml".into(),
            path: path.clone(),
            check: Box::new(move |_| {
                fs::write(&editor, "the editor's").unwrap();
                Ok(Vec::new())
            }),
            lock: Mutex::new(()),
        };
        let first = save.put("the page's", None, Some("*"));
        assert_eq!(first.status(), StatusCode::PRECONDITION_FAILED);
        assert_eq!(fs::read_to_string(&path).unwrap(), "the editor's");
        fs::write(&path, "both have").unwrap();
        let next = save.put("the page's", Some(&etag(b"both have")), None);
        assert_eq!(next.status(), StatusCode::PRECONDITION_FAILED);
        assert_eq!(fs::read_to_string(&path).unwrap(), "the editor's");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    /// The first save through a link to a file that isn't there makes the file and keeps the link.
    #[cfg(unix)]
    #[test]
    fn a_first_save_through_a_link_makes_the_file_it_leads_to() {
        let (dir, router) = writable(false);
        let link = dir.path().join("rec 1.annotations.toml");
        std::os::unix::fs::symlink("real.toml", &link).unwrap();
        run(async {
            let new = hand("", "id = \"first\"\nstart = 12");
            let headers = page_headers(&[("if-none-match", "*")]);
            let (status, _, body) = put(&router, HAND_AT, &headers, new.clone()).await;
            assert_eq!(status, StatusCode::CREATED, "{body:?}");
            assert!(link.is_symlink());
            let real = dir.path().join("real.toml");
            assert_eq!(fs::read_to_string(real).unwrap(), new);
        });
    }

    /// A recording's header at 1 GS/s, 1 ms long, with digital SWCLK and SWDIO.
    fn header() -> Header {
        let digital = |name: &str| ChannelHeader {
            name: name.into(),
            source_name: name.into(),
            source: 0,
            data: ChannelKind::Digital {
                initial: true,
                end: 1_000_000,
                edges: 10,
                gaps: Vec::new(),
                gap_count: None,
            },
            shaping: Default::default(),
            overview_shift: None,
            blocks: 1,
            overview_blocks: Vec::new(),
            codec: None,
            requires: Vec::new(),
        };
        Header {
            timebase: escapement_tickwave_format::model::Ratio::integer(1_000_000_000).unwrap(),
            length: 1_000_000,
            channels: vec![digital("SWCLK"), digital("SWDIO")],
            derived: Vec::new(),
            sources: vec![SourceHeader::new(
                SourceFormat::Vcd,
                escapement_tickwave_format::model::Ratio::integer(1_000_000_000).unwrap(),
            )],
            title: None,
            meta: Default::default(),
            content_id: "blake3:00ff000000000000000000000000000000000000000000000000000000000000"
                .parse()
                .unwrap(),
            overview_shift: 12,
            annotation_parts: None,
            auxiliary: None,
            requires: Vec::new(),
        }
    }

    const HAND: &str = "format = \"tickwave-annotations/1\"\nrecording_id = \
                        \"blake3:00ff000000000000000000000000000000000000000000000000000000000000\"\n";

    #[test]
    fn the_page_may_save_a_sidecar_that_checks() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        fs::write(dir.path().join("rec.annotations.toml"), HAND).unwrap();
        let sidecar = sidecar_for(&header(), &recording, None, || Ok(None))
            .unwrap()
            .unwrap();
        assert!(sidecar.exists);
        assert_eq!(sidecar.hand.name, "rec.annotations.toml");
        let check = sidecar.check.expect("a sidecar that checks may be saved");
        assert_eq!(check(HAND), Ok(vec![]));
    }

    #[test]
    fn the_page_may_not_save_over_a_sidecar_with_problems() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        let given = dir.path().join("other.toml");
        fs::write(&given, HAND.replace("00ff", "11ff")).unwrap();
        let sidecar = sidecar_for(&header(), &recording, Some(&given), || Ok(None))
            .unwrap()
            .unwrap();
        assert!(sidecar.exists);
        assert_eq!(sidecar.hand.name, "other.toml");
        assert!(sidecar.check.is_none());
    }

    #[test]
    fn the_page_starts_a_sidecar_beside_the_recording_when_there_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        let sidecar = sidecar_for(&header(), &recording, None, || Ok(None))
            .unwrap()
            .unwrap();
        assert!(!sidecar.exists);
        assert_eq!(sidecar.hand.path, dir.path().join("rec.annotations.toml"));
        assert!(sidecar.included.is_empty());
        let check = sidecar.check.expect("the page may start one");
        assert_eq!(check(HAND), Ok(vec![]));
        // Something else by that name: nothing to show, and nowhere to save.
        fs::create_dir(dir.path().join("rec.annotations.toml")).unwrap();
        assert!(
            sidecar_for(&header(), &recording, None, || Ok(None))
                .unwrap()
                .is_none()
        );
    }

    /// What a test's log lines go to.
    #[derive(Clone, Default)]
    struct Said(Arc<std::sync::Mutex<Vec<u8>>>);

    impl io::Write for Said {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// ANNOTATIONS.md, "Versions": the page names what it leaves out of a later version's sidecar,
    /// and so does the command that serves it. The page may still save it.
    #[test]
    fn a_later_versions_sidecar_is_served_and_what_is_left_out_named() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        let hand = HAND.replacen("annotations/1", "annotations/1.9", 1) + "zap = 1\n";
        fs::write(dir.path().join("rec.annotations.toml"), hand).unwrap();
        let said = Said::default();
        let writer = said.clone();
        let log = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .finish();
        let sidecar = tracing::subscriber::with_default(log, || {
            sidecar_for(&header(), &recording, None, || Ok(None))
        });
        assert!(sidecar.unwrap().unwrap().check.is_some());
        let said = String::from_utf8(said.0.lock().unwrap().clone()).unwrap();
        let named = "rec.annotations.toml: the TOML file: \"tickwave-annotations/1.9\" is newer \
                     than this reader, which leaves out zap";
        assert!(said.contains(named), "{said}");
    }

    #[test]
    fn a_sidecar_named_that_is_not_there_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        let given = dir.path().join("missing.toml");
        let e = sidecar_for(&header(), &recording, Some(&given), || Ok(None))
            .err()
            .expect("refused");
        assert!(e.to_string().starts_with("reading "), "{e}");
    }
}
