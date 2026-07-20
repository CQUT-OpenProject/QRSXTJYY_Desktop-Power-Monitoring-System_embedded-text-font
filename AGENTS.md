# Repository Guidelines

## Project Structure & Module Organization

The workspace is organized into three main directories:
- **`crates/`**: Core library crates, which must remain `#![no_std]` compliant:
  - [`embedded-text-font-core`](crates/embedded-text-font-core): Primitive types (`Point`), traits (`BitmapView`, `Font`, `ReadStorage`), and GBK decoders.
  - [`embedded-text-font-font`](crates/embedded-text-font-font): Built-in static fonts (e.g. `AsciiFont8x16`).
  - [`embedded-text-font`](crates/embedded-text-font): `.etf` parser, `ExternalEtfFont`, and `GlyphCache`.
  - [`embedded-text-font-renderer`](crates/embedded-text-font-renderer): Bounding box calculation, text layout, and line wrapping.
  - [`embedded-text-font-eg`](crates/embedded-text-font-eg): Adapter integrating the engine with the `embedded-graphics` 0.8 crate.
- **`tools/`**: Development and build utilities:
  - [`etfc`](tools/etfc): CLI to compile BDF/TTF/OTF fonts into `.etf` files.
- **`examples/`**: Terminal ASCII-art demos via [`examples/shared`](examples/shared):
  - ETF styles: `latin`, `chinese`, `japanese`, `variable_width`, `italic`
  - Built-in font: `builtin_ascii`
  - Integration paths: `spi_flash` (`ReadStorage` + cache), `eg` (`embedded-graphics`), `layout` (wrap modes), `gbk` (GBK decode)

## Build, Test, and Development Commands

This project uses the stable Rust toolchain (edition 2024).
- **Build Workspace**: `cargo build`
- **Run All Tests**: `cargo test`
- **Lint Codebase**: `cargo clippy --workspace --all-targets`
- **Check Formatting**: `cargo fmt --all -- --check`
- **Run an Example**: `cargo run --bin example-<name>` (e.g. `cargo run --bin example-latin`)
- **Compile a font**: `cargo run -p etfc -- compile --font Font.ttf --output out.etf --size 16`

## Coding Style & Naming Conventions

- **Formatting**: Adhere to standard `rustfmt` settings. Indent with 4 spaces.
- **Safety & Target Compatibility**: Library crates must keep the `#![no_std]` attribute. Allocation on the heap should be avoided or minimized.
- **Naming**: Use standard Rust conventions (`UpperCamelCase` for types/traits, `snake_case` for functions/variables/modules).

## Testing Guidelines

- **Unit Tests**: Place unit tests in a co-located `tests` submodule at the bottom of the corresponding source file.
- **Verification**: Run `cargo test` across the workspace before opening a pull request.

## Commit & Pull Request Guidelines

- **Commit Messages**: Follow the Conventional Commits format: `<type>(<scope>): <description>` (e.g., `feat(etf): add PackBits compression support`).
- **Pull Requests**: Ensure all tests pass, `cargo clippy` emits zero warnings, and code is formatted.
