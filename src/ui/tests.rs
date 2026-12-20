//! The screen as a state machine, driven through the same handlers the
//! terminal uses, with ratatui's test backend for the drawing.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use tokio::sync::{mpsc, oneshot};

use super::*;
use crate::config::Config;

fn app() -> (App, mpsc::Sender<UiMsg>, mpsc::Receiver<UiMsg>) {
    let dir = tempfile::tempdir().unwrap();
    let config: Config = toml::from_str(
        r#"
[lm_studio]
[planner]
model = "p"
[worker]
model = "w"
"#,
    )
    .unwrap();
    let session = Arc::new(Session::new(&config, dir.keep()));
    let (tx, rx) = mpsc::channel(16);
    (App::new(session, false, false), tx, rx)
}

fn key(app: &mut App, tx: &mpsc::Sender<UiMsg>, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE), tx);
}

fn type_text(app: &mut App, tx: &mpsc::Sender<UiMsg>, text: &str) {
    for c in text.chars() {
        key(app, tx, KeyCode::Char(c));
    }
}

/// Every transcript line waiting to be drawn, as plain text.
fn pending(app: &App) -> String {
    app.out
        .iter()
        .flat_map(|(lines, _)| lines.iter())
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn an_approval_takes_one_key_and_is_noted() {
    let (mut app, tx, _rx) = app();
    let (reply, answer) = oneshot::channel();
    app.on_msg(UiMsg::Ask {
        what: "edit a.rs".into(),
        reply,
    });
    // Ordinary typing is ignored while the question is up.
    key(&mut app, &tx, KeyCode::Char('x'));
    assert!(app.ask.is_some());
    key(&mut app, &tx, KeyCode::Char('a'));
    assert!(app.ask.is_none());
    assert_eq!(answer.blocking_recv().unwrap(), Decision::Always);
    assert!(pending(&app).contains("⎿ allowed for the rest of the session"));
    assert!(
        !pending(&app).contains("edit a.rs"),
        "the tool line already names it"
    );
}

#[test]
fn a_long_question_keeps_its_keys_in_sight() {
    let (mut app, _tx, _rx) = app();
    let (reply, _answer) = oneshot::channel();
    let command = format!("run `cd /somewhere && {}`", "echo step && ".repeat(30));
    app.on_msg(UiMsg::Ask {
        what: command.clone(),
        reply,
    });
    let mut terminal = Terminal::new(TestBackend::new(100, 8)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let rows: Vec<String> = (0..8)
        .map(|y| {
            (0..100)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol().to_string())
                .collect()
        })
        .collect();
    let status = rows.iter().find(|r| r.contains("Allow weft")).unwrap();
    assert!(status.contains("Allow weft to run this?"), "{status}");
    assert!(status.contains("(n) no"), "the keys fit: {status}");
    let screen = rows.join("\n");
    assert!(screen.contains("`cd /somewhere && echo step"), "{screen}");
    assert!(
        !screen.contains("What should weft do?"),
        "no placeholder under a question"
    );

    // A short one stays whole on the status line.
    let (mut app, _tx, _rx) = super::tests::app();
    let (reply, _answer) = oneshot::channel();
    app.on_msg(UiMsg::Ask {
        what: "edit a.rs".into(),
        reply,
    });
    assert_eq!(app.ask_split(100), None);
}

#[test]
fn a_plan_goes_on_enter_revises_on_notes_and_stops_on_esc() {
    let (mut app, tx, _rx) = app();

    let (reply, answer) = oneshot::channel();
    app.on_msg(UiMsg::AskPlan { reply });
    key(&mut app, &tx, KeyCode::Enter);
    assert_eq!(answer.blocking_recv().unwrap(), PlanDecision::Go);

    let (reply, answer) = oneshot::channel();
    app.on_msg(UiMsg::AskPlan { reply });
    type_text(&mut app, &tx, "skip the tests");
    key(&mut app, &tx, KeyCode::Enter);
    assert_eq!(
        answer.blocking_recv().unwrap(),
        PlanDecision::Revise("skip the tests".into())
    );
    assert!(app.input.is_empty(), "the notes left the input box");

    let (reply, answer) = oneshot::channel();
    app.on_msg(UiMsg::AskPlan { reply });
    key(&mut app, &tx, KeyCode::Esc);
    assert_eq!(answer.blocking_recv().unwrap(), PlanDecision::Stop);

    // A slash command at the plan prompt runs as a command; the plan still waits.
    let (reply, mut answer) = oneshot::channel();
    app.on_msg(UiMsg::AskPlan { reply });
    type_text(&mut app, &tx, "/cost");
    key(&mut app, &tx, KeyCode::Enter);
    assert!(app.plan_ask.is_some(), "the plan is still waiting");
    assert!(pending(&app).contains("0 tasks"), "{}", pending(&app));
    assert!(answer.try_recv().is_err());
    drop(answer);
    app.plan_ask = None;

    // A typed yes or no is an answer, not notes.
    let (reply, answer) = oneshot::channel();
    app.on_msg(UiMsg::AskPlan { reply });
    type_text(&mut app, &tx, "Yes");
    key(&mut app, &tx, KeyCode::Enter);
    assert_eq!(answer.blocking_recv().unwrap(), PlanDecision::Go);
    let (reply, answer) = oneshot::channel();
    app.on_msg(UiMsg::AskPlan { reply });
    type_text(&mut app, &tx, "no");
    key(&mut app, &tx, KeyCode::Enter);
    assert_eq!(answer.blocking_recv().unwrap(), PlanDecision::Stop);
    assert!(pending(&app).contains("plan: revise · skip the tests"));
}

#[test]
fn the_slash_menu_narrows_as_you_type() {
    let (mut app, tx, _rx) = app();
    type_text(&mut app, &tx, "/co");
    assert!(app.menu_open());
    let names: Vec<String> = app.menu_items().into_iter().map(|i| i.name).collect();
    assert_eq!(names, ["/compact", "/cost"]);
    // Tab completes the highlighted one; a command that takes no text runs at once.
    key(&mut app, &tx, KeyCode::Down);
    key(&mut app, &tx, KeyCode::Tab);
    assert!(app.input.is_empty());
    assert!(pending(&app).contains("0 tasks"), "{}", pending(&app));
}

#[test]
fn accept_toggles_and_shows_in_the_footer() {
    let (mut app, tx, _rx) = app();
    type_text(&mut app, &tx, "/accept");
    key(&mut app, &tx, KeyCode::Enter);
    assert_eq!(app.mode, Permission::Edits);
    assert!(pending(&app).contains("no longer ask"));

    let backend = TestBackend::new(100, 8);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let screen = terminal.backend().buffer().clone();
    let text: String = screen.content().iter().map(|c| c.symbol()).collect();
    assert!(text.contains("What should weft do?"));
    assert!(text.contains("edits auto"));

    type_text(&mut app, &tx, "/accept");
    key(&mut app, &tx, KeyCode::Enter);
    assert_eq!(app.mode, Permission::Ask);
}

#[test]
fn a_bare_number_after_the_resume_listing_is_a_pick() {
    let (mut app, tx, _rx) = app();
    // Nothing to list yet: a number is still a task, and nothing is picked.
    type_text(&mut app, &tx, "/resume");
    key(&mut app, &tx, KeyCode::Enter);
    assert!(!app.picking_session);
    // With a listing up, "1" means the first session; an unknown number says so.
    app.sessions = vec![Saved {
        id: "20261025-120000".into(),
        ..Default::default()
    }];
    app.picking_session = true;
    type_text(&mut app, &tx, "3");
    key(&mut app, &tx, KeyCode::Enter);
    assert!(
        pending(&app).contains("no session 3 in the list"),
        "{}",
        pending(&app)
    );
    assert!(
        app.running.is_none(),
        "it was not sent to the models as a task"
    );
    assert!(
        !app.picking_session,
        "the listing is spent after one answer"
    );
}

#[test]
fn shift_tab_cycles_the_permission_mode() {
    let (mut app, tx, _rx) = app();
    assert_eq!(app.mode, Permission::Ask);
    let mut seen = vec![];
    for _ in 0..4 {
        key(&mut app, &tx, KeyCode::BackTab);
        seen.push(app.mode);
    }
    assert_eq!(
        seen,
        [
            Permission::Edits,
            Permission::All,
            Permission::Plan,
            Permission::Ask
        ]
    );
    assert!(pending(&app).contains("nothing asks"));
}

#[test]
fn readline_keys_edit_the_input() {
    let (mut app, tx, _rx) = app();
    type_text(&mut app, &tx, "fix the tests");
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let alt = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT);
    app.on_key(alt('b'), &tx);
    app.on_key(ctrl('k'), &tx);
    assert_eq!(&*app.input, "fix the ");
    app.on_key(ctrl('a'), &tx);
    app.on_key(ctrl('f'), &tx);
    app.on_key(ctrl('d'), &tx);
    assert_eq!(&*app.input, "fx the ");
    app.on_key(ctrl('e'), &tx);
    app.on_key(ctrl('u'), &tx);
    assert!(app.input.is_empty() && !app.quit);
}

