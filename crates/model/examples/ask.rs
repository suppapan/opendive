//! Asks the real model one question about a picture, by hand. This calls the network and costs
//! a little money each time, which is why it is an example and not a test.
//!
//!     cargo run -p opendive-model --example ask -- PICTURE.png "click the Save button" [MODEL]
//!
//! With `--chatgpt` first, it is asked through the Codex installed here instead, which uses up a
//! little of what the ChatGPT plan allows. With `--claude` first, it is asked through the Claude
//! Code installed here, which uses up a little of what the Claude plan allows.
//!
//! The picture is sent as it is, so make it no wider than a screen frame (1280 pixels).
//! The key comes from the `.env` file, as in the app.

use std::process::ExitCode;
use std::time::Instant;

use opendive_core::{Ask, Display, Frame, Model, Point, Size};
use opendive_model::{ChatModel, ClaudeModel, CodexModel, Config};

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let plan = args.first().filter(|arg| *arg == "--chatgpt" || *arg == "--claude").cloned();
    if plan.is_some() {
        args.remove(0);
    }
    let (Some(file), Some(goal)) = (args.first(), args.get(1)) else {
        eprintln!("Write it as: ask [--chatgpt | --claude] PICTURE.png \"goal\" [MODEL]");
        return ExitCode::FAILURE;
    };
    // No .env file is fine: the keys may already be in the environment.
    let _ = dotenvy::dotenv();

    match ask(file, goal, args.get(2), plan.as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::FAILURE
        }
    }
}

fn ask(file: &str, goal: &str, model: Option<&String>, plan: Option<&str>) -> Result<(), String> {
    let mut asked: Box<dyn Model> = if plan == Some("--chatgpt") {
        Box::new(CodexModel::installed(model.cloned()))
    } else if plan == Some("--claude") {
        Box::new(ClaudeModel::installed(model.cloned()))
    } else {
        let config = Config::from_env(|name| match model {
            Some(model) if name == "OPENDIVE_MODEL" => Some(model.clone()),
            _ => std::env::var(name).ok(),
        })
        .map_err(|error| error.to_string())?;
        println!("model   {}", config.model);
        Box::new(
            ChatModel::over_http(config)
                .with_spent(|spent| println!("cost    ${:.6}, and {} tokens with no price", spent.dollars, spent.tokens)),
        )
    };

    let image = image::open(file)
        .map_err(|error| format!("{file} could not be opened: {error}"))?
        .into_rgba8();
    let size = Size::new(image.width(), image.height());
    let display = Display {
        id: 1,
        origin: Point::new(0, 0),
        size,
        primary: true,
    };
    let picture = Frame::new(display, size, image.into_raw()).map_err(|error| error.to_string())?;

    println!("picture {}×{}", size.width, size.height);
    let started = Instant::now();
    let reply = asked
        .next(&Ask {
            goal,
            picture: &picture,
            controls: "",
            past: &[],
        })
        .map_err(|error| error.to_string())?;
    println!("took    {} ms", started.elapsed().as_millis());
    println!("{reply}");
    Ok(())
}
