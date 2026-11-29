//! DeckCraft in the browser (the program is the library, so a wrapper can start it too).
#![forbid(unsafe_code)]

#[cfg(target_arch = "wasm32")]
fn main() {
    deckcraft_web::start();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("deckcraft-web only runs in the browser: build it with `trunk build --release` in apps/deckcraft-web");
}