#[test]
fn ctrl_c_twice_leaves_and_once_clears_the_input() {
    let (mut app, tx, _rx) = app();
    type_text(&mut app, &tx, "half a thought");
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    app.on_key(ctrl_c, &tx);
    assert!(app.input.is_empty() && !app.quit);
    app.on_key(ctrl_c, &tx);
    assert!(!app.quit, "the first press on an empty box only arms");
    app.on_key(ctrl_c, &tx);
    assert!(app.quit);
}

#[test]
fn a_helpers_lines_sit_under_the_delegate_line() {
    use serde_json::json;
    let (mut app, _tx, _rx) = app();
    let start = |id: &str, name: &str, summary: &str| {
        UiMsg::Agent(AgentEvent::ToolStart {
            id: id.into(),
            name: name.into(),
            summary: summary.into(),
            args: json!({}),
        })
    };
    let done = |id: &str, output: &str| {
        UiMsg::Agent(AgentEvent::ToolDone {
            id: id.into(),
            ok: true,
            output: output.into(),
        })
    };
    app.on_msg(start("d1", "delegate", "Delegate write the tests"));
    app.on_msg(start("r1", "read_file", "Read a.rs"));
    app.on_msg(done("r1", "1\tfn main() {}"));
    app.on_msg(done("d1", "Wrote the tests."));
    app.on_msg(start("b1", "bash", "Bash npx vitest run"));
    let text = pending(&app);
    assert!(text.starts_with("⏺ Delegate write the tests"), "{text}");
    assert!(
        text.contains("\n  ⏺ Read a.rs"),
        "the helper's call is indented: {text}"
    );
    assert!(
        text.contains("\n    ⎿ Read 1 line"),
        "and so is its result: {text}"
    );
    assert!(
        text.contains("\n  ⎿ Wrote the tests."),
        "the delegate's own result is not: {text}"
    );
    assert!(
        text.contains("\n⏺ Bash npx vitest run"),
        "back at the margin after: {text}"
    );
}

