//! Sessions followed through the payloads that agents send.

use super::*;
use crate::agents::{HookMsg, parse};
use crate::cast::Bloom;
use crate::transcript::modified_ms;
use serde_json::{Value, json};
use std::path::Path;

fn msg(payload: Value, ts: u64) -> HookMsg {
    HookMsg { origin: Origin::default(), payload, ts, takes_messages: false }
}

fn ev(state: &mut State, event: &str, extra: Value, ts: u64) -> Option<Alert> {
    let mut p = json!({"hook_event_name": event, "session_id": "s1", "cwd": "/home/x/proj"});
    if let Value::Object(m) = extra {
        for (k, v) in m {
            p[k] = v;
        }
    }
    state.apply(parse(&msg(p, ts))?)
}

#[test]
fn branch_follows_edits_into_worktrees() {
    let t = std::env::temp_dir().join(format!("agentimals-branch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    let (main, wt, other) = (t.join("app"), t.join("app-task"), t.join("other"));
    let wt_git = main.join(".git/worktrees/task");
    for d in [&wt_git, &wt, &other.join(".git")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(other.join(".git/HEAD"), "ref: refs/heads/other\n").unwrap();
    std::fs::write(wt_git.join("HEAD"), "ref: refs/heads/task\n").unwrap();
    std::fs::write(wt_git.join("commondir"), "../..\n").unwrap();
    std::fs::write(wt.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();

    let mut st = State::default();
    let mut edit = |file: std::path::PathBuf, cwd: &Path, agent: Option<&str>| {
        let mut p = json!({"cwd": cwd, "tool_name": "Edit", "tool_input": {"file_path": file}});
        if let Some(a) = agent {
            p["agent_id"] = a.into();
        }
        ev(&mut st, "PostToolUse", p, 1);
        st.sessions["s1"].find_branch()
    };
    assert_eq!(edit(main.join("a.rs"), &main, None).as_deref(), Some("main"));
    // A new folder in the worktree, not there yet when asked.
    assert_eq!(edit(wt.join("src/new/a.rs"), &main, None).as_deref(), Some("task"));
    // Other repositories and subagents do not move it.
    assert_eq!(edit(other.join("a.rs"), &main, None).as_deref(), Some("task"));
    assert_eq!(edit(main.join("a.rs"), &main, Some("x")).as_deref(), Some("task"));
    // Moving to another folder does.
    assert_eq!(edit(wt.join("a.rs"), &other, None).as_deref(), Some("other"));
    assert_eq!(edit(wt.join("a.rs"), &main, None).as_deref(), Some("task"));
    // The worktree was cleaned up: still what the session worked on.
    std::fs::remove_dir_all(&wt).unwrap();
    assert_eq!(st.sessions["s1"].find_branch().as_deref(), Some("task"));
    // A new job starts over.
    ev(&mut st, "SessionStart", json!({"source": "clear", "cwd": main}), 2);
    assert_eq!(st.sessions["s1"].edits, None);
    assert_eq!(st.sessions["s1"].find_branch().as_deref(), Some("main"));
    let _ = std::fs::remove_dir_all(t);
}

#[test]
fn a_turn_remembers_the_checkouts_it_edits() {
    let t = std::env::temp_dir().join(format!("agentimals-wrote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    let (main, wt) = (t.join("app"), t.join("app-task"));
    let wt_git = main.join(".git/worktrees/task");
    for d in [&wt_git, &wt] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(wt_git.join("commondir"), "../..\n").unwrap();
    std::fs::write(wt.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();
    let git = |d: &Path| std::fs::canonicalize(d).unwrap().to_string_lossy().into_owned();

    let mut st = State::default();
    let mut tool = |event: &str, name: &str, input: Value, agent: Option<&str>| {
        let mut p = json!({"cwd": main, "tool_name": name, "tool_input": input});
        if let Some(a) = agent {
            p["agent_id"] = a.into();
        }
        ev(&mut st, event, p, 1);
        st.sessions["s1"].wrote.clone()
    };
    // Looking around, failing and writing outside of git leave no trace.
    assert!(tool("PostToolUse", "Read", json!({"file_path": main.join("a.rs")}), None).is_empty());
    assert!(
        tool("PostToolUse", "Bash", json!({"command": format!("cd {} && cargo test", wt.display())}), None).is_empty()
    );
    assert!(tool("PostToolUseFailure", "Edit", json!({"file_path": main.join("a.rs")}), None).is_empty());
    assert!(tool("PostToolUse", "Write", json!({"file_path": t.join("notes.md")}), None).is_empty());
    assert_eq!(tool("PostToolUse", "Edit", json!({"file_path": "src/a.rs"}), None), [git(&main.join(".git"))]);
    assert_eq!(tool("PostToolUse", "Write", json!({"file_path": main.join("b.rs")}), None).len(), 1);
    // What its subagents edit counts too.
    assert_eq!(tool("PostToolUse", "Edit", json!({"file_path": wt.join("new/a.rs")}), Some("x")).len(), 2);
    // The next turn starts over.
    ev(&mut st, "UserPromptSubmit", json!({"cwd": main, "prompt": "go on"}), 2);
    assert!(st.sessions["s1"].wrote.is_empty());
    let _ = std::fs::remove_dir_all(t);
}

#[test]
fn branch_follows_bash_into_worktrees() {
    let t = std::env::temp_dir().join(format!("agentimals-bash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    let (main, other) = (t.join("app"), t.join("other"));
    for d in [main.join("src"), main.join(".git"), other.join(".git")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(other.join(".git/HEAD"), "ref: refs/heads/other\n").unwrap();
    // One beside the checkout, one inside it.
    let (one, two) = (t.join("app-one"), main.join(".worktrees/two"));
    for (name, wt) in [("one", &one), ("two", &two)] {
        let git = main.join(".git/worktrees").join(name);
        std::fs::create_dir_all(&git).unwrap();
        std::fs::create_dir_all(wt).unwrap();
        std::fs::write(git.join("HEAD"), format!("ref: refs/heads/{name}\n")).unwrap();
        std::fs::write(git.join("commondir"), "../..\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();
    }

    let mut st = State::default();
    let mut run = |event: &str, command: &str, cwd: &Path| {
        let p = json!({"cwd": cwd, "tool_name": "Bash", "tool_input": {"command": command}});
        ev(&mut st, event, p, 1);
        st.sessions["s1"].find_branch().unwrap_or_default()
    };
    assert_eq!(run("PostToolUse", "cargo test", &main), "main");
    assert_eq!(run("PostToolUse", "cd ../app-one && sed -i s/a/b/ x", &main), "one");
    // Looking at the main checkout or another repository is not work there.
    assert_eq!(run("PostToolUse", "cd ../app && git log", &main), "one");
    assert_eq!(run("PostToolUse", "cd ../other && ls", &main), "one");
    // Nor is a subfolder another checkout.
    assert_eq!(run("PostToolUse", "ls", &main.join("src")), "one");
    // Failing commands went there too.
    assert_eq!(run("PostToolUseFailure", "cd .worktrees/two && cargo test", &main), "two");
    std::fs::remove_dir_all(&two).unwrap();
    assert_eq!(run("PostToolUse", "git status", &main), "two");
    assert_eq!(run("PostToolUse", "cd ../app-one && ls", &main), "one");
    assert_eq!(run("PostToolUse", "ls", &other), "other");
    let _ = std::fs::remove_dir_all(t);
}

#[test]
fn critter_feels_what_happens() {
    use crate::cast::Mood;
    let cheer = |st: &State, t| st.sessions["s1"].pet.cheer(t);
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
    let start = cheer(&st, 1_000);
    ev(&mut st, "Stop", json!({}), 2_000);
    let fed = cheer(&st, 2_000);
    assert!(fed > start);
    // A question answered right away is nice, one answered late costs nothing.
    ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash"}), 3_000);
    ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 5_000);
    assert!(cheer(&st, 5_000) > fed);
    let before = st.sessions["s1"].pet;
    ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash"}), 6_000);
    ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 6_000 + 3_600_000);
    assert_eq!(st.sessions["s1"].pet, before);
    let t = 4_000_000;
    ev(&mut st, "StopFailure", json!({"error": "server_error"}), t);
    assert_eq!(st.sessions["s1"].pet.mood(t), Mood::Grumpy);
}

#[test]
fn rate_limit_is_not_the_critters_fault() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
    let before = st.sessions["s1"].pet;
    ev(&mut st, "StopFailure", json!({"error": "rate_limit"}), 2_000);
    assert_eq!(st.sessions["s1"].pet, before);
}

#[test]
fn compaction_empties_the_belly_once() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
    assert!(st.set_context("s1", 90));
    assert!(!st.set_context("s1", 90));
    assert!(!st.set_context("nobody", 90));
    ev(&mut st, "PreCompact", json!({"trigger": "auto"}), 2_000);
    assert_eq!(st.sessions["s1"].pet.context, Some(90));
    ev(&mut st, "PostCompact", json!({}), 3_000);
    assert_eq!(st.sessions["s1"].pet.context, None);
    st.set_context("s1", 12);
    ev(&mut st, "SessionStart", json!({"source": "compact"}), 3_500);
    assert_eq!((st.sessions["s1"].pet.context, st.sessions["s1"].pet.burped), (Some(12), 3_000));
}

#[test]
fn resumed_session_gets_its_critter_back() {
    let mut st = State::default();
    ev(&mut st, "SessionStart", json!({"source": "startup"}), 1_000);
    ev(&mut st, "Stop", json!({}), 2_000);
    let pet = st.sessions["s1"].pet;
    st.book.keep("s1", pet, 2_000);
    ev(&mut st, "SessionEnd", json!({}), 3_000);
    ev(&mut st, "SessionStart", json!({"source": "resume"}), 4_000);
    assert_eq!(st.sessions["s1"].pet, pet);
    // A fresh start under the same id does not.
    ev(&mut st, "SessionStart", json!({"source": "clear"}), 5_000);
    assert_eq!(st.sessions["s1"].pet, Pet::default());
}

#[test]
fn a_session_knows_how_it_stood_and_what_is_in_its_hands() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
    ev(&mut st, "Stop", json!({}), 2_000);
    st.sessions.get_mut("s1").unwrap().mark_seen();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "more"}), 3_000);
    let s = &st.sessions["s1"];
    assert_eq!(s.was, Some(Stood { status: Status::Done, seen: true, limited: false }));
    assert_eq!(s.seen_at(3_000).0, Busy::Think);
    let start = |st: &mut State, tool: &str, at| ev(st, "PreToolUse", json!({"tool_name": tool, "tool_input": {}}), at);
    start(&mut st, "Bash", 4_000);
    start(&mut st, "Read", 4_050);
    let s = &st.sessions["s1"];
    assert_eq!((s.busy(), s.seen_at(4_600)), (Busy::Read, (Busy::Run, 1.0)));
    assert_eq!(s.seen_at(5_500), (Busy::Read, 1.0));
    // A new turn starts with empty hands.
    ev(&mut st, "Stop", json!({}), 6_000);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "again"}), 6_100);
    assert_eq!(st.sessions["s1"].seen_at(6_100).0, Busy::Think);
}

