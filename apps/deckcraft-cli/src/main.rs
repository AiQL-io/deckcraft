//! Headless DeckCraft (the program is the library, so a wrapper can run it too).
#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    deckcraft_cli::main()
}
