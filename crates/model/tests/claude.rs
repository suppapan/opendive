use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use opendive_core::{Ask, Display, Frame, Model, ModelError, Point, Size, Stop, Turn};
use opendive_model::ClaudeModel;
use opendive_model::claude::{LOCKED, Offered, Process, State, Wire, find_in, offered, state_of, status};
use opendive_model::fakes::FakeClaude;
use serde_json::json;

/// A small grey picture of a small screen.
fn picture() -> Frame {
    let size = Size::new(64, 36);
    let display = Display {
        id: 1,
        origin: Point::new(0, 0),
        size,
        primary: true,
    };
    Frame::new(display, size, vec![128; 4 * 64 * 36]).unwrap()
}

fn model(claude: &FakeClaude, name: Option<&str>) -> ClaudeModel<FakeClaude> {
    let claude = claude.clone();
    ClaudeModel::new(name.map(str::to_owned), move |_| Ok(claude.clone()))
}

/// Asks once, with one earlier turn behind it.
fn ask(model: &mut ClaudeModel<FakeClaude>) -> Result<String, ModelError> {
    let past = [Turn {
        reply: "click 3 4".into(),
        results: vec!["click 3 4 (carried out)".into()],
        said: vec![],
    }];
    model.next(&Ask {
        goal: "open the settings",
        picture: &picture(),
        controls: "#3 button \"Save\" 10 20\n",
        past: &past,
    })
}

#[test]
fn the_reply_is_claude_s_result() {
    let claude = FakeClaude::replying("click 10 20\nwait 100");

    assert_eq!(ask(&mut model(&claude, None)).unwrap(), "click 10 20\nwait 100");
}

#[test]
fn the_instructions_the_goal_and_the_picture_are_sent() {
    let claude = FakeClaude::replying("click 10 20");

    ask(&mut model(&claude, None)).unwrap();

    let sent = claude.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["type"], "user");
    let content = &sent[0]["message"]["content"];
    assert!(content[0]["text"].as_str().unwrap().contains("64×36 pixels"));
    let text = content[1]["text"].as_str().unwrap();
    assert!(text.contains("Goal: open the settings"));
    assert!(text.contains("click 3 4 (carried out)"));
    assert!(text.contains("#3 button \"Save\" 10 20"));
    assert_eq!(content[2]["source"]["media_type"], "image/jpeg");
    assert!(content[2]["source"]["data"].as_str().unwrap().starts_with("/9j/"));
}

#[test]
fn the_model_named_is_asked_for_and_none_means_claude_code_s_own() {
    let asked: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
    for name in [None, Some("sonnet"), Some("  ")] {
        let (claude, record) = (FakeClaude::replying("click 1 2"), asked.clone());
        let mut model = ClaudeModel::new(name.map(str::to_owned), move |model| {
            record.lock().unwrap().push(model.map(str::to_owned));
            Ok(claude.clone())
        });
        ask(&mut model).unwrap();
    }

    assert_eq!(*asked.lock().unwrap(), [None, Some("sonnet".to_owned()), None]);
}

#[test]
fn every_turn_starts_a_claude_code_of_its_own() {
    let starts = Arc::new(Mutex::new(0));
    let (claude, counted) = (FakeClaude::replying("click 1 2"), starts.clone());
    let mut model = ClaudeModel::new(None, move |_| {
        *counted.lock().unwrap() += 1;
        Ok(claude.clone())
    });

    ask(&mut model).unwrap();
    ask(&mut model).unwrap();

    assert_eq!(*starts.lock().unwrap(), 2);
}

#[test]
fn claude_code_has_nothing_to_act_with() {
    for setting in [
        "--tools",
        "--strict-mcp-config",
        "--setting-sources",
        "--disable-slash-commands",
        "--no-session-persistence",
    ] {
        assert!(LOCKED.contains(&setting), "{setting}");
    }
    let tools = LOCKED.iter().position(|each| *each == "--tools").unwrap();
    assert_eq!(LOCKED[tools + 1], "");
    let sources = LOCKED.iter().position(|each| *each == "--setting-sources").unwrap();
    assert_eq!(LOCKED[sources + 1], "");
}

