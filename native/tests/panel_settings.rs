mod common;

use common::{open, start, strings};
use opendive_core::Ending;
use opendive_native::desktop::{ClaudeState, CodexState, Offered, OllamaState, Provider, Saved, Spent};
use opendive_native::fakes::FakeDesktop;
use opendive_native::model_settings::{CUSTOM, Said};
use opendive_native::panel::Page;

const ADDRESS: &str = "http://localhost:1234/v1";

fn saved(provider: Provider, model: &str, key_end: &str, address: &str) -> Saved {
    Saved {
        provider,
        model: model.to_owned(),
        key_end: key_end.to_owned(),
        address: address.to_owned(),
    }
}

fn with_saved(saved: Saved, key: &str) -> FakeDesktop {
    let desktop = FakeDesktop::default();
    *desktop.saved.borrow_mut() = Some(saved);
    *desktop.saved_key.borrow_mut() = key.to_owned();
    desktop
}

fn without_model() -> FakeDesktop {
    let desktop = FakeDesktop::default();
    desktop.model_name.borrow_mut().clear();
    desktop
}

fn offered(models: &[&str]) -> Vec<Offered> {
    models
        .iter()
        .map(|name| Offered {
            value: (*name).to_owned(),
            label: (*name).to_owned(),
        })
        .collect()
}

