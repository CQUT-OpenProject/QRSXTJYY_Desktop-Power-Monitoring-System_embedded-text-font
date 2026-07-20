use embedded_text_font::EtfFont;
use embedded_text_font_renderer::{LayoutConfig, WrapMode};
use example_shared::{CONSOLE_WIDTH, render_font_text_with_config};

const TEXT: &str = "Hello World ABCDEFGHIJKLMNOPQRSTUVWXYZ";

fn main() {
    let font = EtfFont::parse(include_bytes!("../../latin/latin.etf")).expect("latin.etf");

    println!("=== WrapMode::Character (max_width={CONSOLE_WIDTH}) ===");
    render_font_text_with_config(
        &font,
        TEXT,
        LayoutConfig::new()
            .with_max_width(CONSOLE_WIDTH as u32)
            .with_wrap_mode(WrapMode::Character),
    );

    println!("\n=== WrapMode::Word (max_width={CONSOLE_WIDTH}) ===");
    render_font_text_with_config(
        &font,
        TEXT,
        LayoutConfig::new()
            .with_max_width(CONSOLE_WIDTH as u32)
            .with_wrap_mode(WrapMode::Word),
    );

    println!("\n=== Word wrap + line_spacing=4 ===");
    render_font_text_with_config(
        &font,
        TEXT,
        LayoutConfig::new()
            .with_max_width(CONSOLE_WIDTH as u32)
            .with_wrap_mode(WrapMode::Word)
            .with_line_spacing(4),
    );

    println!("\n=== single_line (no wrap, ignores newlines) ===");
    render_font_text_with_config(
        &font,
        "LineOne\nLineTwo",
        LayoutConfig::new().with_single_line(true),
    );
}