#[test]
fn a_claude_code_that_starts_with_tools_or_servers_is_not_asked() {
    for (field, value) in [("tools", json!(["Bash"])), ("mcp_servers", json!([{ "name": "files" }]))] {
        let mut init = FakeClaude::init();
        init[field] = value;
        let claude = FakeClaude::telling(vec![init, json!({ "type": "result", "subtype": "success", "result": "click 1 2" })]);

        let error = ask(&mut model(&claude, None)).unwrap_err();

        assert!(error.to_string().contains("tried to do something other than answer"), "{error}");
    }
}

#[test]
fn an_account_paid_by_use_is_never_asked() {
    let mut init = FakeClaude::init();
    init["apiKeySource"] = "ANTHROPIC_API_KEY".into();
    let claude = FakeClaude::telling(vec![init, json!({ "type": "result", "subtype": "success", "result": "click 1 2" })]);

    let error = ask(&mut model(&claude, None)).unwrap_err();

    assert!(matches!(error, ModelError::NotSetUp(_)), "{error}");
    assert!(error.to_string().contains("billed by use"), "{error}");
}

#[test]
fn a_turn_that_begins_to_act_is_ended() {
    let claude = FakeClaude::telling(vec![
        FakeClaude::init(),
        json!({ "type": "assistant", "message": { "content": [
            { "type": "thinking", "thinking": "I will look." },
            { "type": "tool_use", "name": "Bash", "input": { "command": "ls" } },
        ] } }),
        json!({ "type": "result", "subtype": "success", "result": "click 1 2" }),
    ]);

    let error = ask(&mut model(&claude, None)).unwrap_err();

    assert_eq!(
        error.to_string(),
        "Claude could not answer through Claude Code: it tried to do something other than answer (tool_use), so it was stopped."
    );
}

#[test]
fn what_claude_code_asks_for_is_refused() {
    let claude = FakeClaude::telling(vec![
        FakeClaude::init(),
        json!({ "type": "control_request", "request_id": "1", "request": { "subtype": "can_use_tool" } }),
        json!({ "type": "result", "subtype": "success", "result": "click 1 2" }),
    ]);

    assert!(ask(&mut model(&claude, None)).is_err());
}

#[test]
fn a_stop_ends_the_turn_being_answered() {
    let stop = Stop::default();
    let mut claude = FakeClaude::replying("click 10 20");
    claude.stopping = Some(stop.clone());

    let error = ask(&mut model(&claude, None).with_stop(stop)).unwrap_err();

    assert_eq!(error, ModelError::Stopped);
}

#[test]
fn a_turn_that_failed_carries_claude_code_s_own_reason() {
    let failures = [
        (
            json!({ "subtype": "success", "is_error": true, "result": "Claude usage limit reached." }),
            "Claude usage limit reached.",
        ),
        (
            json!({ "subtype": "error_during_execution", "is_error": true, "errors": ["Overloaded."] }),
            "Overloaded.",
        ),
        (
            json!({ "subtype": "error_during_execution", "is_error": true }),
            "it stopped without an answer and gave no reason.",
        ),
    ];
    for (mut result, shown) in failures {
        result["type"] = "result".into();
        let claude = FakeClaude::telling(vec![FakeClaude::init(), result]);

        let error = ask(&mut model(&claude, None)).unwrap_err();

        assert_eq!(error.to_string(), format!("Claude could not answer through Claude Code: {shown}"));
    }
}

#[test]
fn a_turn_with_nothing_written_cannot_be_read() {
    let claude = FakeClaude::replying("  ");

    let error = ask(&mut model(&claude, None)).unwrap_err();

    assert_eq!(error.to_string(), "The model's answer could not be read: the answer was empty");
}

