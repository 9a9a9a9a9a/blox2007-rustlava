use std::process::ExitCode;

// mimalloc handles many small, short-lived request allocations faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    app::configure().run()
}
