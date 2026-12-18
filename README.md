# opendive

An open-source alternative to OpenAI's Skydive: tell your computer what to do and watch it happen.
For Windows and macOS, with any provider and any model.

<a href="https://github.com/sourabhsinha396/opendive/releases/latest"><img src="docs/download-windows.svg" alt="Download for Windows" height="44"></a>
<a href="https://github.com/sourabhsinha396/opendive/releases/latest"><img src="docs/download-macos.svg" alt="Download for macOS" height="44"></a>
<a href="https://www.producthunt.com/products/opendive-2"><img src="docs/product-hunt.svg" alt="opendive on Product Hunt" height="44"></a>

![Told out loud to open Settings and turn on Dark mode, opendive opens it, clicks Appearance, then the switch, and the screen goes dark](docs/goal.gif)

## 100% open source, 100% local, 0 telemetry

With [Ollama](#models), the model and the voice both run on your computer. Nothing leaves it, and you need no key or account.

## Features

- [x] Say it or write it
- [x] Clicks, types, scrolls, drags, and opens apps, folders and websites by name
- [x] Asks for your **Yes** before it sends, buys, deletes, installs or closes something
- [x] Change your mind while it works, or press Esc to stop it
- [x] Waits while you move the mouse
- [x] Dry-run, to only see where it would act
- [x] Ctrl+Shift+Space or the tray icon to call it
- [x] Shows what a goal cost, when the provider says
- [x] ChatGPT plan, Claude plan, OpenRouter, OpenAI, Ollama, or any server with the same chat API

The Yes check reads the English names of buttons, fields and windows, so it can miss some. Watch what it does.

<p align="center">
  <b>Also from the maker of opendive</b><br>
  <a href="https://whileisleep.chat"><img src="docs/whileisleep.jpg" width="100%" alt="whileisleep: someone asleep, with a chat bubble that keeps answering"></a><br>
  <a href="https://whileisleep.chat"><b>whileisleep</b></a>: open-source customer chat where an AI agent answers from your own data, while you sleep.
</p>

## Install it

Free, no account, from [opendive.chat](https://opendive.chat/#download) or [GitHub releases](https://github.com/sourabhsinha396/opendive/releases/latest).
It is not signed yet, so your computer warns you first:

| System | What to do |
| --- | --- |
| Windows | Run the `.msi`, then **More info** > **Run anyway** |
| macOS | Drag it to Applications, open it, then System Settings > Privacy & Security > **Open Anyway** |

## Models

Press **Add a model** and pick one that can read a picture.

| Connection | Set up | Your goal and screen go to | Your voice |
| --- | --- | --- | --- |
| ChatGPT plan | `npm i -g @openai/codex`, then `codex login` | OpenAI, through Codex | Stays on your computer |
| Claude plan | `npm i -g @anthropic-ai/claude-code`, then `claude auth login` | Anthropic, through Claude Code | Stays on your computer |
| OpenRouter or OpenAI | Paste your key | That provider | That provider |
| Ollama | Pick a model, such as `qwen3-vl:4b` | Stays on your computer | Stays on your computer |
| Server | Its address and model | That address | That address, or stays on your computer |

- Each turn sends your goal, the steps so far and a picture of your main display.
- Your key and a log of each goal stay on your computer. The log leaves out keys and what was typed.
- Voice on your computer uses Whisper (60 MB, downloaded once you allow it).
- At start, opendive asks opendive.chat for the newest version. It downloads nothing by itself. A copy from the
  Microsoft Store does not ask: the Store updates it.

## Run it

Needs [Rust](https://rustup.rs), and on Windows the Visual Studio C++ build tools.

```sh
cargo run -p opendive-native   # the app
cargo test --workspace         # tests, with stand-ins for the screen, mouse and models
pnpm --dir web install && pnpm --dir web dev   # the website
```

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).
Only installers built by this repository's GitHub Actions are signed, each approved by hand.

- Committers, reviewers and approvers: [Sourabh Sinha](https://github.com/sourabhsinha396)
- Privacy: opendive sends nothing anywhere unless you ask it to, except the version check above. [Models](#models)
  lists what each connection sends.

## License

[MIT](LICENSE), © 2026 Sourabh Sinha. The name opendive and its logo are not part of the license.