#[test]
fn finished_turns_plant_flowers() {
    let mut st = State::default();
    let blooms = |st: &State| st.book.garden.flowers(9_000).iter().map(|f| f.bloom).collect::<Vec<_>>();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
    ev(&mut st, "Stop", json!({}), 2_000);
    assert_eq!(blooms(&st), [Bloom::Turn]);
    // Once a turn.
    ev(&mut st, "Stop", json!({}), 3_000);
    assert_eq!(blooms(&st).len(), 1);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 4_000);
    st.sessions.get_mut("s1").unwrap().tasks = vec![Task { state: TaskState::Done, ..Task::default() }];
    ev(&mut st, "Stop", json!({}), 5_000);
    assert_eq!(blooms(&st), [Bloom::Turn, Bloom::Tasks]);
}

#[test]
fn quiet_working_session_is_marked_and_cleared() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
    ev(&mut st, "PreToolUse", json!({"tool_name": "Bash", "tool_input": {"description": "Build"}}), 2_000);
    let after = 10 * 60_000;
    assert!(!st.check_quiet(2_000 + after - 1, after));
    assert_eq!(st.sessions["s1"].quiet_since, None);
    assert!(st.check_quiet(2_000 + after, after));
    assert_eq!(st.sessions["s1"].quiet_since, Some(2_000));
    // Unchanged on the next check, then cleared by any event.
    assert!(!st.check_quiet(2_000 + after + 5_000, after));
    ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 2_000 + after + 6_000);
    assert_eq!(st.sessions["s1"].quiet_since, None);
}

#[test]
fn quiet_check_skips_other_states_and_can_be_off() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
    assert!(!st.check_quiet(1_000 + 3_600_000, 0));
    ev(&mut st, "Stop", json!({}), 2_000);
    assert!(!st.check_quiet(2_000 + 3_600_000, 60_000));
    assert_eq!(st.sessions["s1"].quiet_since, None);
}

#[test]
fn transcript_writes_count_as_signs_of_life() {
    let dir = std::env::temp_dir().join(format!("agentimals-quiet-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.jsonl");
    std::fs::write(&path, "{}\n").unwrap();
    let wrote = modified_ms(path.to_str().unwrap()).unwrap();
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path.to_str().unwrap()}), 1_000);
    // Hook events are old, but the transcript was written just now.
    assert!(!st.check_quiet(wrote + 1_000, 60_000));
    assert!(st.check_quiet(wrote + 60_000, 60_000));
    assert_eq!(st.sessions["s1"].quiet_since, Some(wrote));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn title_follows_the_transcript() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("agentimals-title-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.jsonl");
    let add = |text: &str| {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).unwrap();
        f.write_all(text.as_bytes()).unwrap();
    };
    add("{\"type\":\"user\",\"message\":{\"content\":\"hi\"}}\n");
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path.to_str().unwrap()}), 1_000);
    let title = |st: &State| st.sessions["s1"].title.clone();
    assert!(!st.check_titles());
    assert_eq!(title(&st), None);

    add("{\"type\":\"ai-title\",\"aiTitle\":\"Fix the login\",\"sessionId\":\"s1\"}\n");
    assert!(st.check_titles());
    assert_eq!(title(&st).as_deref(), Some("Fix the login"));
    // Nothing new, or the same title again, changes nothing.
    assert!(!st.check_titles());
    add("{\"type\":\"ai-title\",\"aiTitle\":\"Fix the login\",\"sessionId\":\"s1\"}\n");
    assert!(!st.check_titles());

    // A line still being written waits for its end. Talking about titles sets none.
    add("{\"type\":\"user\",\"message\":{\"content\":\"ai-title\",\"aiTitle\":\"no\"}}\n{\"type\":\"custom-title\",");
    assert!(!st.check_titles());
    add("\"customTitle\":\"Renamed\",\"sessionId\":\"s1\"}\n");
    assert!(st.check_titles());
    assert_eq!(title(&st).as_deref(), Some("Renamed"));
    // The user's name wins over a newer generated one, until it is taken away.
    add("{\"type\":\"ai-title\",\"aiTitle\":\"Other\",\"sessionId\":\"s1\"}\n");
    assert!(!st.check_titles());
    add("{\"type\":\"custom-title\",\"customTitle\":\"\",\"sessionId\":\"s1\"}\n");
    assert!(st.check_titles());
    assert_eq!(title(&st).as_deref(), Some("Other"));

    // A title from a hook is the user's too.
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "session_title": "Hooked"}), 2_000);
    add("{\"type\":\"ai-title\",\"aiTitle\":\"Another\",\"sessionId\":\"s1\"}\n");
    assert!(!st.check_titles());
    assert_eq!(title(&st).as_deref(), Some("Hooked"));

    // Without the file the last title stays.
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(!st.check_titles());
    assert_eq!(title(&st).as_deref(), Some("Hooked"));
}

