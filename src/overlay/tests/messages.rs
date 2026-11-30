use super::*;

fn event(id: &str, name: &str, takes_messages: bool) -> HookMsg {
    let payload = serde_json::json!({ "session_id": id, "hook_event_name": name });
    HookMsg { origin: Default::default(), payload, ts: now_ms(), takes_messages }
}

/// Open the message box for `id` (a demo core starts no window) and return its key.
fn boxed(core: &mut Core, id: &str) -> String {
    core.open_message(id);
    core.message_key.as_ref().unwrap().1.clone()
}

#[test]
fn messages_wait_for_the_turn_to_end() {
    let mut core = pill_core(3);
    core.cfg.messages = true;
    assert_eq!(core.state.sessions["s0"].origin.agent, Agent::Claude);
    let key = boxed(&mut core, "s0");
    assert!(core.send("s0", "also update the docs".into(), &key).0);
    let key = boxed(&mut core, "s0");
    assert!(core.send("s0", "then commit".into(), &key).0);
    assert_eq!(core.flash.map(|f| f.1), Some("sent when its turn ends"));
    // A session already waiting for the user has no turn to end: nothing is kept.
    core.state.sessions.get_mut("s1").unwrap().status = Status::Done;
    let key = boxed(&mut core, "s1");
    assert_eq!(core.send("s1", "hello".into(), &key), (false, "it only takes messages while Claude is working"));
    // Nor for Copilot, whose Stop hook cannot carry on.
    core.state.sessions.get_mut("s2").unwrap().origin.agent = Agent::Copilot;
    let key = boxed(&mut core, "s2");
    assert!(!core.send("s2", "hello".into(), &key).0);
    assert_eq!(core.take_queued("s1"), Vec::<String>::new());
    assert_eq!(core.take_queued("s2"), Vec::<String>::new());
    // The Stop hook takes them once.
    assert_eq!(core.take_queued("s0"), vec!["also update the docs".to_string(), "then commit".to_string()]);
    assert!(core.take_queued("s0").is_empty());
}

#[test]
fn only_the_box_the_daemon_opened_can_send() {
    let mut core = pill_core(2);
    core.cfg.messages = true;
    let refused = (false, "open the message box from the bubble");
    // No box open: another program asking is turned away.
    assert_eq!(core.send("s0", "rm -rf the tests".into(), ""), refused);
    let key = boxed(&mut core, "s0");
    // A guess, or the key for another session, does not do.
    assert_eq!(core.send("s0", "hi".into(), "0123456789abcdef0123456789abcdef"), refused);
    assert_eq!(core.send("s1", "hi".into(), &key), refused);
    // A newer box makes the old key useless.
    let newer = boxed(&mut core, "s0");
    assert_ne!(key, newer);
    assert_eq!(core.send("s0", "hi".into(), &key), refused);
    // The right one works once.
    assert!(core.send("s0", "hi".into(), &newer).0);
    assert_eq!(core.send("s0", "again".into(), &newer), refused);
    assert_eq!(core.take_queued("s0"), vec!["hi".to_string()]);
    assert!(core.take_queued("s1").is_empty());
}

#[test]
fn messages_are_off_by_default() {
    let mut core = pill_core(1);
    assert!(!core.cfg.messages);
    // Where the bubble would be is just the row, and nothing is kept for the session.
    core.expanded = true;
    let st = core.style();
    let (bx, by) = bubble_at(st.panel_w, PANEL_PAD, st.lead());
    assert_eq!(core.hit(bx as f64, by as f64), Some(Target::Session("s0".into())));
    let key = boxed(&mut core, "s0");
    assert_eq!(core.send("s0", "hello".into(), &key), (false, "messages are off"));
    assert!(core.take_queued("s0").is_empty());
    assert!(!core.state.sessions["s0"].seen);
}

#[test]
fn a_session_at_a_prompt_gets_it_once_the_turn_ends() {
    let mut core = pill_core(1);
    core.cfg.messages = true;
    core.state.sessions.get_mut("s0").unwrap().status = Status::NeedsInput;
    // Nothing is typed, so the prompt cannot be answered by it; the Stop hook hands it over.
    let key = boxed(&mut core, "s0");
    assert!(core.send("s0", "no, use the other one".into(), &key).0);
    assert_eq!(core.take_queued("s0"), vec!["no, use the other one".to_string()]);
}

