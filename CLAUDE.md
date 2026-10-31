# Claude Code Instructions - System & Architecture Rules

## Tech Stack Constraints
- **Frameworks:** Only use `nih-plug` and `vizia`. Do not import unapproved GUI or Audio crates.
- **Real-Time Constraint:** Zero memory allocations (`Vec`, `Box`, `String`, etc.) or locking primitives (`Mutex`, `RwLock`) are allowed in `Plugin::process()`. Use `std::sync::atomic` types or lock-free ring buffers for UI -> Audio communication.

## Build & Test Commands
- **Check code syntax:** `cargo check`
- **Build Development:** `cargo build`
- **Build & Bundle VST3:** `cargo bundle --release`
- Run static analysis (Linter): `cargo clippy`
- Run unit tests: `cargo test`
- Run standalone plugin (if configured): `cargo run`

## Coding Guidelines
- **Safety First:** Rely on Rust's compiler to ensure thread safety. If a borrow checker or concurrency error occurs, fix the architecture rather than using unsafe bypasses.
- **Step-by-Step implementation:** Never write full DSP algorithms or complex GUI widgets in a single prompt. Always stub the parameters and architecture first, then iterate on one voice model at a time.
- **Explanation Rule:** Explain the DSP mathematics or state-sharing logic in plain text BEFORE generating or refactoring code files.