#[test]
fn full_turn() {
    let mut st = State::default();
    ev(&mut st, "SessionStart", json!({"source": "startup"}), 1);
    assert_eq!(st.sessions["s1"].status, Status::Idle);
    assert_eq!(st.sessions["s1"].project(), "proj");
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "fix the bug\nplease"}), 2);
    assert_eq!(st.sessions["s1"].status, Status::Working);
    assert_eq!(st.sessions["s1"].activity, "Thinking · fix the bug");
    ev(&mut st, "PreToolUse", json!({"tool_name": "Bash", "tool_input": {"command": "cargo build"}}), 3);
    assert_eq!(st.sessions["s1"].activity, "Bash · cargo build");
    let a = ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash", "tool_input": {"command": "rm x"}}), 4);
    assert_eq!(a, Some(Alert::NeedsInput));
    assert_eq!(st.sessions["s1"].status, Status::NeedsInput);
    ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 5);
    assert_eq!(st.sessions["s1"].status, Status::Working);
    let a = ev(&mut st, "Stop", json!({"last_assistant_message": "## All fixed\nmore"}), 6);
    assert_eq!(a, Some(Alert::Done));
    assert_eq!(st.sessions["s1"].activity, "All fixed");
    ev(&mut st, "SessionEnd", json!({"reason": "other"}), 7);
    assert!(st.sessions.is_empty());
}

#[test]
fn background_subagents_keep_working() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
    let a = ev(&mut st, "Stop", json!({}), 3);
    assert_eq!(a, None);
    assert_eq!(st.sessions["s1"].status, Status::Working);
    ev(&mut st, "SubagentStop", json!({"agent_id": "a"}), 4);
    ev(&mut st, "Stop", json!({}), 5);
    assert_eq!(st.sessions["s1"].status, Status::Done);
}

#[test]
fn subagent_stop_event_does_not_finish_main() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "Stop", json!({"agent_id": "a"}), 2);
    assert_eq!(st.sessions["s1"].status, Status::Working);
}

#[test]
fn idle_prompt_fixes_missed_stop() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "Notification", json!({"notification_type": "idle_prompt"}), 2);
    assert_eq!(st.sessions["s1"].status, Status::Done);
}

fn spawn(st: &mut State, tool_use_id: &str, kind: &str, desc: &str, ts: u64) {
    let input = json!({"description": desc, "prompt": "...", "subagent_type": kind});
    ev(st, "PreToolUse", json!({"tool_name": "Agent", "tool_use_id": tool_use_id, "tool_input": input}), ts);
}

#[test]
fn subagent_lifecycle() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    spawn(&mut st, "t1", "Explore", "Find API endpoints", 2);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a1", "agent_type": "Explore"}), 3);
    let a = &st.sessions["s1"].subagents[0];
    assert_eq!((a.id.as_str(), a.label(), a.started, a.running()), ("a1", "Find API endpoints", 3, true));
    assert!(st.sessions["s1"].spawns.is_empty());

    let tool =
        json!({"agent_id": "a1", "agent_type": "Explore", "tool_name": "Grep", "tool_input": {"pattern": "route"}});
    ev(&mut st, "PreToolUse", tool, 4);
    assert_eq!(st.sessions["s1"].subagents[0].activity, "Grep · route");
    assert_eq!(st.sessions["s1"].activity, "Agent · Find API endpoints");

    let stop = json!({"agent_id": "a1", "agent_type": "Explore", "last_assistant_message": "Found 12"});
    ev(&mut st, "SubagentStop", stop, 5);
    let a = &st.sessions["s1"].subagents[0];
    assert_eq!((a.finished, a.activity.as_str()), (Some(5), "Found 12"));
    assert_eq!(st.sessions["s1"].running_subagents(), 0);
}

#[test]
fn subagents_match_spawns_by_type_then_id() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    spawn(&mut st, "t1", "Explore", "explore it", 2);
    spawn(&mut st, "t2", "Plan", "plan it", 2);
    spawn(&mut st, "t3", "Plan", "plan more", 2);
    ev(&mut st, "SubagentStart", json!({"agent_id": "p1", "agent_type": "Plan"}), 3);
    ev(&mut st, "SubagentStart", json!({"agent_id": "agent-p2", "agent_type": "Plan"}), 3);
    let subs = &st.sessions["s1"].subagents;
    assert_eq!((subs[0].label(), subs[1].label(), subs[1].id.as_str()), ("plan it", "plan more", "p2"));
    // A background launch names its agent and corrects a wrong guess.
    let post = json!({"tool_name": "Agent", "tool_use_id": "t2", "tool_input": {"description": "plan it"},
        "tool_response": {"status": "async_launched", "agentId": "p2"}});
    ev(&mut st, "PostToolUse", post, 4);
    assert_eq!(st.sessions["s1"].subagents[1].label(), "plan it");
    assert_eq!(st.sessions["s1"].spawns.len(), 1);
}

#[test]
fn finished_subagents_linger_then_drop() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a", "agent_type": "Explore"}), 2);
    ev(&mut st, "SubagentStart", json!({"agent_id": "b", "agent_type": "Explore"}), 2);
    ev(&mut st, "SubagentStop", json!({"agent_id": "a"}), 1000);
    assert!(!st.prune_subagents(1000 + SUBAGENT_LINGER_MS - 1));
    assert_eq!(st.sessions["s1"].subagents.len(), 2);
    assert!(st.prune_subagents(1000 + SUBAGENT_LINGER_MS));
    let subs = &st.sessions["s1"].subagents;
    assert_eq!((subs.len(), subs[0].id.as_str()), (1, "b"));
    // Any later event for the session prunes as well.
    ev(&mut st, "SubagentStop", json!({"agent_id": "b"}), 2000);
    ev(&mut st, "PreToolUse", json!({"tool_name": "Read"}), 2000 + SUBAGENT_LINGER_MS);
    assert!(st.sessions["s1"].subagents.is_empty());
}

#[test]
fn new_prompt_clears_subagents() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    spawn(&mut st, "t1", "Plan", "orphan", 2);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a", "agent_type": "Explore"}), 2);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "again"}), 3);
    assert!(st.sessions["s1"].subagents.is_empty() && st.sessions["s1"].spawns.is_empty());
    ev(&mut st, "SubagentStart", json!({"agent_id": "b", "agent_type": "Explore"}), 4);
    ev(&mut st, "SessionStart", json!({"source": "clear"}), 5);
    assert!(st.sessions["s1"].subagents.is_empty());
}