#[test]
fn a_dropped_file_path_is_a_task_not_a_command() {
    assert_eq!(slash::command_of("/cost"), Some(("/cost", "")));
    assert_eq!(
        slash::command_of("/plan  fix it "),
        Some(("/plan", "fix it"))
    );
    assert_eq!(slash::command_of("/my-cmd x"), Some(("/my-cmd", "x")));
    assert_eq!(slash::command_of("/Users/a/Shot.png what is this"), None);
    assert_eq!(slash::command_of("/var/folders/x/y.png"), None);
    assert_eq!(slash::command_of("/"), None);
    assert_eq!(
        slash::unescape_dropped("/tmp/Screenshot\\ 2026-10-26\\ at\\ 12.09.09\\ AM.png why"),
        "/tmp/Screenshot 2026-10-26 at 12.09.09 AM.png why"
    );
    // No menu pops up for a path, so typing one is not hijacked.
    let (mut app, tx, _rx) = app();
    type_text(&mut app, &tx, "/Users/a");
    assert!(!app.menu_open());
}

#[test]
fn a_resize_shows_the_last_screenful_again_at_the_new_width() {
    let block = |s: &str| (vec![Line::from(s.to_string())], vec![Span::raw("  ")]);
    let shown: std::collections::VecDeque<_> = [
        block("old"),
        block("one two three four five six seven eight"),
        block("last"),
    ]
    .into_iter()
    .collect();
    let text = |pieces: Vec<(Vec<Line<'static>>, Vec<Span<'static>>)>| -> Vec<String> {
        pieces
            .into_iter()
            .flat_map(|(lines, _)| lines)
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    };
    // At 20 columns the long piece takes three rows; four rows leave out "old"
    // and show the long piece whole, its continuations indented.
    assert_eq!(
        text(recent(&shown, 20, 4)),
        ["one two three four", "  five six seven", "  eight", "last"]
    );
    // Two rows: the end of the long piece, then the last.
    assert_eq!(text(recent(&shown, 20, 2)), ["  eight", "last"]);
    assert!(recent(&shown, 20, 0).is_empty());
}