#[test]
fn only_the_end_of_the_sessions_own_turn_takes_messages() {
    let mut core = pill_core(1);
    core.cfg.messages = true;
    let key = boxed(&mut core, "s0");
    assert!(core.send("s0", "hi".into(), &key).0);
    // Any other event that asks is not a hook that would hand them over.
    assert_eq!(core.hook(event("s0", "PostToolUse", true)), None);
    let mut sub = event("s0", "Stop", true);
    sub.payload["agent_id"] = "a1".into();
    assert_eq!(core.hook(sub), None);
    assert_eq!(core.hook(event("s0", "Stop", true)), Some(vec!["hi".to_string()]));
}

#[test]
fn a_turn_with_messages_waiting_is_not_done() {
    let mut core = pill_core(1);
    core.cfg.messages = true;
    let key = boxed(&mut core, "s0");
    core.send("s0", "also update the docs".into(), &key);
    // The event and the messages go in one step, so the session never shows as done.
    assert_eq!(core.hook(event("s0", "Stop", true)), Some(vec!["also update the docs".to_string()]));
    assert_eq!(core.state.sessions["s0"].status, Status::Working);
    assert_eq!(core.state.sessions["s0"].activity, "Reading your message");
    // Nothing waiting: done.
    assert_eq!(core.hook(event("s0", "Stop", true)), Some(Vec::new()));
    assert_eq!(core.state.sessions["s0"].status, Status::Done);
    // Other hooks get no answer.
    assert_eq!(core.hook(event("s0", "UserPromptSubmit", false)), None);
}

#[test]
fn a_message_whose_turn_never_ends_well_is_dropped() {
    let unsent = |core: &Core| core.queued.is_empty() && core.flash.map(|f| f.1) == Some("message not sent");
    let waiting = || {
        let mut core = pill_core(2);
        core.cfg.messages = true;
        let key = boxed(&mut core, "s0");
        assert!(core.send("s0", "also update the docs".into(), &key).0);
        core
    };
    // Carried through the rest of the turn, prompts included, and other sessions' turns.
    let mut core = waiting();
    core.hook(event("s0", "PreToolUse", false));
    core.hook(event("s0", "PermissionRequest", false));
    core.hook(event("s1", "Stop", true));
    assert_eq!(core.queued["s0"].len(), 1);
    // The turn failed, or ended with nobody asking for it.
    for e in ["StopFailure", "Stop", "SessionEnd"] {
        let mut core = waiting();
        core.hook(event("s0", e, false));
        assert!(unsent(&core), "{e}");
    }
    // Interrupted: no hook tells, the tick finds out.
    let mut core = waiting();
    core.state.sessions.get_mut("s0").unwrap().status = Status::Idle;
    core.drop_unsent();
    assert!(unsent(&core));
}

#[test]
fn the_bubble_on_a_row_writes_that_session_a_message() {
    for critters in [false, true] {
        let mut core = pill_core(3);
        core.expanded = true;
        core.cfg.critters = critters;
        core.cfg.messages = true;
        let st = core.style();
        let mut top = PANEL_PAD;
        for s in core.lineup().sessions {
            let (bx, by) = bubble_at(st.panel_w, top, st.lead());
            assert_eq!(core.hit(bx as f64, by as f64), Some(Target::Message(s.id.clone())));
            // The rest of the row still jumps.
            assert_eq!(hit_id(&core, st.row_x as f64, (top + st.session_h(s) / 2.0) as f64), Some(s.id.clone()));
            top += st.session_h(s);
        }
    }
    // A session waiting for the user, or a Copilot one, cannot take a message: no bubble.
    let mut core = pill_core(2);
    core.cfg.messages = true;
    core.expanded = true;
    core.state.sessions.get_mut("s0").unwrap().status = Status::Done;
    core.state.sessions.get_mut("s1").unwrap().origin.agent = Agent::Copilot;
    let st = core.style();
    let mut top = PANEL_PAD;
    for s in core.lineup().sessions {
        let (bx, by) = bubble_at(st.panel_w, top, st.lead());
        assert_eq!(core.hit(bx as f64, by as f64), Some(Target::Session(s.id.clone())));
        top += st.session_h(s);
    }
    // Clicking it starts the message window, not a jump; a demo core opens nothing.
    let mut core = pill_core(1);
    core.cfg.messages = true;
    core.expanded = true;
    let st = core.style();
    let (bx, by) = bubble_at(st.panel_w, PANEL_PAD, st.lead());
    core.pointer_enter(bx as f64, by as f64);
    core.click(Button::Left);
    assert!(core.message.is_none());
    // The panel folds away so it does not cover the box.
    assert!(!core.expanded);
    assert!(!core.state.sessions["s0"].seen);
}
