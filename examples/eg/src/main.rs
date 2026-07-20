use embedded_graphics::{
    pixelcolor::BinaryColor,
    prelude::*,
    text::{Baseline, Text, renderer::TextRenderer},
};
use embedded_text_font_eg::EmbeddedEtfRenderer;
use embedded_text_font_font::AsciiFont8x16;
use example_shared::{SizedDisplay, print_display};

fn main() {
    let font = AsciiFont8x16;
    let style = EmbeddedEtfRenderer::new(&font, BinaryColor::On);
    let text = "Hello, embedded-graphics!";
    let position = Point::new(0, 0);

    let metrics = style.measure_string(text, position, Baseline::Top);
    let width = metrics.bounding_box.size.width.max(1) as usize;
    let height = metrics.bounding_box.size.height.max(1) as usize;

    let mut display = SizedDisplay::new(width, height);
    Text::with_baseline(text, position, style, Baseline::Top)
        .draw(&mut display)
        .unwrap();

    print_display(&display, width as i32, height as i32);
}