#[test]
fn a_claude_code_that_cannot_be_started_says_why() {
    let mut model = ClaudeModel::<FakeClaude>::new(None, |_| Err(ModelError::NotSetUp("Claude Code was not found.".into())));

    let error = ask(&mut model).unwrap_err();

    assert_eq!(error, ModelError::NotSetUp("Claude Code was not found.".into()));
}

#[test]
fn the_state_says_who_is_signed_in() {
    let signed_in = json!({ "loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty", "subscriptionType": "pro" });
    assert_eq!(state_of(Ok(signed_in)), State::Ready { models: offered() });

    let api_key = json!({ "loggedIn": true, "authMethod": "api_key", "apiProvider": "firstParty" });
    assert_eq!(state_of(Ok(api_key)), State::OtherAccount);

    let bedrock = json!({ "loggedIn": true, "authMethod": "claude.ai", "apiProvider": "bedrock" });
    assert_eq!(state_of(Ok(bedrock)), State::OtherAccount);

    assert_eq!(state_of(Ok(json!({ "loggedIn": false }))), State::SignedOut);

    let failed = state_of(Err("it could not be started: no".into()));
    assert_eq!(
        failed,
        State::Failed {
            message: "it could not be started: no".into()
        }
    );
}

#[test]
fn the_usual_model_comes_first_and_is_saved_as_nothing() {
    let models = offered();

    assert_eq!(models[0].value, "");
    assert!(models[0].label.contains("most commonly used"));
    let named: Vec<&str> = models[1..].iter().map(|model| model.value.as_str()).collect();
    assert_eq!(named, ["opus", "sonnet", "haiku"]);
}

#[test]
fn the_state_is_sent_in_the_shape_the_panel_reads() {
    let ready = serde_json::to_value(State::Ready { models: offered() }).unwrap();
    assert_eq!(ready["state"], "ready");
    assert_eq!(ready["models"][1], json!({ "value": "opus", "label": "Opus" }));
    assert_eq!(
        serde_json::to_value(State::OtherAccount).unwrap(),
        json!({ "state": "other-account" })
    );
    let _: Vec<Offered> = offered();
}

/// An empty folder for one test.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("opendive-claude-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// A script in place of Claude Code, of the kind npm installs. Asked who is signed in, it says;
/// otherwise it answers with one message naming its first argument, then waits until nothing more
/// can be said to it.
#[cfg(unix)]
fn script(folder: &Path) -> PathBuf {
    let file = folder.join("claude");
    fs::write(
        &file,
        concat!(
            "#!/bin/sh\n",
            "if [ \"$1\" = auth ]; then echo '{\"loggedIn\":true,\"authMethod\":\"claude.ai\"}'; exit 0; fi\n",
            "echo not a message\n",
            "echo \"{\\\"type\\\":\\\"started\\\",\\\"first\\\":\\\"$1\\\"}\"\n",
            "cat >/dev/null\n",
        ),
    )
    .unwrap();
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    file
}

#[cfg(unix)]
#[test]
fn claude_code_is_found_in_the_first_folder_that_has_it() {
    let (empty, full) = (folder("empty"), folder("full"));
    let file = script(&full);

    assert_eq!(find_in([empty.clone(), full]), Some(file));
    assert_eq!(find_in([empty, PathBuf::from("."), PathBuf::new()]), None);
}

#[cfg(unix)]
#[test]
fn a_script_can_be_started_and_heard() {
    let mut claude = Process::start(&script(&folder("started")), Some("haiku")).unwrap();

    let message = claude.receive(Duration::from_secs(20)).unwrap();

    assert_eq!(message, Some(json!({ "type": "started", "first": "-p" })));
}

#[cfg(unix)]
#[test]
fn a_script_says_who_is_signed_in() {
    let said = status(&script(&folder("status"))).unwrap();

    assert_eq!(state_of(Ok(said)), State::Ready { models: offered() });
}

#[test]
fn a_claude_code_that_is_not_there_says_so() {
    let error = Process::start(&folder("nowhere").join("claude.exe"), None).err().unwrap();

    assert!(error.starts_with("it could not be started"), "{error}");
}
