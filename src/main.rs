//! iterum-make: GNU make, rewritten in Rust (thin entry point; see `lib.rs`).

fn main() {
    let argv: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    std::process::exit(iterum_make::run(argv));
}