#[test]
fn background_line_tracks_count() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
    ev(&mut st, "SubagentStart", json!({"agent_id": "b"}), 2);
    ev(&mut st, "Stop", json!({}), 3);
    assert_eq!(st.sessions["s1"].activity, "2 background agents");
    ev(&mut st, "PreToolUse", json!({"agent_id": "a", "tool_name": "Read", "tool_input": {"file_path": "/x/y.rs"}}), 4);
    assert!(st.sessions["s1"].awaiting_background());
    assert_eq!(st.sessions["s1"].subagents[0].activity, "Read · y.rs");
    ev(&mut st, "SubagentStop", json!({"agent_id": "a"}), 5);
    assert_eq!(st.sessions["s1"].activity, "1 background agent");
    ev(&mut st, "Notification", json!({"notification_type": "idle_prompt"}), 6);
    assert_eq!(st.sessions["s1"].status, Status::Working);
}

#[test]
fn old_state_with_subagent_count_loads() {
    let old = json!({"sessions": {"s1": {"id": "s1", "cwd": "/x", "title": null, "status": "Working",
        "activity": "1 background agent", "origin": {"ancestors": []}, "transcript": null,
        "started": 1, "since": 1, "last_event": 1, "subagents": 2, "seen": false}}});
    let st: State = serde_json::from_value(old).unwrap();
    assert!(st.sessions["s1"].subagents.is_empty());
    let round: State = serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
    assert_eq!(round.sessions.len(), 1);
}

fn transcript(name: &str, lines: &[Value]) -> String {
    let dir = std::env::temp_dir().join(format!("agentimals-state-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

fn refused(resets_secs: u64) -> Value {
    json!({"type": "assistant", "error": "rate_limit",
        "quotaLimits": {"status": "rejected", "resetsAt": resets_secs, "rateLimitType": "five_hour"}})
}

#[test]
fn usage_limit_failure_records_hit() {
    let mut st = State::default();
    let path = transcript("hit.jsonl", &[refused(5_000)]);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path}), 1_000);
    let a = ev(
        &mut st,
        "StopFailure",
        json!({"error": "rate_limit",
        "last_assistant_message": "You've hit your 5-hour limit · resets 8:20pm"}),
        2_000,
    );
    assert_eq!(a, Some(Alert::Failed));
    let s1 = &st.sessions["s1"];
    assert!(s1.limited && !s1.limit_pending);
    assert_eq!(st.limits.blocked(2_000).map(|h| h.until), Some(5_000_000));
    // Work going through again means the limit is gone.
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "again"}), 3_000);
    assert!(st.limits.blocked(3_000).is_some() && !st.sessions["s1"].limited);
    ev(&mut st, "PreToolUse", json!({"tool_name": "Read"}), 4_000);
    assert!(st.limits.hit.is_none());
}

#[test]
fn usage_limit_found_when_transcript_catches_up() {
    let mut st = State::default();
    let ok = json!({"type": "assistant", "message": {"content": "hi"}});
    let path = transcript("lag.jsonl", std::slice::from_ref(&ok));
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path.clone()}), 1_000);
    ev(&mut st, "StopFailure", json!({"error": "rate_limit"}), 2_000);
    assert!(st.sessions["s1"].limit_pending && st.limits.hit.is_none());
    assert!(!st.check_limits(4_000));
    std::fs::write(&path, format!("{ok}\n{}\n", refused(9_000))).unwrap();
    assert!(st.check_limits(6_000));
    assert!(st.sessions["s1"].limited);
    assert_eq!(st.limits.hit.map(|h| (h.until, h.at)), Some((9_000_000, 2_000)));
}

#[test]
fn plain_rate_limit_is_not_a_usage_limit() {
    let mut st = State::default();
    ev(&mut st, "StopFailure", json!({"error": "rate_limit", "last_assistant_message": "Overloaded"}), 2_000);
    assert!(st.limits.hit.is_none() && !st.sessions["s1"].limited);
    assert!(!st.check_limits(2_000 + LIMIT_CHECK_MS + 1));
    assert!(!st.sessions["s1"].limit_pending);
}

#[test]
fn copilot_turn() {
    // Copilot CLI payloads under Claude style hook names: tools mapped to Claude names but
    // with Copilot's own arguments, no final message on Stop, structured errors.
    let mut st = State::default();
    ev(&mut st, "SessionStart", json!({"source": "new", "timestamp": "2026-11-28T10:00:00Z"}), 1);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "add tests"}), 2);
    ev(&mut st, "PreToolUse", json!({"tool_name": "Read", "tool_input": {"path": "/x/src/lib.rs"}}), 3);
    assert_eq!(st.sessions["s1"].activity, "Read · lib.rs");
    let a = ev(&mut st, "Notification", json!({"notification_type": "permission_prompt", "message": "Allow bash?"}), 4);
    assert_eq!((a, st.sessions["s1"].status), (Some(Alert::NeedsInput), Status::NeedsInput));
    ev(&mut st, "PostToolUse", json!({"tool_name": "Bash", "tool_result": {"result_type": "success"}}), 5);
    assert_eq!(st.sessions["s1"].status, Status::Working);
    let err = json!({"error": {"message": "fetch failed", "name": "Error"}, "error_context": "tool_execution", "recoverable": true});
    ev(&mut st, "ErrorOccurred", err, 6);
    assert_eq!(st.sessions["s1"].status, Status::Working);
    let a = ev(&mut st, "Stop", json!({"stop_reason": "end_turn", "stop_hook_active": false}), 7);
    assert_eq!((a, st.sessions["s1"].activity.as_str()), (Some(Alert::Done), "Done"));
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "again"}), 8);
    let err = json!({"error": {"message": "429 rate limited\nretry later", "name": "Error"}, "error_context": "model_call", "recoverable": false});
    ev(&mut st, "ErrorOccurred", err, 9);
    assert_eq!(
        (st.sessions["s1"].status, st.sessions["s1"].activity.as_str()),
        (Status::Error, "Failed · 429 rate limited")
    );
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 10);
    // A background agent went idle, which the turn goes on with.
    assert_eq!(ev(&mut st, "Notification", json!({"notification_type": "agent_idle"}), 11), None);
    assert_eq!(st.sessions["s1"].status, Status::Working);
}

#[test]
fn copilot_notification_without_snake_case_session_id() {
    let mut st = State::default();
    ev(&mut st, "SessionStart", json!({"source": "new"}), 1);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "run it"}), 2);
    let p = json!({"hook_event_name": "Notification", "sessionId": "s1", "cwd": "/home/x/proj",
        "notification_type": "permission_prompt", "message": "Run command: ls", "title": "Permission needed"});
    let a = st.apply(parse(&msg(p, 3)).unwrap());
    assert_eq!((a, st.sessions["s1"].status), (Some(Alert::NeedsInput), Status::NeedsInput));
}

#[test]
fn copilot_notification_camel_case() {
    let mut st = State::default();
    ev(&mut st, "SessionStart", json!({"source": "new"}), 1);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "run it"}), 2);
    let a = ev(
        &mut st,
        "Notification",
        json!({"notificationType": "permission_prompt", "message": "Allow bash?", "title": "Permission"}),
        3,
    );
    assert_eq!((a, st.sessions["s1"].status), (Some(Alert::NeedsInput), Status::NeedsInput));
}

/// Apply an event of a Copilot CLI session, all in one process. Returns the alert and how many
/// sessions there are.
fn copilot(st: &mut State, session: &str, event: &str, extra: Value, ts: u64) -> (Option<Alert>, usize) {
    let origin = Origin { agent_pid: Some(42), agent: Agent::Copilot, ..Origin::default() };
    let mut p = json!({"hook_event_name": event, "session_id": session, "cwd": "/home/x/proj"});
    if let Value::Object(m) = extra {
        for (k, v) in m {
            p[k] = v;
        }
    }
    let a = st.apply(parse(&HookMsg { origin, payload: p, ts, takes_messages: false }).unwrap());
    (a, st.sessions.len())
}

