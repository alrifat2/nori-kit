use std::process::ExitCode;

use gpui::{ActivationPolicy, QuitMode};
use nori_platform_macos::privacy::prepare_text_reading;
use nori_ui::overlay::{Overlay, RingKind};

const USAGE: &str = "Usage: nori [--show | --utility]

  --show     Open the file ring at the cursor right away, without a drag
  --utility  Open the Utility ring at the cursor right away";

fn main() -> ExitCode {
    let mut show = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--show" => show = Some(RingKind::Files),
            "--utility" => show = Some(RingKind::Utilities),
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ => {
                eprintln!("Unknown option: {arg}\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            cx.set_activation_policy(ActivationPolicy::Accessory);
            cx.background_executor()
                .spawn(async {
                    if let Err(error) = prepare_text_reading() {
                        eprintln!("Text reading is not ready: {error}");
                    }
                })
                .detach();
            let overlay = Overlay::default();
            if let Some(kind) = show {
                overlay.open(kind, cx);
            }
            overlay.follow_input(cx);
        });
    ExitCode::SUCCESS
}
