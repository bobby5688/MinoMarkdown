//! Shares one folder with phones over the local network, as the app's phone viewing does, for development:
//! `cargo run --manifest-path src-tauri/Cargo.toml --example remote_dev_server -- <folder> [--state <dir>] [--port <n>] [--loopback] [--password <text>]`.

// Release builds leave the development server out of the library (`remote::dev` is debug only), so the example is
// only a message there; `cargo test --release` and `cargo build --release --examples` still compile.
#[cfg(not(all(target_os = "macos", debug_assertions)))]
fn main() {
    eprintln!("remote_dev_server exists in debug builds on macOS only");
    std::process::exit(1);
}

#[cfg(all(target_os = "macos", debug_assertions))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(message) = mino_markdown_lib::remote_dev_server(&args) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
