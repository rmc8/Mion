use std::process::ExitCode;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    let first_arg = std::env::args().nth(1);
    let builder = if matches!(first_arg.as_deref(), Some("key:generate")) {
        app::configure()
    } else {
        match app::configure_with_app_key() {
            Ok(builder) => builder,
            Err(err) => {
                eprintln!("Failed to initialise APP_KEY: {err}");
                return ExitCode::FAILURE;
            }
        }
    };
    builder.run()
}
