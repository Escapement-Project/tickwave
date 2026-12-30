//! The way from an article to its recording in tickwave (`Article::open_in_tickwave`).

use std::path::PathBuf;

use egui::{OutputCommand, Rect, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::view::{Page, WIDE, dressed, filed, go_to, page, read, rests, says};
use super::{READ, swd};
use crate::Article;

const OPEN: &str = "Open swd.tickwave in tickwave";

/// The fixture as a file, whose tickwave-viewer is `program`; with the folder it is in.
fn of_file(program: Option<PathBuf>) -> (Harness<'static, Page>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = filed(dir.path());
    let h = page(WIDE, |ctx| {
        let mut article = Article::open(ctx, &path).unwrap();
        article.finds(program.clone());
        vec![dressed(article)]
    });
    (h, dir)
}

/// Presses the button, for what that frame has the app do.
fn press(h: &mut Harness<'_, Page>) -> Vec<OutputCommand> {
    h.get_by_role_and_label(Role::Button, OPEN)
        .click_accesskit();
    h.step();
    h.output().platform_output.commands.clone()
}

fn button(h: &Harness<'_, Page>) -> Option<Rect> {
    let button = h.query_by_role_and_label(Role::Button, OPEN);
    button.map(|button| button.rect())
}

/// The app opens the file at the stretch on screen, with the cursors and the item selected.
#[cfg(unix)]
#[test]
fn it_opens_in_the_app_as_it_is_on_screen() {
    use std::os::unix::fs::PermissionsExt;
    let bin = tempfile::tempdir().unwrap();
    let program = bin.path().join("tickwave-viewer");
    let says = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.part\" && mv \"$0.part\" \"$0.args\"\n";
    std::fs::write(&program, says).unwrap();
    let runs = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&program, runs).unwrap();
    let (mut h, dir) = of_file(Some(program));
    // Its file here comes before that.
    h.state_mut().articles[0].address("https://e.org/swd.tickwave", None);
    go_to(&mut h, READ);
    h.state_mut().articles[0].set_window(377_000_000..377_200_000);
    h.state_mut().articles[0].set_cursors([Some(377_050_000), Some(377_060_000)]);
    rests(&mut h);
    assert!(press(&mut h).is_empty());
    let said = bin.path().join("tickwave-viewer.args");
    let args = (0..500).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        std::fs::read_to_string(&said).ok()
    });
    let args = args.expect("it starts");
    let file = dir.path().join("swd.tickwave");
    assert_eq!(
        args.lines().collect::<Vec<_>>(),
        [
            &format!("--at={READ}"),
            "--window=377000000..377200000",
            "--cursor=377050000",
            "--cursor=377060000",
            "--",
            file.to_str().unwrap(),
        ]
    );
}

/// Without the app one with an address opens on the Open page, at the note selected.
#[test]
fn without_the_app_it_opens_on_the_page() {
    let mut h = read(WIDE);
    let article = &mut h.state_mut().articles[0];
    article.finds(None);
    article.address("https://e.org/swd.tickwave", Some("https://e.org/swd.toml"));
    go_to(&mut h, "clocked");
    h.state_mut().articles[0].set_window(1000..2000);
    h.state_mut().articles[0].set_cursors([Some(1200), None]);
    rests(&mut h);
    let commands = press(&mut h);
    let [OutputCommand::OpenUrl(open)] = &commands[..] else {
        panic!("{commands:?}");
    };
    assert_eq!(
        open.url,
        "https://escapement-project.github.io/tickwave/open.html\
         ?src=https%3A%2F%2Fe.org%2Fswd.tickwave&annotations=https%3A%2F%2Fe.org%2Fswd.toml\
         &annotation=clocked&window=1000+2000&cursors=1200"
    );
    assert!(open.new_tab);
}

/// It has the button where either can open it, and the app's page may have it left out.
#[test]
fn it_has_a_button_only_where_something_opens_it() {
    let of_bytes = |address: Option<&str>, program: Option<&str>| {
        let mut h = read(WIDE);
        let article = &mut h.state_mut().articles[0];
        article.finds(program.map(PathBuf::from));
        if let Some(address) = address {
            article.address(address, None);
        }
        rests(&mut h);
        button(&h).is_some()
    };
    let secure = Some("https://e.org/swd.tickwave");
    let plain = Some("http://e.org/swd.tickwave");
    let app = Some("/nowhere/tickwave-viewer");
    assert!(!of_bytes(None, app));
    assert!(!of_bytes(None, None));
    assert!(of_bytes(secure, None));
    assert!(of_bytes(plain, app));
    assert!(!of_bytes(plain, None), "the page reads nothing over http");

    let (h, _dir) = of_file(None);
    assert_eq!(button(&h), None);
    let (mut h, _dir) = of_file(app.map(PathBuf::from));
    assert!(button(&h).is_some());
    h.state_mut().articles[0].open_in_tickwave(false);
    rests(&mut h);
    assert_eq!(button(&h), None);
}

/// An app that doesn't start is said, or the page has it in its place.
#[test]
fn one_that_doesnt_start_is_said() {
    let (mut h, _dir) = of_file(Some("/nowhere/tickwave-viewer".into()));
    assert!(press(&mut h).is_empty());
    rests(&mut h);
    assert!(says(&h, "tickwave didn't start: No such file"));
    h.state_mut().articles[0].address("https://e.org/swd.tickwave", None);
    assert_eq!(press(&mut h).len(), 1);
    rests(&mut h);
    assert!(!says(&h, "tickwave didn't start"));
}

/// It stands at the right of the name, which is cut short of it, and on a phone under both.
#[test]
fn it_stands_beside_the_name_or_under_it() {
    let at = |wide: f32| {
        let size = vec2(wide + 16.0, 700.0);
        let name = "a name that goes on and on ".repeat(8);
        let mut h = page(size, |ctx| {
            let mut article = Article::of_bytes(ctx, name.clone(), swd(), None).unwrap();
            article.finds(None);
            article.address("https://e.org/swd.tickwave", None);
            vec![dressed(article)]
        });
        rests(&mut h);
        let opens = format!("Open {name} in tickwave");
        let at = h.get_by_role_and_label(Role::Button, &opens).rect();
        let name = h.get_by_label(&name).rect();
        let all = h.state().at[0];
        assert_eq!(all.size().x, wide);
        assert!(
            (all.right() - at.right() - 14.0).abs() < 1.0,
            "{at:?} {all:?}"
        );
        (name, at)
    };
    let (name, button) = at(700.0);
    assert!(name.right() <= button.left() && button.top() >= name.top());
    assert!(button.top() < name.bottom());
    let (name, button) = at(640.0);
    assert!(button.top() > name.bottom() && name.right() > button.left());
}