/// What a program on the page says, as it reads.
fn status(window: &common::Window) -> String {
    window
        .model_page()
        .program()
        .expect("a program is asked")
        .said
        .iter()
        .map(|said| match said {
            Said::Text(text) | Said::Typed(text) => (*text).to_owned(),
            Said::Failed(text) => text.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn opens_from_the_models_name_in_place_of_the_rest_of_the_window() {
    let mut window = open();

    window.press_model();

    assert_eq!(window.panel.page(), Some(Page::Model));
    assert_eq!(
        window.model_page().note(),
        ("The key is kept on this computer and sent only to the provider.", false)
    );
}

#[test]
fn shows_everything_spent_so_far_once_there_is_any() {
    let mut window = open();
    window.press_model();
    assert_eq!(window.model_page().spent(), None);
    window.panel.leave_model_settings();

    window.desktop.total.set(Spent {
        dollars: 1.0234,
        tokens: 1200,
    });
    window.press_model();

    assert_eq!(
        window.model_page().spent().as_deref(),
        Some("Spent so far: $1.0234 and 1,200 tokens.")
    );
}

#[test]
fn starts_empty_when_nothing_is_saved_and_cannot_be_saved_without_a_key() {
    let mut window = start(without_model());

    window.press_model();

    let page = window.model_page();
    assert_eq!(page.provider(), Provider::OpenRouter);
    assert_eq!(page.key(), "");
    assert_eq!(page.key_placeholder(), "Paste your key");
    assert_eq!(page.picked(), "");
    assert_eq!(page.choices()[0], (CUSTOM.to_owned(), "Custom".to_owned()));
    assert_eq!(page.model_by_hand(), None);
    assert!(!page.ready());
    assert!(!page.can_forget());
}

#[test]
fn shows_what_is_saved_and_of_the_key_only_how_it_ends() {
    let mut window = start(with_saved(saved(Provider::OpenAi, "some-model", "6789", ""), "sk-test-0123456789"));

    window.press_model();

    let page = window.model_page();
    assert_eq!(page.provider(), Provider::OpenAi);
    assert_eq!(page.picked(), CUSTOM);
    assert_eq!(page.model_name(), "some-model");
    assert!(page.model_by_hand().is_some());
    assert_eq!(page.key(), "");
    assert_eq!(page.key_placeholder(), "Saved, ends in 6789");
    assert_eq!(page.key_hint().as_deref(), Some("From platform.openai.com/api-keys"));
}

#[test]
fn saves_the_provider_the_key_and_the_model_and_goes_back_to_show_the_model_in_use() {
    let mut window = start(without_model());
    window.press_model();

    window.on_model_page(|page| {
        page.choose_provider(Provider::OpenAi);
        page.write_key("sk-test-0123456789");
        page.pick_model(CUSTOM);
        page.write_model("some-model");
    });
    window.save_model();

    assert_eq!(window.sent("saveSettings"), strings(&["saveSettings openai"]));
    assert_eq!(*window.desktop.saved_key.borrow(), "sk-test-0123456789");
    assert_eq!(
        *window.desktop.saved.borrow(),
        Some(saved(Provider::OpenAi, "some-model", "6789", ""))
    );
    assert_eq!(window.panel.page(), None);
    assert_eq!(window.panel.model_label(), "some-model");
}

#[test]
fn shows_the_providers_usual_model_when_none_is_named() {
    let mut window = start(without_model());
    window.press_model();

    window.on_model_page(|page| page.write_key("or-test-0123456789"));
    window.save_model();

    assert_eq!(window.panel.model_label(), "usual-openrouter-model");
}

#[test]
fn changes_the_model_alone_keeping_the_key_that_is_saved() {
    let mut window = start(with_saved(saved(Provider::OpenAi, "", "6789", ""), "sk-test-0123456789"));
    window.press_model();

    window.on_model_page(|page| page.pick_model("gpt-6.3-astra"));
    window.save_model();

    assert_eq!(*window.desktop.saved_key.borrow(), "sk-test-0123456789");
    assert_eq!(window.desktop.saved.borrow().as_ref().unwrap().model, "gpt-6.3-astra");
}

#[test]
fn shows_a_saved_model_that_is_in_the_list_as_picked_there() {
    let mut window = start(with_saved(
        saved(Provider::OpenRouter, "anthropic/claude-opus-5.5", "6789", ""),
        "k",
    ));

    window.press_model();

    assert_eq!(window.model_page().picked(), "anthropic/claude-opus-5.5");
    assert_eq!(window.model_page().model_by_hand(), None);
}

#[test]
fn cannot_be_saved_with_a_custom_model_that_has_no_name() {
    let mut window = start(with_saved(saved(Provider::OpenAi, "", "6789", ""), "k"));
    window.press_model();

    window.on_model_page(|page| page.pick_model(CUSTOM));

    assert!(!window.model_page().ready());
    window.save_model();
    assert!(window.sent("saveSettings").is_empty());
}

#[test]
fn does_not_carry_a_model_from_one_provider_to_the_other() {
    let mut window = start(with_saved(saved(Provider::OpenAi, "gpt-6.3-astra", "6789", ""), "k"));
    window.press_model();

    window.on_model_page(|page| page.choose_provider(Provider::OpenRouter));
    assert_eq!(window.model_page().picked(), "");

    window.on_model_page(|page| page.choose_provider(Provider::OpenAi));
    assert_eq!(window.model_page().picked(), "gpt-6.3-astra");
}

#[test]
fn asks_for_a_key_again_when_the_provider_is_changed() {
    let mut window = start(with_saved(saved(Provider::OpenAi, "", "6789", ""), "sk-test-0123456789"));
    window.press_model();

    window.on_model_page(|page| page.choose_provider(Provider::OpenRouter));

    assert_eq!(window.model_page().key_placeholder(), "Paste your key");
    assert!(!window.model_page().ready());
    window.save_model();
    assert!(window.sent("saveSettings").is_empty());
}

#[test]
fn forgets_what_is_saved_and_says_a_model_is_to_be_added() {
    let mut window = start(with_saved(saved(Provider::OpenAi, "", "6789", ""), "sk-test-0123456789"));
    window.press_model();

    window.panel.forget_model();

    assert_eq!(window.sent("forgetSettings"), strings(&["forgetSettings"]));
    assert_eq!(window.panel.page(), None);
    assert_eq!(window.panel.model_label(), "Add a model");
}

#[test]
fn shows_why_it_could_not_be_saved_and_stays_open_with_what_was_written() {
    let desktop = FakeDesktop::default();
    *desktop.no_saving.borrow_mut() = "The settings could not be saved: the disk is full".to_owned();
    let mut window = start(desktop);
    window.press_model();
    window.on_model_page(|page| page.write_key("sk-test-0123456789"));

    window.save_model();

    let page = window.model_page();
    assert_eq!(page.note(), ("The settings could not be saved: the disk is full", true));
    assert_eq!(page.key(), "sk-test-0123456789");
    assert!(page.ready());
}

// For a ChatGPT subscription.

fn codex_ready() -> CodexState {
    CodexState::Ready {
        models: vec![
            Offered {
                value: "first".to_owned(),
                label: "First".to_owned(),
            },
            Offered {
                value: "second".to_owned(),
                label: "Second".to_owned(),
            },
        ],
    }
}

fn with_codex(state: Option<CodexState>) -> FakeDesktop {
    let desktop = FakeDesktop::default();
    *desktop.codex.borrow_mut() = state;
    desktop
}

fn choose(window: &mut common::Window, provider: Provider) {
    window.press_model();
    window.on_model_page(|page| page.choose_provider(provider));
}

#[test]
fn asks_for_no_key_and_says_where_the_pictures_and_the_voice_go() {
    let mut window = start(with_codex(Some(codex_ready())));

    choose(&mut window, Provider::ChatGpt);

    let page = window.model_page();
    assert!(!page.asks_key());
    assert!(!page.asks_address());
    assert!(page.has_model());
    assert_eq!(status(&window), "Signed in to Codex with ChatGPT. No key needed.");
    let (note, _) = page.note();
    assert!(note.contains("go to OpenAI through Codex"));
    assert!(note.contains("Your voice is transcribed on this computer."));
}

#[test]
fn asks_codex_only_once_its_provider_is_chosen_and_cannot_be_saved_until_it_answers() {
    let mut window = start(with_codex(None));
    window.press_model();
    assert!(window.sent("codexState").is_empty());

    window.on_model_page(|page| page.choose_provider(Provider::ChatGpt));

    assert_eq!(window.sent("codexState"), strings(&["codexState"]));
    assert_eq!(status(&window), "Looking for Codex…");
    assert!(!window.model_page().ready());
}

#[test]
fn says_what_to_do_when_codex_is_not_ready_and_looks_again_when_asked() {
    let mut window = start(with_codex(Some(CodexState::Missing)));
    choose(&mut window, Provider::ChatGpt);
    assert!(status(&window).contains("npm install -g @openai/codex"));
    assert!(!window.model_page().ready());

    let check = |window: &mut common::Window, state: CodexState| {
        *window.desktop.codex.borrow_mut() = Some(state);
        window.on_model_page(|page| page.check_again());
    };

    check(&mut window, CodexState::SignedOut);
    assert!(status(&window).contains("isn't signed in"));
    assert!(status(&window).contains("codex login"));

    check(&mut window, CodexState::OtherAccount);
    assert!(status(&window).contains("billed by use"));
    assert!(!window.model_page().ready());

    check(
        &mut window,
        CodexState::Failed {
            message: "It ended by itself.".to_owned(),
        },
    );
    assert_eq!(status(&window), "It ended by itself.");

    check(&mut window, codex_ready());
    assert!(!window.model_page().program().unwrap().check_again);
    assert!(window.model_page().ready());
}

#[test]
fn offers_the_models_of_the_plan_and_saves_the_one_picked() {
    let mut window = start(with_codex(Some(codex_ready())));
    choose(&mut window, Provider::ChatGpt);
    let labels: Vec<String> = window.model_page().choices().into_iter().map(|(_, label)| label).collect();
    assert_eq!(labels, strings(&["First (most commonly used)", "Second"]));

    window.on_model_page(|page| page.pick_model("second"));
    window.save_model();

    assert_eq!(*window.desktop.saved.borrow(), Some(saved(Provider::ChatGpt, "second", "", "")));
    assert_eq!(window.panel.model_label(), "second");
}

#[test]
fn goes_back_to_the_usual_model_when_the_plan_no_longer_offers_the_saved_one() {
    let desktop = with_codex(Some(codex_ready()));
    *desktop.saved.borrow_mut() = Some(saved(Provider::ChatGpt, "gone", "", ""));
    let mut window = start(desktop);
    window.press_model();
    assert_eq!(window.model_page().picked(), "");

    window.save_model();

    assert_eq!(window.desktop.saved.borrow().as_ref().unwrap().model, "");
    assert_eq!(window.panel.model_label(), "ChatGPT");
}

#[test]
fn does_not_show_what_was_spent_on_keys() {
    let desktop = with_codex(Some(codex_ready()));
    desktop.total.set(Spent {
        dollars: 1.0234,
        tokens: 0,
    });
    let mut window = start(desktop);

    choose(&mut window, Provider::ChatGpt);

    assert_eq!(window.model_page().spent(), None);
}

#[test]
fn leaves_an_answer_from_codex_that_comes_once_another_provider_is_chosen() {
    let mut window = start(with_codex(None));
    choose(&mut window, Provider::ChatGpt);
    window.on_model_page(|page| page.choose_provider(Provider::OpenRouter));

    window.on_model_page(|page| page.codex_answered(codex_ready()));
    window.on_model_page(|page| page.choose_provider(Provider::ChatGpt));

    assert_eq!(status(&window), "Looking for Codex…");
}

// For a Claude subscription.

fn claude_ready() -> ClaudeState {
    ClaudeState::Ready {
        models: opendive_model::claude::offered(),
    }
}

fn with_claude(state: Option<ClaudeState>) -> FakeDesktop {
    let desktop = FakeDesktop::default();
    *desktop.claude.borrow_mut() = state;
    desktop
}

#[test]
fn claude_asks_for_no_key_and_says_where_the_pictures_and_the_voice_go() {
    let mut window = start(with_claude(Some(claude_ready())));

    choose(&mut window, Provider::Claude);

    let page = window.model_page();
    assert!(!page.asks_key());
    assert!(!page.asks_address());
    assert!(page.has_model());
    assert_eq!(status(&window), "Signed in to Claude Code with your Claude account. No key needed.");
    let (note, _) = page.note();
    assert!(note.contains("go to Anthropic through Claude Code"));
    assert!(note.contains("Your voice is transcribed on this computer."));
    assert_eq!(page.spent(), None);
}

#[test]
fn asks_claude_code_only_once_its_provider_is_chosen_and_cannot_be_saved_until_it_answers() {
    let mut window = start(with_claude(None));
    window.press_model();
    assert!(window.sent("claudeState").is_empty());

    window.on_model_page(|page| page.choose_provider(Provider::Claude));

    assert_eq!(window.sent("claudeState"), strings(&["claudeState"]));
    assert_eq!(status(&window), "Looking for Claude Code…");
    assert!(!window.model_page().ready());
}

#[test]
fn says_what_to_do_when_claude_code_is_not_ready_and_looks_again_when_asked() {
    let mut window = start(with_claude(Some(ClaudeState::Missing)));
    choose(&mut window, Provider::Claude);
    assert!(status(&window).contains("npm install -g @anthropic-ai/claude-code"));
    assert!(!window.model_page().ready());

    let check = |window: &mut common::Window, state: ClaudeState| {
        *window.desktop.claude.borrow_mut() = Some(state);
        window.on_model_page(|page| page.check_again());
    };

    check(&mut window, ClaudeState::SignedOut);
    assert!(status(&window).contains("isn't signed in"));
    assert!(status(&window).contains("claude auth login"));

    check(&mut window, ClaudeState::OtherAccount);
    assert!(status(&window).contains("billed by use"));
    assert!(!window.model_page().ready());

    check(&mut window, claude_ready());
    assert!(!window.model_page().program().unwrap().check_again);
    assert!(window.model_page().ready());
}

#[test]
fn offers_claude_code_s_models_and_saves_the_one_picked() {
    let mut window = start(with_claude(Some(claude_ready())));
    choose(&mut window, Provider::Claude);
    let labels: Vec<String> = window.model_page().choices().into_iter().map(|(_, label)| label).collect();
    assert_eq!(
        labels,
        strings(&["Claude Code's default (most commonly used)", "Opus", "Sonnet", "Haiku"])
    );
    assert_eq!(window.model_page().picked(), "");

    window.on_model_page(|page| page.pick_model("sonnet"));
    window.save_model();

    assert_eq!(*window.desktop.saved.borrow(), Some(saved(Provider::Claude, "sonnet", "", "")));
    assert_eq!(window.panel.model_label(), "sonnet");
}

#[test]
fn leaves_an_answer_from_claude_code_that_comes_once_another_provider_is_chosen() {
    let mut window = start(with_claude(None));
    choose(&mut window, Provider::Claude);
    window.on_model_page(|page| page.choose_provider(Provider::OpenRouter));

    window.on_model_page(|page| page.claude_answered(claude_ready()));
    window.on_model_page(|page| page.choose_provider(Provider::Claude));

    assert_eq!(status(&window), "Looking for Claude Code…");
}

// For Ollama.

fn ollama_ready() -> OllamaState {
    OllamaState::Ready {
        models: offered(&["sees:4b", "sees:8b"]),
    }
}

fn with_ollama(state: OllamaState) -> FakeDesktop {
    let desktop = FakeDesktop::default();
    *desktop.ollama.borrow_mut() = state;
    desktop
}

#[test]
fn asks_for_no_key_and_saves_the_model_picked() {
    let mut window = start(with_ollama(ollama_ready()));
    choose(&mut window, Provider::Ollama);
    let page = window.model_page();
    assert!(!page.asks_key());
    let labels: Vec<String> = page.choices().into_iter().map(|(_, label)| label).collect();
    assert_eq!(labels, strings(&["sees:4b", "sees:8b"]));
    let (note, _) = page.note();
    assert!(note.contains("your voice stay on this computer"));

    window.on_model_page(|page| page.pick_model("sees:8b"));
    window.save_model();

    assert_eq!(*window.desktop.saved.borrow(), Some(saved(Provider::Ollama, "sees:8b", "", "")));
    assert_eq!(window.panel.model_label(), "sees:8b");
}

#[test]
fn saves_the_first_model_by_name_when_none_was_picked_or_the_saved_one_is_gone() {
    let desktop = with_ollama(ollama_ready());
    *desktop.saved.borrow_mut() = Some(saved(Provider::Ollama, "gone:4b", "", ""));
    let mut window = start(desktop);
    window.press_model();

    window.save_model();

    assert_eq!(window.desktop.saved.borrow().as_ref().unwrap().model, "sees:4b");
}

#[test]
fn says_what_to_do_when_ollama_is_not_ready_and_looks_again_when_asked() {
    let mut window = open();
    choose(&mut window, Provider::Ollama);
    assert!(status(&window).contains("Ollama isn't running."));
    assert!(!window.model_page().ready());

    *window.desktop.ollama.borrow_mut() = OllamaState::NoModels;
    window.on_model_page(|page| page.check_again());
    assert!(status(&window).contains("ollama pull"));
    assert!(!window.model_page().ready());

    *window.desktop.ollama.borrow_mut() = ollama_ready();
    window.on_model_page(|page| page.check_again());
    assert!(!window.model_page().program().unwrap().check_again);
    assert!(window.model_page().ready());
}

// For a server of one's own.

#[test]
fn needs_an_address_and_a_model_and_no_key() {
    let mut window = open();
    choose(&mut window, Provider::Other);
    assert_eq!(window.model_page().key_placeholder(), "Only if the server needs one");
    assert!(!window.model_page().ready());

    window.on_model_page(|page| page.write_address(ADDRESS));
    assert!(!window.model_page().ready());
    window.on_model_page(|page| page.write_model("local-model"));
    window.save_model();

    assert_eq!(
        *window.desktop.saved.borrow(),
        Some(saved(Provider::Other, "local-model", "", ADDRESS))
    );
    assert_eq!(window.panel.model_label(), "local-model");
}

#[test]
fn shows_what_is_saved_and_its_key_only_for_its_own_address() {
    let mut window = start(with_saved(saved(Provider::Other, "local-model", "6789", ADDRESS), "key-6789"));
    window.press_model();
    assert_eq!(window.model_page().address(), ADDRESS);
    assert_eq!(window.model_page().model_name(), "local-model");
    assert_eq!(window.model_page().key_placeholder(), "Saved, ends in 6789");

    window.on_model_page(|page| page.write_address("https://elsewhere.example.com/v1"));

    assert_eq!(window.model_page().key_placeholder(), "Only if the server needs one");
}

#[test]
fn does_not_show_what_was_spent_on_keys_and_does_not_give_its_model_to_another_provider() {
    let desktop = with_saved(saved(Provider::Other, "local-model", "", ADDRESS), "");
    desktop.total.set(Spent {
        dollars: 1.0234,
        tokens: 0,
    });
    let mut window = start(desktop);
    window.press_model();
    assert_eq!(window.model_page().spent(), None);

    window.on_model_page(|page| page.choose_provider(Provider::OpenRouter));

    assert!(window.model_page().spent().is_some());
    assert_eq!(window.model_page().picked(), "");
}

#[test]
fn goes_back_without_saving_anything() {
    let mut window = open();
    window.press_model();
    window.on_model_page(|page| page.write_key("sk-test-0123456789"));

    window.panel.leave_model_settings();

    assert_eq!(window.panel.page(), None);
    assert!(window.sent("saveSettings").is_empty());
    assert_eq!(window.panel.model_label(), "test-model");
}

#[test]
fn clears_what_was_said_about_the_old_setup_once_a_new_one_is_saved() {
    let mut window = open();
    *window.desktop.refusal.borrow_mut() = "The model turned the request down (401): Incorrect API key provided.".to_owned();
    window.run("click 1 1");
    assert!(window.alert());
    window.press_model();

    window.on_model_page(|page| page.write_key("sk-test-0123456789"));
    window.save_model();

    assert!(!window.alert());
}

#[test]
fn cannot_be_opened_while_a_goal_is_worked_on() {
    let mut window = open();

    window.run("open the settings");

    assert!(window.panel.model_locked());
    window.press_model();
    assert_eq!(window.panel.page(), None);
}

// The settings.

#[test]
fn opens_them_from_the_gear_which_shuts_them_again() {
    let mut window = open();

    window.panel.press_settings();
    assert_eq!(window.panel.page(), Some(Page::Settings));
    assert!(window.panel.settings().is_some());

    window.panel.press_settings();
    assert_eq!(window.panel.page(), None);
}

#[test]
fn goes_back_from_the_model_to_where_it_was_opened_from() {
    let mut window = open();
    window.panel.press_settings();
    window.panel.open_model_from_settings();
    window.settle();
    assert_eq!(window.panel.page(), Some(Page::Model));

    window.panel.leave_model_settings();
    assert_eq!(window.panel.page(), Some(Page::Settings));
    window.panel.back();
    assert_eq!(window.panel.page(), None);

    window.press_model();
    window.panel.leave_model_settings();
    assert_eq!(window.panel.page(), None);
}

#[test]
fn opens_the_folder_of_the_log_or_says_why_it_could_not() {
    let mut window = open();
    window.panel.press_settings();

    window.panel.open_logs();
    assert_eq!(window.sent("openLogs"), strings(&["openLogs"]));
    assert_eq!(window.panel.settings().unwrap().log_problem, "");

    *window.desktop.refusal.borrow_mut() = "The folder could not be opened.".to_owned();
    window.panel.open_logs();
    assert_eq!(window.panel.settings().unwrap().log_problem, "The folder could not be opened.");
}

#[test]
fn cannot_open_the_settings_while_a_goal_is_worked_on() {
    let mut window = open();
    window.run("open the settings");

    assert!(window.panel.settings_locked());
    window.panel.press_settings();
    assert_eq!(window.panel.page(), None);

    window.finish(Ending::Shown);
    window.panel.press_settings();
    assert_eq!(window.panel.page(), Some(Page::Settings));
}
