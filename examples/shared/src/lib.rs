use core::convert::Infallible;

use embedded_graphics::{
    draw_target::DrawTarget,
    geometry::{OriginDimensions, Point, Size},
    pixelcolor::BinaryColor,
    Pixel,
};
use embedded_text_font_core::{Font, Point as CorePoint};
use embedded_text_font_renderer::{
    LayoutConfig, WrapMode, draw_multiline_text, layout_multiline_text,
};

/// A mock SPI Flash device holding the compiled ETF font bytes.
pub struct MockSpiFlash {
    data: &'static [u8],
}

/// Maximum pixel columns for example console previews.
///
/// Text is laid out with word wrapping at this width so Latin breaks on spaces
/// and CJK may still break between characters.
pub const CONSOLE_WIDTH: usize = 72;

/// In-memory display buffer sized to fit the rendered text.
///
/// Unlike `embedded_graphics::MockDisplay`, which is fixed at 64×64, this buffer
/// grows to the measured text dimensions so long strings are not clipped.
pub struct SizedDisplay {
    width: usize,
    height: usize,
    pixels: Vec<Option<BinaryColor>>,
}

impl SizedDisplay {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![None; width * height],
        }
    }

    pub fn get_pixel(&self, p: Point) -> Option<BinaryColor> {
        if p.x >= 0 && p.y >= 0 {
            let x = p.x as usize;
            let y = p.y as usize;
            if x < self.width && y < self.height {
                return self.pixels[y * self.width + x];
            }
        }
        None
    }
}

impl OriginDimensions for SizedDisplay {
    fn size(&self) -> Size {
        Size::new(self.width as u32, self.height as u32)
    }
}

impl DrawTarget for SizedDisplay {
    type Color = BinaryColor;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(coord, color) in pixels {
            if coord.x >= 0 && coord.y >= 0 {
                let x = coord.x as usize;
                let y = coord.y as usize;
                if x < self.width && y < self.height {
                    self.pixels[y * self.width + x] = Some(color);
                }
            }
        }
        Ok(())
    }
}

impl MockSpiFlash {
    pub const fn new(data: &'static [u8]) -> Self {
        Self { data }
    }
}

/// Render text with the given layout config and print as ASCII art.
pub fn render_font_text_with_config<F: Font>(font: &F, text: &str, config: LayoutConfig) {
    let baseline0 = font.ascent() as i32;
    let start = CorePoint::new(0, baseline0);

    let mut max_x = 0i32;
    let mut max_bottom = 0i32;
    let mut last_baseline = baseline0;

    for (_, glyph, top_left) in layout_multiline_text(text, start, font, config) {
        max_x = max_x.max(top_left.x + glyph.width as i32);
        max_bottom = max_bottom.max(top_left.y + glyph.height as i32);
        last_baseline = last_baseline.max(top_left.y + glyph.bearing_y as i32);
    }

    let width = max_x.max(0) as usize;
    let height = last_baseline
        .saturating_add(font.descent() as i32)
        .max(max_bottom)
        .max(0) as usize;

    let mut display = SizedDisplay::new(width, height);
    draw_multiline_text(text, start, font, config, |x, y, is_on| {
        if is_on {
            display.draw_iter(core::iter::once(Pixel(
                Point::new(x, y),
                BinaryColor::On,
            )))?;
        }
        Ok::<(), Infallible>(())
    })
    .unwrap();

    print_display(&display, width as i32, height as i32);
}

/// Render text with word wrapping at [`CONSOLE_WIDTH`] and print as ASCII art.
pub fn render_font_text<F: Font>(font: &F, text: &str) {
    let config = LayoutConfig::new()
        .with_max_width(CONSOLE_WIDTH as u32)
        .with_wrap_mode(WrapMode::Word);
    render_font_text_with_config(font, text, config);
}

/// Render a complete text string with an ETF font and print it as ASCII art.
pub fn render_etf_text(font_bytes: &[u8], text: &str) {
    let font = embedded_text_font::EtfFont::parse(font_bytes).expect("Failed to parse ETF font.");
    render_font_text(&font, text);
}

/// Print a display buffer as ASCII art to stdout (one full pixel row per line).
pub fn print_display(display: &SizedDisplay, width: i32, height: i32) {
    let width = width.max(0) as usize;
    let height = height.max(0) as usize;
    for y in 0..height {
        let mut row = String::with_capacity(width);
        for x in 0..width {
            let pixel = display.get_pixel(Point::new(x as i32, y as i32));
            if pixel == Some(BinaryColor::On) {
                row.push('#');
            } else {
                row.push(' ');
            }
        }
        println!("{row}");
    }
}

impl embedded_text_font_core::ReadStorage for MockSpiFlash {
    type Error = core::convert::Infallible;

    fn read(&self, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
        let start = offset as usize;
        let end = start + buf.len();
        if start < self.data.len() {
            let actual_end = end.min(self.data.len());
            let read_len = actual_end - start;
            buf[..read_len].copy_from_slice(&self.data[start..actual_end]);
            if read_len < buf.len() {
                buf[read_len..].fill(0);
            }
        } else {
            buf.fill(0);
        }
        Ok(())
    }
}
