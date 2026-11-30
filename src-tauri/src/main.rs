use clap::Parser;
use cotorra_app_lib::CliArgs;

fn main() {
    // Transcription worker: runs transcribe.cpp in isolation and never touches
    // Tauri, the CLI, or single-instance handling.
    if cotorra_app_lib::engine_supervisor::is_worker_invocation() {
        std::process::exit(cotorra_app_lib::engine_supervisor::run_worker());
    }

    let cli_args = CliArgs::parse();
    cotorra_app_lib::run(cli_args)
}
