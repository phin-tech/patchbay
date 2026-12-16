//! Standalone `patchbay` CLI helper (`Contents/Helpers/patchbay`), sharing the exact command parser and logic of
//! `patchbay-cli`. `Contents/MacOS/Patchbay` also dispatches `patchbay-cli` before starting `NSApplication`.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = if args.is_empty() {
        vec!["--help".to_string()]
    } else {
        args
    };
    let code = match patchbay_cli::parse(&args) {
        Some(command) => command.run(&mut std::io::stdout()).unwrap_or(1),
        None => {
            if let Some(help) = patchbay_cli::parse(&["--help"]) {
                let _ = help.run(&mut std::io::stderr());
            }
            1
        }
    };
    std::process::exit(code);
}
