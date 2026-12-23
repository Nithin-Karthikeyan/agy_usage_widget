//! Entry point for `agy-usage-d` (the Antigravity usage background daemon).
//!
//! WHY declare `mod domain;` and `mod providers;` explicitly?
//! Unlike Python (which discovers `.py` files on import), Rust requires you
//! to declare the module tree from the crate root (`main.rs`).

mod domain;
mod providers;

fn main() {
    println!("agy-usage-d Phase 1 skeleton ready — run `cargo test` once TODOs are filled!");
}