/// The same of a subagent, as Copilot CLI 1.0.118 reports it: under an id of its own that is both
/// session and agent, with its parent named, and without a SessionStart or SessionEnd.
fn copilot_sub(
    st: &mut State,
    id: &str,
    parent: &str,
    event: &str,
    mut extra: Value,
    ts: u64,
) -> (Option<Alert>, usize) {
    extra["agent_id"] = id.into();
    extra["agent_type"] = "explore".into();
    extra["parent_agent_id"] = parent.into();
    copilot(st, id, event, extra, ts)
}

#[test]
fn copilot_subagents_join_their_parent() {
    let mut st = State::default();
    let st = &mut st;
    copilot(st, "s1", "SessionStart", json!({"source": "new"}), 1);
    copilot(st, "s1", "UserPromptSubmit", json!({"prompt": "look around"}), 2);
    let task = json!({"tool_name": "Agent", "tool_use_id": "c1", "tool_input": {"agent_type": "explore", "description": "Find the hooks", "mode": "sync"}});
    copilot(st, "s1", "PreToolUse", task.clone(), 3);
    assert_eq!(copilot_sub(st, "sub", "s1", "UserPromptSubmit", json!({"prompt": "find the hooks"}), 4).1, 1);
    copilot_sub(st, "sub", "s1", "PreToolUse", json!({"tool_name": "Read", "tool_input": {"path": "/x/hooks.rs"}}), 5);
    let s1 = &st.sessions["s1"];
    assert_eq!((s1.running_subagents(), s1.subagents[0].label()), (1, "Find the hooks"));
    assert_eq!((s1.subagents[0].activity.as_str(), s1.status), ("Read · hooks.rs", Status::Working));
    assert_eq!(copilot_sub(st, "sub", "s1", "Stop", json!({"stop_reason": "end_turn"}), 6), (None, 1));
    assert_eq!((st.sessions["s1"].running_subagents(), st.sessions["s1"].status), (0, Status::Working));
    copilot(st, "s1", "PostToolUse", task, 7);
    assert_eq!(copilot(st, "s1", "Stop", json!({}), 8), (Some(Alert::Done), 1));
}

#[test]
fn copilot_subagents_of_versions_that_name_no_parent_join_the_one_mid_turn() {
    let mut st = State::default();
    let st = &mut st;
    copilot(st, "s1", "UserPromptSubmit", json!({"prompt": "look around"}), 1);
    copilot(st, "s1", "PreToolUse", json!({"tool_name": "Agent", "tool_input": {"agent_type": "explore"}}), 2);
    assert_eq!(copilot(st, "sub", "PreToolUse", json!({"tool_name": "Grep", "tool_input": {"pattern": "x"}}), 3).1, 1);
    assert_eq!(st.sessions["s1"].subagents[0].agent_type, "explore");
    copilot(st, "sub", "Stop", json!({}), 4);
    assert_eq!(copilot(st, "s1", "Stop", json!({}), 5), (Some(Alert::Done), 1));
}

#[test]
fn a_second_copilot_session_in_the_process_is_one_of_its_own() {
    // `/new` while the first is mid turn.
    let mut st = State::default();
    let st = &mut st;
    copilot(st, "s1", "UserPromptSubmit", json!({"prompt": "long work"}), 1);
    copilot(st, "s2", "SessionStart", json!({"source": "new"}), 2);
    copilot(st, "s2", "UserPromptSubmit", json!({"prompt": "other work"}), 3);
    assert_eq!(copilot(st, "s2", "Stop", json!({}), 4), (Some(Alert::Done), 2));
    assert_eq!((st.sessions["s1"].status, st.sessions["s1"].subagents.len()), (Status::Working, 0));
}

#[test]
fn a_copilot_subagent_joins_the_parent_it_names() {
    let mut st = State::default();
    let st = &mut st;
    copilot(st, "s1", "UserPromptSubmit", json!({"prompt": "a"}), 1);
    copilot(st, "s2", "SessionStart", json!({"source": "new"}), 2);
    copilot(st, "s2", "UserPromptSubmit", json!({"prompt": "b"}), 3);
    copilot_sub(st, "sub", "s1", "PreToolUse", json!({"tool_name": "Glob"}), 4);
    assert_eq!((st.sessions["s1"].running_subagents(), st.sessions["s2"].running_subagents()), (1, 0));
}

#[test]
fn a_copilot_subagent_first_heard_of_after_the_turn_joins_its_parent() {
    let mut st = State::default();
    let st = &mut st;
    copilot(st, "s1", "UserPromptSubmit", json!({"prompt": "go"}), 1);
    copilot(st, "s1", "Stop", json!({}), 2);
    assert_eq!(copilot_sub(st, "sub", "s1", "UserPromptSubmit", json!({"prompt": "look"}), 3).1, 1);
    assert_eq!(st.sessions["s1"].running_subagents(), 1);
}

#[test]
fn a_copilot_subagents_own_subagent_joins_the_session() {
    let mut st = State::default();
    let st = &mut st;
    copilot(st, "s1", "UserPromptSubmit", json!({"prompt": "go"}), 1);
    copilot_sub(st, "sub", "s1", "PreToolUse", json!({"tool_name": "Agent"}), 2);
    assert_eq!(copilot_sub(st, "subsub", "sub", "PreToolUse", json!({"tool_name": "Glob"}), 3).1, 1);
    assert_eq!(st.sessions["s1"].running_subagents(), 2);
}

#[test]
fn a_copilot_subagent_first_heard_of_after_its_session_is_not_shown() {
    let mut st = State::default();
    let st = &mut st;
    copilot(st, "s1", "UserPromptSubmit", json!({"prompt": "go"}), 1);
    copilot(st, "s1", "SessionEnd", json!({"reason": "complete"}), 2);
    assert_eq!(copilot_sub(st, "sub", "s1", "UserPromptSubmit", json!({"prompt": "look"}), 3).1, 0);
}

#[test]
fn origins_of_earlier_versions_load() {
    let old = json!({"ancestors": [3, 2], "claude_pid": 2});
    let o: Origin = serde_json::from_value(old).unwrap();
    assert_eq!((o.agent_pid, o.agent), (Some(2), Agent::Claude));
}

#[test]
fn compaction_mid_turn_keeps_working() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "PreCompact", json!({"trigger": "auto"}), 2);
    let s1 = &st.sessions["s1"];
    assert!(s1.compacting.is_some() && s1.status == Status::Working);
    assert_eq!(s1.activity, "Compacting context · auto");
    assert_eq!(ev(&mut st, "PostCompact", json!({"trigger": "auto"}), 3), None);
    let s1 = &st.sessions["s1"];
    assert!(s1.compacting.is_none() && s1.status == Status::Working && s1.activity == "Thinking");
    ev(&mut st, "SessionStart", json!({"source": "compact"}), 4);
    assert_eq!(st.sessions["s1"].status, Status::Working);
}

#[test]
fn manual_compact_returns_to_done_without_alert() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "Stop", json!({"last_assistant_message": "ok"}), 2);
    ev(&mut st, "PreCompact", json!({"trigger": "manual"}), 3);
    assert_eq!(st.sessions["s1"].status, Status::Working);
    // SessionStart(compact) may arrive before PostCompact; either one ends it.
    assert_eq!(ev(&mut st, "SessionStart", json!({"source": "compact"}), 4), None);
    assert_eq!(ev(&mut st, "PostCompact", json!({"trigger": "manual"}), 5), None);
    let s1 = &st.sessions["s1"];
    assert_eq!((s1.status, s1.activity.as_str(), s1.seen), (Status::Done, "Context compacted", true));
    assert!(s1.compacting.is_none());
}

