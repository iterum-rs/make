//! iterum-make: GNU make, rewritten in Rust (thin entry point; see `lib.rs`).

fn main() {
    let argv: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    // Makefiles that include themselves nest deeply (GNU make stops at the descriptor limit).
    let status = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || iterum_make::run(argv))
        .map_or(2, |h| h.join().unwrap_or(2));
    std::process::exit(status);
}
