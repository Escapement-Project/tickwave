use std::net::SocketAddr;

use axum::http::StatusCode;
use escapement_tickwave_viewing::{Reply, Viewer};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use super::*;
use crate::open::tests::{TOKEN, run, served_at};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A server of `rec 1.tickwave` on a port of its own, and its pages.
struct Server {
    dir: tempfile::TempDir,
    at: SocketAddr,
    pages: Arc<Pages>,
}

async fn server() -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let (dir, served) = served_at(at.port());
    let pages = Arc::clone(&served.pages);
    tokio::spawn(async move { axum::serve(listener, super::super::router(served)).await });
    Server { dir, at, pages }
}

impl Server {
    /// Dials `path` as a page whose Host and Origin are these; None sends no Origin.
    async fn dial(&self, path: &str, host: &str, origin: Option<&str>) -> Result<Socket, Error> {
        let mut request = format!("ws://{}{path}", self.at).into_client_request()?;
        let headers = request.headers_mut();
        headers.insert("host", host.parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        connect_async(request).await.map(|(socket, _)| socket)
    }

    /// The page this server serves.
    async fn page(&self) -> Socket {
        let host = self.at.to_string();
        let origin = format!("http://{host}");
        let path = format!("/{TOKEN}/");
        self.dial(&path, &host, Some(&origin)).await.unwrap()
    }

    /// What the pages say to a program that asks now.
    async fn ask(&self) -> Reply {
        let pages = Arc::clone(&self.pages);
        let asked = tokio::task::spawn_blocking(move || pages.show());
        asked.await.unwrap()
    }

    /// Until `n` pages are open.
    async fn open(&self, n: usize) {
        for _ in 0..500 {
            if self.pages.lock().len() == n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("{n} pages open, not {}", self.pages.lock().len());
    }
}

/// Answers the next question on `socket` with `said`.
async fn answer(socket: &mut Socket, said: &str) {
    let number = socket.next().await.unwrap().unwrap().into_text().unwrap();
    let said = Message::text(format!("{number} {said}"));
    socket.send(said).await.unwrap();
}

/// What a page says of a view with everything on it.
fn shows() -> Value {
    json!({"shows": {
        "id": "blake3:00ff",
        "timebase": [50_000_000, 1],
        "step": [1, 1],
        "window": [0, 5_000],
        "selection": [1_000, 2_000],
        "item": {"citation": "tx/byte/1000", "label": "0x65 'e'", "start": 1_000, "end": null},
        "cursors": [1_500, null],
        "channels": ["TX", "RX"],
        "tables": [{"id": "tx", "decoder": "uart", "version": 1, "label": null,
                    "inputs": {"line": "TX"}, "settings": {"baud": 57600}},
                   {"id": "rx", "decoder": "uart", "version": 1, "label": null,
                    "inputs": {"line": "RX"}, "settings": {}}],
        "saved": [{"id": "tx", "decoder": "uart", "version": 1, "label": null,
                   "inputs": {"line": "TX"}, "settings": {"baud": 115200}}],
        "stopped": {"rx": "no channel RX"},
        "persistence": {"id": "eye", "label": "Bits", "window": [-50, 50], "selection": [-5, 5],
                        "cursors": [null, 7]},
        "unsaved_notes": 2,
        "removed_notes": 1,
        "used": 1_000,
    }})
}

#[test]
fn a_page_is_told_as_it_says_with_the_recordings_path_and_times() {
    run(async {
        let server = server().await;
        let mut page = server.page().await;
        let said = shows().to_string();
        let (reply, ()) = tokio::join!(server.ask(), answer(&mut page, &said));
        assert_eq!(reply.nothing, []);
        let [viewing] = &reply.viewing[..] else {
            panic!("{reply:?}")
        };
        let told = serde_json::to_value(viewing).unwrap();
        let at = |tick: i64, time: &str| json!({"tick": tick, "time": time});
        assert_eq!(viewing.viewer, Viewer::Page);
        let path = server.dir.path().join("rec 1.tickwave");
        assert_eq!(
            told["recording"],
            json!({"name": "rec 1.tickwave", "path": path, "from": null, "id": "blake3:00ff",
                   "saved": true, "made_of": []})
        );
        assert_eq!(
            told["window"],
            json!({"start": at(0, "0 ns"), "end": at(5_000, "100.00 µs"),
                   "length": at(5_000, "100.00 µs")})
        );
        assert_eq!(told["selection"]["start"], at(1_000, "20.00 µs"));
        assert_eq!(told["selection"]["end"], at(2_000, "40.00 µs"));
        assert_eq!(
            told["item"],
            json!({"citation": "tx/byte/1000", "label": "0x65 'e'",
                   "start": at(1_000, "20.00 µs"), "end": null})
        );
        assert_eq!(
            told["cursors"],
            json!({"a": at(1_500, "30.00 µs"), "b": null})
        );
        let names: Vec<_> = viewing.channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["TX", "RX"]);
        assert_eq!(
            told["decoders"],
            json!([
                {"id": "tx", "decoder": "uart", "saved": false, "stopped": null,
                 "changed": {"settings.baud": {"shown": 57600, "saved": 115200}}},
                {"id": "rx", "decoder": "uart", "saved": false, "stopped": "no channel RX",
                 "changed": {}},
            ])
        );
        let recipe = viewing.recipe.as_deref().unwrap();
        assert!(recipe.contains("baud = 57600"), "{recipe}");
        let persistence = &told["persistence"];
        assert_eq!(persistence["id"], "eye");
        assert_eq!(persistence["label"], "Bits");
        assert_eq!(persistence["window"]["start"], at(-50, "−1.00 µs"));
        assert_eq!(persistence["selection"]["end"], at(5, "100 ns"));
        assert_eq!(persistence["cursors"]["b"], at(7, "140 ns"));
        assert_eq!((viewing.unsaved_notes, viewing.removed_notes), (2, 1));
        assert!(viewing.last_used.as_ref().unwrap().contains("01.000"));
        assert!(viewing.at > *viewing.last_used.as_ref().unwrap());
    });
}

#[test]
fn a_page_hears_nothing_until_its_asked_and_then_only_the_question() {
    run(async {
        let server = server().await;
        let mut page = server.page().await;
        let quiet = tokio::time::timeout(Duration::from_millis(200), page.next()).await;
        assert!(quiet.is_err(), "{quiet:?}");
        let asked = tokio::spawn({
            let pages = Arc::clone(&server.pages);
            async move { tokio::task::spawn_blocking(move || pages.show()).await }
        });
        let question = page.next().await.unwrap().unwrap();
        assert_eq!(question, Message::text("1"));
        page.send(Message::text(format!("1 {}", shows())))
            .await
            .unwrap();
        assert_eq!(asked.await.unwrap().unwrap().viewing.len(), 1);
    });
}

#[test]
fn each_page_open_is_told() {
    run(async {
        let server = server().await;
        let (mut one, mut two) = (server.page().await, server.page().await);
        let mut other = shows();
        other["shows"]["window"] = json!([5, 6]);
        let (first, second) = (shows().to_string(), other.to_string());
        let (reply, (), ()) = tokio::join!(
            server.ask(),
            answer(&mut one, &first),
            answer(&mut two, &second)
        );
        let starts: Vec<_> = reply.viewing.iter().map(|v| v.window.start.tick).collect();
        assert_eq!(starts, [0, 5]);
    });
}

/// `reply` says nothing of a view but `why`, and names the recording.
fn nothing_but(reply: &Reply, why: &str) {
    assert_eq!(reply.viewing, []);
    let [asked] = &reply.nothing[..] else {
        panic!("{reply:?}")
    };
    assert!(asked.why.contains(why), "{}", asked.why);
    let recording = asked.recording.as_ref().unwrap();
    assert!(recording.path.as_ref().unwrap().ends_with("rec 1.tickwave"));
}

#[test]
fn with_no_page_open_or_none_any_more_it_says_so() {
    run(async {
        let server = server().await;
        nothing_but(&server.ask().await, "No page has it open");
        let mut page = server.page().await;
        server.open(1).await;
        page.close(None).await.unwrap();
        server.open(0).await;
        nothing_but(&server.ask().await, "No page has it open");
    });
}

#[test]
fn a_page_that_vanishes_as_its_asked_is_gone() {
    run(async {
        let server = server().await;
        let mut page = server.page().await;
        let vanish = async {
            page.next().await.unwrap().unwrap();
            drop(page);
        };
        let (reply, ()) = tokio::join!(server.ask(), vanish);
        nothing_but(&reply, "No page has it open");
    });
}

#[test]
fn a_page_with_nothing_to_show_says_why() {
    run(async {
        let server = server().await;
        let mut page = server.page().await;
        let said = json!({"nothing": "Its recording didn't open"}).to_string();
        let (reply, ()) = tokio::join!(server.ask(), answer(&mut page, &said));
        nothing_but(&reply, "Its recording didn't open");
    });
}

#[test]
fn a_page_that_doesnt_answer_is_said_not_to_and_its_late_answer_is_no_later_questions() {
    run(async {
        let server = server().await;
        let mut page = server.page().await;
        nothing_but(&server.ask().await, "no answer within");
        // Its answer to the first question comes as it's asked another.
        let late = async {
            let first = page.next().await.unwrap().unwrap();
            let second = page.next().await.unwrap().unwrap();
            assert_eq!((first, second), (Message::text("1"), Message::text("2")));
            let mut old = shows();
            old["shows"]["window"] = json!([7, 8]);
            // 99 was never asked.
            for number in [99, 1] {
                page.send(Message::text(format!("{number} {old}")))
                    .await
                    .unwrap();
            }
            page.send(Message::text(format!("2 {}", shows())))
                .await
                .unwrap();
        };
        let (reply, ()) = tokio::join!(server.ask(), late);
        assert_eq!(reply.viewing[0].window.start.tick, 0);
    });
}

#[test]
fn an_answer_that_isnt_one_is_said_to_be_and_never_panics() {
    run(async {
        let server = server().await;
        let mut page = server.page().await;
        let changed = |key: &str, to: Value| {
            let mut said = shows();
            said["shows"][key] = to;
            said.to_string()
        };
        let table = shows()["shows"]["tables"][0].clone();
        let deep = "[".repeat(100_000);
        for said in [
            String::new(),
            "null".into(),
            "{}".into(),
            "[]".into(),
            deep,
            "{\"shows\": {}}".into(),
            changed("timebase", json!([0, 1])),
            changed("timebase", json!([1, 0])),
            changed("window", json!([0.5, 1])),
            changed("window", json!([0, 1e30])),
            changed("window", json!([0])),
            changed("cursors", json!([0, 1, 2])),
            changed("tables", json!([{"id": "tx"}])),
            changed("unsaved_notes", json!(-1)),
        ] {
            let (reply, ()) = tokio::join!(server.ask(), answer(&mut page, &said));
            nothing_but(&reply, "can't be read");
        }
        let many = changed("tables", Value::Array(vec![table; ANALYSES_AT_MOST + 1]));
        let (reply, ()) = tokio::join!(server.ask(), answer(&mut page, &many));
        nothing_but(&reply, "more than 64 decoders");
        // As far out as its numbers go, it's still told.
        let ends = json!([i64::MIN, i64::MAX]);
        let mut far = shows();
        far["shows"]["used"] = json!(u64::MAX);
        for (timebase, step) in [
            ([1, u64::MAX], [u64::MAX, 1]),
            ([u64::MAX, 1], [1, u64::MAX]),
        ] {
            for key in ["window", "selection", "cursors"] {
                far["shows"][key] = ends.clone();
                far["shows"]["persistence"][key] = ends.clone();
            }
            far["shows"]["timebase"] = json!(timebase);
            far["shows"]["step"] = json!(step);
            let said = far.to_string();
            let (reply, ()) = tokio::join!(server.ask(), answer(&mut page, &said));
            assert_eq!(reply.viewing.len(), 1, "{reply:?}");
            assert!(reply.viewing[0].last_used <= Some(reply.viewing[0].at.clone()));
        }
    });
}

#[test]
fn what_a_page_sends_unasked_or_too_long_is_dropped() {
    run(async {
        let server = server().await;
        let mut page = server.page().await;
        for said in ["", "1", "1 {}", "99 {}", "x y"] {
            page.send(Message::text(said)).await.unwrap();
        }
        page.send(Message::binary(vec![0; 1000])).await.unwrap();
        // The server has read them all once it answers this.
        page.send(Message::Ping("read".into())).await.unwrap();
        let heard = page.next().await.unwrap().unwrap();
        assert_eq!(heard, Message::Pong("read".into()));
        let said = shows().to_string();
        let (reply, ()) = tokio::join!(server.ask(), answer(&mut page, &said));
        assert_eq!(reply.viewing.len(), 1);
        // One past the most a report takes: the page's place goes.
        let long = Message::text("x".repeat(MAX_REPORT + 1));
        let _ = page.send(long).await;
        server.open(0).await;
        nothing_but(&server.ask().await, "No page has it open");
    });
}

#[test]
fn only_the_page_served_has_a_place() {
    run(async {
        let server = server().await;
        let host = server.at.to_string();
        let port = server.at.port();
        let own = format!("http://{host}");
        let under = format!("/{TOKEN}/");
        let other = format!("evil.example:{port}");
        let refused = [
            // Another site's page, which a browser lets dial here.
            (&under[..], &host[..], Some("https://evil.example")),
            (&under, &host, Some("null")),
            (&under, &host, None),
            // This machine's, on another port.
            (&under, &host, Some("http://127.0.0.1:1")),
            // A name that was rebound to this machine.
            (&under, &other, Some(&format!("http://{other}")[..])),
        ];
        let status = async |path: &str, host: &str, origin: Option<&str>| match server
            .dial(path, host, origin)
            .await
        {
            Err(Error::Http(response)) => response.status().as_u16(),
            other => panic!("{path} from {origin:?}: {other:?}"),
        };
        for (path, host, origin) in refused {
            let status = status(path, host, origin).await;
            assert_eq!(status, StatusCode::FORBIDDEN.as_u16(), "{host} {origin:?}");
        }
        // And its own, without this run's address.
        let elsewhere = "/00000000000000000000000000000000/";
        for path in [elsewhere, &format!("/{TOKEN}")[..], "/open.html/ws"] {
            assert_eq!(status(path, &host, Some(&own)).await, 404, "{path}");
        }
        assert_eq!(server.pages.lock().len(), 0);
    });
}

#[test]
fn no_more_than_so_many_pages_have_a_place() {
    run(async {
        let server = server().await;
        let mut pages = Vec::new();
        for _ in 0..PAGES {
            pages.push(server.page().await);
        }
        server.open(PAGES).await;
        let host = server.at.to_string();
        let origin = format!("http://{host}");
        let path = format!("/{TOKEN}/");
        let one_more = server.dial(&path, &host, Some(&origin)).await;
        match one_more {
            Err(Error::Http(response)) => assert_eq!(response.status().as_u16(), 503),
            other => panic!("{other:?}"),
        }
        drop(pages.pop());
        server.open(PAGES - 1).await;
        server.page().await;
    });
}

/// More programs than one ask at once: each hears.
#[test]
fn as_many_programs_as_the_listener_answers_are_told_at_once() {
    run(async {
        let server = server().await;
        let mut page = server.page().await;
        let programs: Vec<_> = (0..ASKERS)
            .map(|_| {
                let pages = Arc::clone(&server.pages);
                tokio::task::spawn_blocking(move || pages.show())
            })
            .collect();
        for _ in 0..ASKERS {
            answer(&mut page, &shows().to_string()).await;
        }
        for program in programs {
            assert_eq!(program.await.unwrap().viewing.len(), 1);
        }
    });
}