#[test]
fn stale_compaction_gives_up() {
    let mut st = State::default();
    ev(&mut st, "PreCompact", json!({"trigger": "auto"}), 1);
    assert!(!st.check_interrupts(1 + COMPACT_STALE_MS / 2));
    assert!(st.check_interrupts(2 + COMPACT_STALE_MS));
    assert_eq!(st.sessions["s1"].status, Status::Idle);
}

#[test]
fn denials_collect_per_turn() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "PreToolUse", json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf /x"}}), 2);
    let a = ev(
        &mut st,
        "PermissionDenied",
        json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf /x"},
        "reason": "[Irreversible Local Destruction]"}),
        3,
    );
    assert_eq!(a, None);
    let s1 = &st.sessions["s1"];
    assert_eq!(s1.status, Status::Working);
    assert_eq!(
        (s1.denials[0].what.as_str(), s1.denials[0].reason.as_deref()),
        ("Bash · rm -rf /x", Some("Irreversible Local Destruction"))
    );
    ev(&mut st, "Stop", json!({}), 4);
    assert_eq!(st.sessions["s1"].denials.len(), 1);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "again"}), 5);
    assert!(st.sessions["s1"].denials.is_empty());
}

#[test]
fn denials_clear_once_finished_turn_is_seen() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "PermissionDenied", json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf /x"}}), 2);
    // Looking while the turn still runs keeps them: more may come.
    st.sessions.get_mut("s1").unwrap().mark_seen();
    assert_eq!(st.sessions["s1"].denials.len(), 1);
    ev(&mut st, "Stop", json!({}), 3);
    st.sessions.get_mut("s1").unwrap().mark_seen();
    let s1 = &st.sessions["s1"];
    assert!(s1.seen && s1.denials.is_empty());
}

fn post(tool: &str, input: Value, response: Value) -> Value {
    json!({"tool_name": tool, "tool_input": input, "tool_response": response})
}

#[test]
fn task_tools_track_progress() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    // The hook event and the tool result both report a new task; keep one.
    ev(&mut st, "TaskCreated", json!({"task_id": "task-001", "task_subject": "Write tests"}), 2);
    ev(
        &mut st,
        "PostToolUse",
        post(
            "TaskCreate",
            json!({"subject": "Write tests", "activeForm": "Writing tests"}),
            json!({"task": {"id": "1", "subject": "Write tests"}}),
        ),
        2,
    );
    ev(
        &mut st,
        "PostToolUse",
        post("TaskCreate", json!({"subject": "Ship it"}), json!({"task": {"id": "2", "subject": "Ship it"}})),
        3,
    );
    let s1 = &st.sessions["s1"];
    assert_eq!(s1.task_progress(), Some((0, 2)));
    assert_eq!(s1.current_task().map(Task::label), Some("Write tests"));

    ev(&mut st, "PostToolUse", post("TaskUpdate", json!({"taskId": "1", "status": "in_progress"}), json!({})), 4);
    assert_eq!(st.sessions["s1"].current_task().map(Task::label), Some("Writing tests"));
    ev(&mut st, "TaskCompleted", json!({"task_id": "task-001", "task_subject": "Write tests"}), 5);
    assert_eq!(st.sessions["s1"].task_progress(), Some((1, 2)));
    assert_eq!(st.sessions["s1"].current_task().map(Task::label), Some("Ship it"));

    // Unfinished lists outlive the turn; a finished one goes with the next prompt.
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "more"}), 6);
    assert_eq!(st.sessions["s1"].task_progress(), Some((1, 2)));
    ev(&mut st, "PostToolUse", post("TaskUpdate", json!({"taskId": 2, "status": "completed"}), json!({})), 7);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "next"}), 8);
    assert!(st.sessions["s1"].tasks.is_empty());
}

#[test]
fn deleted_task_drops_out() {
    let mut st = State::default();
    ev(&mut st, "TaskCreated", json!({"task_id": "7", "task_subject": "Oops"}), 1);
    ev(&mut st, "PostToolUse", post("TaskUpdate", json!({"taskId": "7", "status": "deleted"}), json!({})), 2);
    assert!(st.sessions["s1"].tasks.is_empty());
}

#[test]
fn todo_write_replaces_list() {
    let mut st = State::default();
    let todos = json!({"todos": [
        {"content": "Read code", "status": "completed", "activeForm": "Reading code"},
        {"content": "Fix bug", "status": "in_progress", "activeForm": "Fixing bug"},
        {"content": "Test", "status": "pending", "activeForm": "Testing"}]});
    ev(&mut st, "PostToolUse", post("TodoWrite", todos, json!({})), 1);
    let s1 = &st.sessions["s1"];
    assert_eq!(s1.task_progress(), Some((1, 3)));
    assert_eq!(s1.current_task().map(Task::label), Some("Fixing bug"));
}

#[test]
fn state_with_a_shape_from_older_versions_loads() {
    let old = json!({"sessions": {"s1": {"id": "s1", "cwd": "/x", "title": null, "status": "Working",
        "activity": "Edit", "origin": {"ancestors": []}, "transcript": null, "shape": "Star",
        "started": 1, "since": 1, "last_event": 1, "subagents": [], "seen": false}}});
    let st: State = serde_json::from_value(old).unwrap();
    assert!(st.sessions.contains_key("s1"));
}

#[test]
fn what_it_is_busy_with_is_not_read_off_its_line() {
    let mut st = State::default();
    // A prompt that reads like the line about background agents.
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "fix the background agents"}), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
    let s1 = &st.sessions["s1"];
    assert_eq!((s1.activity.as_str(), s1.busy()), ("Thinking · fix the background agents", Busy::Think));
    assert!(!s1.awaiting_background());
    // Woken by a subagent: as busy as that is.
    ev(&mut st, "PermissionRequest", json!({"agent_id": "a", "tool_name": "Read"}), 3);
    ev(&mut st, "PreToolUse", json!({"agent_id": "a", "tool_name": "Read", "tool_input": {"file_path": "/x/y.rs"}}), 4);
    let s1 = &st.sessions["s1"];
    assert_eq!((s1.activity.as_str(), s1.busy()), ("Agent: Read · y.rs", Busy::Read));
    ev(&mut st, "Stop", json!({}), 5);
    assert_eq!(st.sessions["s1"].busy(), Busy::Wait);
    ev(&mut st, "PreCompact", json!({}), 6);
    assert_eq!(st.sessions["s1"].busy(), Busy::Compact);
}

#[test]
fn talking_about_an_interrupt_is_not_one() {
    let mut st = State::default();
    let result = json!([{"type": "tool_result", "content": "if content.contains(\"[Request interrupted by user\")"}]);
    let path = transcript("quoted.jsonl", &[json!({"type": "user", "message": {"content": result}})]);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path}), 1_000);
    assert!(!st.check_interrupts(10_000));
    let answer = json!([{"type": "text", "text": "[Request interrupted by user] is what Claude Code writes"}]);
    let path = transcript("quoted.jsonl", &[json!({"type": "assistant", "message": {"content": answer}})]);
    assert!(Path::new(&path).exists() && !st.check_interrupts(10_000));
    assert_eq!(st.sessions["s1"].status, Status::Working);
}

/// What Claude Code writes when the user presses Esc.
fn interrupt(text: &str) -> Value {
    json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]}})
}