/// An app whose alerts are written down rather than sent.
fn listening() -> (
    App,
    mpsc::Sender<UiMsg>,
    std::sync::Arc<std::sync::Mutex<Vec<alert::Alert>>>,
) {
    let (mut app, tx, _rx) = app();
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = heard.clone();
    app.alert = Box::new(move |a| log.lock().unwrap().push(a));
    (app, tx, heard)
}

#[test]
fn a_question_rings_at_once_and_notifies_once_when_left_waiting() {
    let (mut app, _tx, heard) = listening();
    let (reply, _answer) = oneshot::channel();
    app.on_msg(UiMsg::Ask {
        what: "run `rm x`".into(),
        reply,
    });
    assert_eq!(*heard.lock().unwrap(), [alert::Alert::Bell]);
    app.on_tick();
    assert_eq!(
        heard.lock().unwrap().len(),
        1,
        "not yet: it has only just been asked"
    );
    // Thirty seconds on, still unanswered.
    app.asked_at = Some((Instant::now() - alert::ASK_NOTIFY_AFTER, false));
    app.on_tick();
    app.on_tick();
    assert_eq!(
        heard.lock().unwrap()[1..],
        [alert::Alert::Notify {
            title: "weft is waiting".into(),
            body: "Allow weft to run `rm x`?".into()
        }]
    );
    // Answered: the clock stops.
    app.ask = None;
    app.on_tick();
    assert!(app.asked_at.is_none());
}

#[test]
fn a_long_task_says_when_it_is_done_and_a_short_one_does_not() {
    let (mut app, _tx, heard) = listening();
    let running = |began| Running {
        began,
        phase: "working",
        turn: None,
        text: String::new(),
        answer_open: false,
        doing: None,
        cancel: CancellationToken::new(),
    };
    app.running = Some(running(Instant::now()));
    app.on_done(Ok(TandemOutcome::default()));
    assert!(heard.lock().unwrap().is_empty());
    app.running = Some(running(
        Instant::now() - alert::DONE_NOTIFY_AFTER - Duration::from_secs(5),
    ));
    app.on_done(Ok(TandemOutcome {
        review_inconclusive: true,
        ..Default::default()
    }));
    assert_eq!(
        *heard.lock().unwrap(),
        [alert::Alert::Notify {
            title: "weft finished".into(),
            body: "Done in 1m05s; the review was inconclusive.".into()
        }]
    );
}

