use super::*;

fn prompt(id: &str) -> HookMsg {
    let payload = serde_json::json!({ "session_id": id, "hook_event_name": "UserPromptSubmit", "prompt": "go on" });
    HookMsg { origin: Default::default(), payload, ts: now_ms(), takes_messages: false }
}

/// Two sessions, `s0` done with its answer made into audio, `s1` at work.
fn told() -> Core {
    let mut core = pill_core(2);
    let s0 = core.state.sessions.get_mut("s0").unwrap();
    s0.status = Status::Done;
    let turn = s0.since;
    core.speaker.made("s0", turn);
    core.tick();
    core
}

#[test]
fn an_answer_made_into_audio_waits_to_be_heard() {
    let core = told();
    assert_eq!(core.state.sessions["s0"].speech, Some(Speech::Unheard));
    assert_eq!(core.state.sessions["s1"].speech, None);
    // The drawn copies know too.
    assert_eq!(core.cast().iter().find(|s| s.id == "s0").unwrap().speech, Some(Speech::Unheard));
}

#[test]
fn the_speaker_takes_the_place_of_the_bubble() {
    let mut core = told();
    core.cfg.messages = true;
    core.expanded = true;
    let rows = placed(&core);
    let (bx, by) = rows[0].bubble;
    assert_eq!(core.hit(bx as f64, by as f64), Some(Target::Listen("s0".into())));
    // One at work has the bubble.
    let (bx, by) = rows[1].bubble;
    assert_eq!(core.hit(bx as f64, by as f64), Some(Target::Message("s1".into())));
}

#[test]
fn a_new_prompt_throws_the_answer_away() {
    let mut core = told();
    core.hook(prompt("s0"));
    assert_eq!(core.state.sessions["s0"].speech, None);
    assert_eq!(core.speaker.state("s0"), None);
}

#[test]
fn turning_it_off_forgets_every_answer() {
    let mut core = told();
    core.speaker.clear();
    core.speech_changed();
    assert_eq!(core.state.sessions["s0"].speech, None);
}

#[test]
fn demo_cores_never_ask_a_server() {
    let mut core = pill_core(1);
    core.cfg.read_aloud = true;
    let payload = serde_json::json!({
        "session_id": "s0", "hook_event_name": "Stop", "last_assistant_message": "All done."
    });
    core.hook(HookMsg { origin: Default::default(), payload, ts: now_ms(), takes_messages: false });
    assert_eq!(core.state.sessions["s0"].status, Status::Done);
    assert_eq!(core.speaker.state("s0"), None);
}