#[test]
fn an_interrupt_ends_the_turn() {
    let mut st = State::default();
    for (content, name) in [
        (interrupt("[Request interrupted by user]"), "esc.jsonl"),
        (json!({"type": "user", "message": {"content": "[Request interrupted by user]"}}), "esc-plain.jsonl"),
    ] {
        let path = transcript(name, &[content]);
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path}), 1_000);
        assert!(st.check_interrupts(10_000));
        assert_eq!(st.sessions["s1"].status, Status::Idle);
    }
}

#[test]
fn esc_at_a_permission_prompt_ends_the_question() {
    let mut st = State::default();
    let path = transcript("esc-ask.jsonl", &[interrupt("[Request interrupted by user for tool use]")]);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path}), 1_000);
    ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash", "tool_input": {"command": "x"}}), 2_000);
    assert!(st.check_interrupts(10_000));
    assert_eq!(st.sessions["s1"].status, Status::Idle);
    // Also at that of a subagent the turn waits for, not of one in the background.
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 11_000);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 12_000);
    ev(&mut st, "PermissionRequest", json!({"agent_id": "a", "tool_name": "Bash"}), 13_000);
    assert!(st.check_interrupts(20_000));
    assert_eq!(st.sessions["s1"].status, Status::Idle);
    ev(&mut st, "SubagentStart", json!({"agent_id": "b"}), 21_000);
    ev(&mut st, "PostToolUse", json!({"tool_name": "Agent", "tool_response": {"agentId": "b"}}), 22_000);
    ev(&mut st, "PermissionRequest", json!({"agent_id": "b", "tool_name": "Bash"}), 23_000);
    assert!(!st.check_interrupts(30_000));
    assert_eq!(st.sessions["s1"].status, Status::NeedsInput);
}

/// Entries of a Copilot CLI transcript, as 1.0.118 writes them.
fn events(of: &[(&str, Value)]) -> Vec<Value> {
    of.iter().map(|(kind, data)| json!({"type": kind, "data": data, "id": "x", "parentId": null})).collect()
}

/// A Copilot CLI session mid turn whose transcript says `entries`.
fn copilot_mid_turn(name: &str, entries: &[Value]) -> State {
    let mut st = State::default();
    let path = transcript(name, entries);
    copilot(&mut st, "s1", "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path}), 1_000);
    st
}

#[test]
fn a_copilot_interrupt_ends_the_turn() {
    let none = || json!({});
    let prompt = [
        ("hook.start", json!({"hookType": "userPromptSubmitted"})),
        ("user.message", json!({"content": "go"})),
        ("assistant.turn_start", none()),
    ];
    let abort = ("abort", json!({"reason": "user_initiated"}));
    let ends = [
        (
            "mid-tool",
            vec![
                ("assistant.message", none()),
                ("tool.execution_start", none()),
                abort.clone(),
                ("assistant.turn_end", none()),
            ],
        ),
        (
            "at-prompt",
            vec![
                ("tool.execution_start", none()),
                ("permission.requested", none()),
                abort.clone(),
                ("permission.completed", none()),
                ("assistant.turn_end", none()),
            ],
        ),
        ("with-a-turn-left", vec![abort.clone(), ("assistant.turn_start", none()), ("assistant.turn_end", none())]),
    ];
    for (name, end) in ends {
        let mut st = copilot_mid_turn(&format!("copilot-{name}.jsonl"), &events(&[&prompt[..], &end].concat()));
        assert!(st.check_interrupts(10_000), "{name}");
        assert_eq!(st.sessions["s1"].status, Status::Idle, "{name}");
    }
}

#[test]
fn a_copilot_interrupt_of_an_earlier_turn_ends_no_later_one() {
    let abort = ("abort", json!({"reason": "user_initiated"}));
    // The prompt's hooks may take a while before it is written.
    for next in [
        ("hook.start", json!({"hookType": "userPromptSubmitted"})),
        ("user.message", json!({"content": "go"})),
        ("system.notification", json!({})),
    ] {
        let mut st =
            copilot_mid_turn("copilot-later.jsonl", &events(&[abort.clone(), ("assistant.turn_end", json!({})), next]));
        assert!(!st.check_interrupts(10_000));
    }
}

#[test]
fn a_copilot_subagents_abort_is_not_its_sessions() {
    let mut entries =
        events(&[("user.message", json!({"content": "go"})), ("abort", json!({"reason": "user_initiated"}))]);
    entries[1]["agentId"] = "sub".into();
    assert!(!copilot_mid_turn("copilot-sub-abort.jsonl", &entries).check_interrupts(10_000));
}

#[test]
fn a_copilot_error_that_ends_the_turn_fails_it() {
    let mut st = copilot_mid_turn(
        "copilot-error.jsonl",
        &events(&[
            ("user.message", json!({"content": "go"})),
            ("assistant.turn_start", json!({})),
            ("assistant.turn_end", json!({})),
            ("session.error", json!({"errorType": "query", "message": "400 fake err400\nmore", "statusCode": 400})),
        ]),
    );
    assert!(st.check_failures(3_000).is_empty(), "too soon to tell");
    assert_eq!(st.check_failures(10_000), ["s1"]);
    assert_eq!(
        (st.sessions["s1"].status, st.sessions["s1"].activity.as_str()),
        (Status::Error, "Failed · 400 fake err400")
    );
    assert!(st.check_failures(20_000).is_empty(), "known by now");
}

#[test]
fn a_copilot_error_the_turn_goes_on_from_is_none() {
    let error = ("session.error", json!({"message": "hiccup"}));
    let goes_on = [
        vec![("user.message", json!({})), ("assistant.turn_start", json!({})), error.clone()],
        vec![("assistant.turn_end", json!({})), error.clone(), ("assistant.message", json!({}))],
        vec![("assistant.turn_end", json!({})), error.clone(), ("user.message", json!({}))],
    ];
    for entries in goes_on {
        assert!(
            copilot_mid_turn("copilot-hiccup.jsonl", &events(&entries)).check_failures(10_000).is_empty(),
            "{entries:?}"
        );
    }
}

#[test]
fn a_failed_copilot_turn_with_agents_in_the_background_goes_on() {
    let mut st = copilot_mid_turn(
        "copilot-error-bg.jsonl",
        &events(&[
            ("user.message", json!({})),
            ("assistant.turn_end", json!({})),
            ("session.error", json!({"message": "x"})),
        ]),
    );
    copilot_sub(&mut st, "sub", "s1", "PreToolUse", json!({"tool_name": "Glob"}), 1_500);
    copilot(&mut st, "s1", "Stop", json!({}), 2_000);
    assert!(st.check_failures(10_000).is_empty());
}

#[test]
fn a_copilot_notification_is_no_prompt_to_read_in_tags() {
    let mut st = State::default();
    let prompt = "<system_notification>\nAgent \"slow\" (explore) has finished processing and is now idle.\n</system_notification>";
    copilot(&mut st, "s1", "UserPromptSubmit", json!({"prompt": prompt}), 1);
    assert_eq!(
        st.sessions["s1"].activity,
        "Thinking · Agent \"slow\" (explore) has finished processing and is now idle."
    );
}

#[test]
fn a_question_waits_for_the_agent_that_asked() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
    ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash", "tool_input": {"command": "rm x"}}), 3);
    ev(&mut st, "PreToolUse", json!({"agent_id": "a", "tool_name": "Read", "tool_input": {"file_path": "/x/y.rs"}}), 4);
    ev(&mut st, "PostToolUse", json!({"agent_id": "a", "tool_name": "Read"}), 5);
    let s1 = &st.sessions["s1"];
    assert_eq!((s1.status, s1.activity.as_str()), (Status::NeedsInput, "Allow? Bash · rm x"));
    assert_eq!(s1.subagents[0].activity, "Read · y.rs");
    ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 6);
    assert_eq!(st.sessions["s1"].status, Status::Working);
}