#[test]
fn handoff_needs_a_command_and_a_session() {
    let (mut app, tx, _rx) = app();
    type_text(&mut app, &tx, "/handoff");
    key(&mut app, &tx, KeyCode::Enter);
    assert!(pending(&app).contains("no [handoff] command"));
    assert!(!app.quit);

    app.can_handoff = true;
    type_text(&mut app, &tx, "/handoff");
    key(&mut app, &tx, KeyCode::Enter);
    assert!(pending(&app).contains("nothing to hand off yet"));
    assert!(!app.quit && !app.handoff);
}

#[test]
fn handoff_leaves_once_compacted_and_stays_if_compaction_stops() {
    let (mut app, _tx, _rx) = app();
    app.handing_off = true;
    app.on_msg(UiMsg::Compacted(Err(WorkerError::Cancelled)));
    assert!(pending(&app).contains("not handed off"));
    assert!(!app.quit && !app.handoff && !app.handing_off);

    app.handing_off = true;
    app.on_msg(UiMsg::Compacted(Ok(Compacted {
        before: 30_000,
        after: 2_000,
        tasks: 3,
    })));
    assert!(app.quit && app.handoff);

    // A plain /compact never leaves.
    let (mut plain, _tx, _rx) = self::app();
    plain.on_msg(UiMsg::Compacted(Ok(Compacted {
        before: 30_000,
        after: 2_000,
        tasks: 3,
    })));
    assert!(!plain.quit && !plain.handoff);
}

#[test]
fn shift_tab_switches_the_mode_under_a_question_and_leaves_it_waiting() {
    let (mut app, tx, _rx) = app();
    let (reply, mut answer) = oneshot::channel();
    app.on_msg(UiMsg::Ask {
        what: "run `ls`".into(),
        reply,
    });
    for _ in 0..2 {
        key(&mut app, &tx, KeyCode::BackTab);
    }
    assert_eq!(app.mode, Permission::All);
    assert!(app.all_auto.load(Ordering::Relaxed));
    // Passing through "all auto" did not answer the question on the screen.
    assert!(app.ask.is_some());
    assert!(answer.try_recv().is_err());
    assert!(pending(&app).contains("still waits for y, a or n"));
    key(&mut app, &tx, KeyCode::Char('y'));
    assert_eq!(answer.blocking_recv().unwrap(), Decision::Once);
}

#[tokio::test]
async fn all_auto_reaches_a_running_task_and_answers_once() {
    let (tx, mut rx) = mpsc::channel(4);
    let all_auto = Arc::new(AtomicBool::new(false));
    let approver = UiApprover {
        tx,
        all_auto: all_auto.clone(),
    };
    // Asking: the question goes to the screen.
    let asked = tokio::spawn(async move {
        let d = approver.ask("run `ls`").await;
        (d, approver)
    });
    let Some(UiMsg::Ask { reply, .. }) = rx.recv().await else {
        panic!("the question should reach the screen");
    };
    reply.send(Decision::Once).unwrap();
    let (_, approver) = asked.await.unwrap();

    // Switched to all auto mid-task: the next question is answered at once,
    // with "once", so nothing is remembered past the mode.
    all_auto.store(true, Ordering::Relaxed);
    assert_eq!(approver.ask("run `rm x`").await, Decision::Once);
    assert_eq!(approver.review_plan("plan").await, PlanDecision::Go);
    assert!(rx.try_recv().is_err(), "nothing was put on the screen");

    // And back to asking.
    all_auto.store(false, Ordering::Relaxed);
    let again = tokio::spawn(async move { approver.ask("run `ls`").await });
    assert!(matches!(rx.recv().await, Some(UiMsg::Ask { .. })));
    again.abort();
}
