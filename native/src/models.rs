//! The models offered by name for the providers that take a key. Codex, Claude Code and Ollama list their own,
//! and a server's model is written by hand.

use crate::desktop::{Offered, Provider};

/// The models of a provider that takes a key, or nothing for the others. All of them read pictures
/// and answer over the chat API. The empty one is the provider's usual one, which is chosen in
/// `crates/model/src/config.rs`: its label must match.
pub fn models(provider: Provider) -> Option<Vec<Offered>> {
    let listed: &[(&str, &str)] = match provider {
        Provider::OpenRouter => &[
            ("", "GPT-6.2 Sol (most commonly used)"),
            ("openai/gpt-6.3-astra", "GPT-6.3 Astra"),
            ("openai/gpt-6.1-terra", "GPT-6.1 Terra"),
            ("openai/gpt-6-luna", "GPT-6 Luna"),
            ("anthropic/claude-opus-5.5", "Claude Opus 5.5"),
            ("anthropic/claude-sonnet-5.5", "Claude Sonnet 5.5"),
            ("anthropic/claude-haiku-5.5", "Claude Haiku 5.5"),
            ("google/gemini-4-carbon", "Gemini 4 Carbon"),
            ("google/gemini-4-hydrogen", "Gemini 4 Hydrogen"),
            ("qwen/qwen4-max", "Qwen4 Max"),
        ],
        Provider::OpenAi => &[
            ("", "GPT-6.2 Sol (most commonly used)"),
            ("gpt-6.3-astra", "GPT-6.3 Astra"),
            ("gpt-6.1-terra", "GPT-6.1 Terra"),
            ("gpt-6-luna", "GPT-6 Luna"),
        ],
        Provider::ChatGpt | Provider::Claude | Provider::Ollama | Provider::Other => return None,
    };
    Some(
        listed
            .iter()
            .map(|(value, label)| Offered {
                value: (*value).to_owned(),
                label: (*label).to_owned(),
            })
            .collect(),
    )
}

/// Whether the provider takes a key and has its models listed here.
pub fn takes_key(provider: Provider) -> bool {
    models(provider).is_some()
}

/// Whether `model` is one the provider's list offers, so it need not be written by hand.
pub fn is_listed(provider: Provider, model: &str) -> bool {
    models(provider).is_some_and(|models| models.iter().any(|each| each.value == model))
}