#[test]
fn a_subagents_question_outlives_the_main_turn() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
    ev(&mut st, "PermissionRequest", json!({"agent_id": "a", "tool_name": "Bash"}), 3);
    ev(&mut st, "PreToolUse", json!({"tool_name": "Read"}), 4);
    ev(&mut st, "Stop", json!({}), 5);
    assert_eq!(st.sessions["s1"].status, Status::NeedsInput);
    // Ending answers it as well.
    ev(&mut st, "SubagentStop", json!({"agent_id": "a"}), 6);
    assert_eq!(st.sessions["s1"].status, Status::Working);
}

#[test]
fn one_answer_leaves_the_other_question() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
    ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash", "tool_input": {"command": "one"}}), 3);
    ev(
        &mut st,
        "PermissionRequest",
        json!({"agent_id": "a", "tool_name": "Bash", "tool_input": {"command": "two"}}),
        4,
    );
    ev(&mut st, "PostToolUse", json!({"agent_id": "a", "tool_name": "Bash"}), 5);
    let s1 = &st.sessions["s1"];
    assert_eq!((s1.status, s1.activity.as_str()), (Status::NeedsInput, "Allow? Bash · one"));
}

#[test]
fn another_question_is_news() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash", "tool_input": {"command": "one"}}), 2);
    st.sessions.get_mut("s1").unwrap().mark_seen();
    // Told again of the same one.
    let a = ev(&mut st, "Notification", json!({"notification_type": "permission_prompt", "message": "Allow?"}), 3);
    assert_eq!((a, st.sessions["s1"].seen), (None, true));
    let a = ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash", "tool_input": {"command": "two"}}), 4);
    assert_eq!((a, st.sessions["s1"].seen, st.sessions["s1"].since), (Some(Alert::NeedsInput), false, 4));
}

#[test]
fn a_failed_subagent_is_not_a_failed_session() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
    let a = ev(&mut st, "StopFailure", json!({"agent_id": "a", "error": "server_error"}), 3);
    let s1 = &st.sessions["s1"];
    assert_eq!((a, s1.status, s1.running_subagents()), (None, Status::Working, 0));
    assert_eq!(s1.subagents[0].activity, "Failed · server error");
}

#[test]
fn background_agents_survive_a_new_prompt() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    // One told by its launch coming back while it runs, one by the turn ending before it.
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
    ev(&mut st, "PostToolUse", json!({"tool_name": "Agent", "tool_response": {"agentId": "a"}}), 3);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "and this"}), 4);
    assert_eq!(st.sessions["s1"].running_subagents(), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "b"}), 5);
    ev(&mut st, "Stop", json!({}), 6);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "more"}), 7);
    assert_eq!(st.sessions["s1"].running_subagents(), 2);
    ev(&mut st, "Stop", json!({}), 8);
    assert_eq!(st.sessions["s1"].status, Status::Working);
    ev(&mut st, "SubagentStop", json!({"agent_id": "a"}), 9);
    ev(&mut st, "SubagentStop", json!({"agent_id": "b"}), 10);
    ev(&mut st, "Stop", json!({}), 11);
    assert_eq!(st.sessions["s1"].status, Status::Done);
}

#[test]
fn a_silent_background_agent_goes_with_the_next_prompt() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
    ev(&mut st, "SubagentStart", json!({"agent_id": "b"}), 2);
    ev(&mut st, "Stop", json!({}), 3);
    ev(&mut st, "PreToolUse", json!({"agent_id": "b", "tool_name": "Read"}), 1_000);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "more"}), 2 + 10 * 60_000);
    let left: Vec<&str> = st.sessions["s1"].subagents.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(left, ["b"]);
}

#[test]
fn copilot_says_nothing_about_claudes_limit() {
    let mut st = State::default();
    st.limits.hit = Some(Hit { until: 9_000_000, weekly: false, at: 1_000 });
    let origin = Origin { agent_pid: Some(42), agent: Agent::Copilot, ..Origin::default() };
    for event in ["PreToolUse", "Stop"] {
        let payload = json!({"hook_event_name": event, "session_id": "c", "cwd": "/x", "tool_name": "Read"});
        st.apply(parse(&HookMsg { origin: origin.clone(), payload, ts: 2_000, takes_messages: false }).unwrap());
        assert!(st.limits.hit.is_some(), "{event}");
    }
}

#[test]
fn compacting_does_not_lift_the_limit() {
    let mut st = State::default();
    let path = transcript("limited.jsonl", &[refused(5_000)]);
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path}), 1_000);
    ev(&mut st, "StopFailure", json!({"error": "rate_limit"}), 2_000);
    ev(&mut st, "PreCompact", json!({"trigger": "manual"}), 3_000);
    ev(&mut st, "PostCompact", json!({}), 3_500);
    let s1 = &st.sessions["s1"];
    assert_eq!((s1.status, s1.limited), (Status::Error, true));
}

#[test]
fn a_late_child_does_not_bring_its_parent_back() {
    let mut st = State::default();
    let st = &mut st;
    copilot(st, "s1", "UserPromptSubmit", json!({"prompt": "go"}), 1);
    copilot(st, "sub", "UserPromptSubmit", json!({"prompt": "look"}), 2);
    copilot(st, "s1", "SessionEnd", json!({}), 3);
    copilot(st, "sub", "Stop", json!({}), 4);
    assert!(st.sessions.is_empty(), "{:?}", st.sessions.keys());
}

#[test]
fn a_childs_events_are_shown_as_its_parents() {
    let mut st = State::default();
    let st = &mut st;
    copilot(st, "s1", "UserPromptSubmit", json!({"prompt": "go"}), 1);
    copilot_sub(st, "sub", "s1", "UserPromptSubmit", json!({"prompt": "look"}), 2);
    assert_eq!((st.shown_as("sub"), st.shown_as("s1"), st.shown_as("other")), ("s1", "s1", "other"));
}

#[test]
fn a_subagents_todo_list_is_its_own() {
    let mut st = State::default();
    let todos = |names: &[&str]| json!({"todos": names.iter().map(|n| json!({"content": n, "status": "pending"})).collect::<Vec<_>>()});
    ev(&mut st, "PostToolUse", post("TodoWrite", todos(&["a", "b"]), json!({})), 1);
    let mut theirs = post("TodoWrite", todos(&["z"]), json!({}));
    theirs["agent_id"] = "x".into();
    ev(&mut st, "PostToolUse", theirs, 2);
    assert_eq!(st.sessions["s1"].task_progress(), Some((0, 2)));
}

#[test]
fn a_title_from_a_hook_outlives_the_first_look_at_the_transcript() {
    let path = transcript("hook-title.jsonl", &[json!({"type": "ai-title", "aiTitle": "Generated"})]);
    let mut st = State::default();
    ev(&mut st, "SessionStart", json!({"source": "startup", "session_title": "Mine", "transcript_path": path}), 1);
    st.check_titles();
    assert_eq!(st.sessions["s1"].title.as_deref(), Some("Mine"));
}

#[test]
fn events_that_arrive_late_change_no_status() {
    let mut st = State::default();
    ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
    ev(&mut st, "Stop", json!({}), 5);
    ev(&mut st, "PreToolUse", json!({"tool_name": "Bash"}), 3);
    ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 4);
    assert_eq!(st.sessions["s1"].status, Status::Done);
    ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash"}), 8);
    ev(&mut st, "PostToolUse", json!({"tool_name": "Read"}), 7);
    assert_eq!(st.sessions["s1"].status, Status::NeedsInput);
    ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 9);
    assert_eq!(st.sessions["s1"].status, Status::Working);
}
