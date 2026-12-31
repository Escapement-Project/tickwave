use super::*;
use escapement_tickwave_words::Marked;

fn said(says: &'static str) -> Said {
    let says = Marked::new(says);
    Said {
        says,
        away: None,
        back: None,
        forth: None,
    }
}

fn file(was: &str, is: &str) -> Changed {
    Changed {
        file: Cut::of(was, is),
        ..Changed::default()
    }
}

fn kept(was: usize, is: usize) -> Changed {
    let stand = |c: usize| {
        Arc::new(RowsStand {
            kept: vec![c],
            ..RowsStand::default()
        })
    };
    Changed {
        rows: Some([stand(was), stand(is)]),
        ..Changed::default()
    }
}

/// `steps` with each of `texts` made of the one before it, each by a press of its own.
fn typed(steps: &mut Steps, texts: &[&'static str]) {
    for (press, pair) in (1..).zip(texts.windows(2)) {
        steps.note(press, said(pair[1]), file(pair[0], pair[1]), pair[1]);
    }
}

/// `text` with the step that `forth` turns, turned.
fn turned(steps: &mut Steps, forth: bool, text: &str) -> Result<String, String> {
    let step = steps.turn(forth).expect("one to turn");
    let cut = step.changed.file.as_ref().expect("of the file");
    if forth {
        cut.within(text)
    } else {
        cut.without(text)
    }
}

#[test]
fn a_cut_takes_a_text_back_and_makes_it_again() {
    let texts = [
        "", "a", "abc", "aXc", "abbc", "abbbc", "bc", "ab", "é", "è", "aéb", "aèb", "aé", "→é",
        "→è→",
    ];
    for was in texts {
        for is in texts {
            let Some(cut) = Cut::of(was, is) else {
                assert_eq!(was, is);
                continue;
            };
            assert_eq!(cut.without(is).as_deref(), Ok(was), "{was:?} to {is:?}");
            assert_eq!(cut.within(was).as_deref(), Ok(is), "{was:?} to {is:?}");
        }
    }
}

#[test]
fn a_cut_leaves_a_text_that_has_changed_since() {
    let cut = Cut::of("one two", "one 2").unwrap();
    let since = Err(CHANGED_SINCE.english().to_owned());
    assert_eq!(cut.without("one two"), since);
    assert_eq!(cut.without("on"), since);
    // Where it was made is as it was, so what came after it stays.
    assert_eq!(cut.without("one 2, three").as_deref(), Ok("one two, three"));
}

#[test]
fn steps_go_back_and_forth_in_turn_and_a_new_one_leaves_nothing_to_make_again() {
    let mut steps = Steps::default();
    typed(&mut steps, &["a", "ab", "abc"]);
    assert_eq!(turned(&mut steps, false, "abc").as_deref(), Ok("ab"));
    assert_eq!(turned(&mut steps, false, "ab").as_deref(), Ok("a"));
    assert!(steps.next(false).is_none());
    assert_eq!(turned(&mut steps, true, "a").as_deref(), Ok("ab"));
    assert_eq!(steps.next(true).unwrap().said.says.english(), "abc");
    steps.note(9, said("other"), file("ab", "x"), "x");
    assert!(steps.next(true).is_none());
    assert_eq!(steps.next(false).unwrap().said.says.english(), "other");
}

#[test]
fn what_one_press_changes_is_one_step_by_its_first_words_and_none_where_it_comes_to_nothing() {
    let mut steps = Steps::default();
    steps.note(1, said("first"), file("a", "ab"), "ab");
    steps.note(1, said("then"), file("ab", "xab"), "xab");
    steps.note(1, said("rows"), kept(0, 1), "xab");
    let step = Arc::clone(steps.next(false).unwrap());
    assert_eq!(step.said.says.english(), "first");
    assert!(step.changed.rows.is_some());
    assert_eq!(turned(&mut steps, false, "xab").as_deref(), Ok("a"));
    assert!(steps.next(false).is_none());

    steps.note(2, said("there"), kept(0, 1), "a");
    assert!(steps.note(2, said("back"), kept(1, 0), "a").is_none());
    assert!(steps.next(false).is_none());
}

#[test]
fn a_step_that_couldnt_be_turned_is_to_turn_again_unless_another_came() {
    let mut steps = Steps::default();
    typed(&mut steps, &["a", "ab"]);
    let step = steps.turn(false).unwrap();
    assert!(steps.unturn(&step, false));
    assert_eq!(steps.next(false).unwrap().said.says.english(), "ab");
    for forth in [false, true] {
        let mut steps = Steps::default();
        typed(&mut steps, &["a", "ab", "abc"]);
        for way in [false, true] {
            let step = steps.turn(way).unwrap();
            if way == forth {
                steps.note(7, said("since"), kept(0, 1), "");
                assert!(!steps.unturn(&step, forth));
                break;
            }
        }
        assert_eq!(steps.next(false).unwrap().said.says.english(), "since");
    }
}

#[test]
fn a_save_that_writes_more_into_the_file_leaves_the_steps_on_both_sides_of_it() {
    let mut steps = Steps::default();
    typed(&mut steps, &["a", "ab", "abc", "abcd"]);
    steps.turn(false);
    steps.rewritten("abc", "abc + view");
    assert_eq!(turned(&mut steps, false, "abc + view").as_deref(), Ok("ab"));
    assert_eq!(turned(&mut steps, true, "ab").as_deref(), Ok("abc + view"));
    assert_eq!(
        turned(&mut steps, true, "abc + view").as_deref(),
        Ok("abcd")
    );
}

#[test]
fn notes_in_another_file_leave_the_steps_that_are_of_none() {
    let mut steps = Steps::default();
    typed(&mut steps, &["a", "ab"]);
    steps.note(8, said("rows"), kept(0, 1), "ab");
    steps.note(9, said("both"), file("ab", "abc"), "abc");
    steps.note(9, said("both"), kept(1, 2), "abc");
    steps.refiled();
    let both = steps.turn(false).unwrap();
    assert_eq!(both.said.says.english(), "both");
    assert!(!both.changed.of_file());
    assert_eq!(steps.turn(false).unwrap().said.says.english(), "rows");
    assert!(steps.next(false).is_none());
}
