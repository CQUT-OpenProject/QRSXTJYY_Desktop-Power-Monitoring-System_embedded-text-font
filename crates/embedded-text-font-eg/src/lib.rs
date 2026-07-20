#![no_std]

use embedded_graphics::{
    Pixel,
    draw_target::DrawTarget,
    geometry::{Point as EgPoint, Size as EgSize},
    pixelcolor::PixelColor,
    primitives::Rectangle,
    text::{
        Baseline,
        renderer::{CharacterStyle, TextMetrics, TextRenderer},
    },
};

use embedded_text_font_core::{BitmapView, Font, Point as CorePoint};
use embedded_text_font_renderer::layout_text;

/// Text style containing colors for drawing text using `embedded-text-font`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedEtfStyle<C: PixelColor> {
    pub text_color: Option<C>,
    pub background_color: Option<C>,
}

impl<C: PixelColor> EmbeddedEtfStyle<C> {
    pub const fn new(text_color: Option<C>, background_color: Option<C>) -> Self {
        Self {
            text_color,
            background_color,
        }
    }
}

impl<C: PixelColor> CharacterStyle for EmbeddedEtfStyle<C> {
    type Color = C;

    fn set_text_color(&mut self, text_color: Option<Self::Color>) {
        self.text_color = text_color;
    }

    fn set_background_color(&mut self, background_color: Option<Self::Color>) {
        self.background_color = background_color;
    }
}

/// A text renderer adapter that wraps a `Font` implementation and an `EmbeddedEtfStyle`.
///
/// This implements `embedded_graphics::text::renderer::TextRenderer` so it can be passed
/// directly into the standard `embedded_graphics::text::Text` widget.
#[derive(Debug)]
pub struct EmbeddedEtfRenderer<'a, F: Font, C: PixelColor> {
    pub font: &'a F,
    pub style: EmbeddedEtfStyle<C>,
}

impl<'a, F: Font, C: PixelColor> EmbeddedEtfRenderer<'a, F, C> {
    fn baseline_y(&self, position: EgPoint, baseline: Baseline) -> i32 {
        let ascent = self.font.ascent() as i32;
        let descent = self.font.descent() as i32;
        match baseline {
            Baseline::Top => position.y + ascent,
            Baseline::Bottom => position.y - descent,
            Baseline::Middle => position.y + (ascent - descent) / 2,
            Baseline::Alphabetic => position.y,
        }
    }

    /// Create a new renderer with text color and transparent background.
    pub const fn new(font: &'a F, text_color: C) -> Self {
        Self {
            font,
            style: EmbeddedEtfStyle {
                text_color: Some(text_color),
                background_color: None,
            },
        }
    }

    /// Create a new renderer with text color and background color.
    pub const fn new_with_bg(font: &'a F, text_color: C, background_color: C) -> Self {
        Self {
            font,
            style: EmbeddedEtfStyle {
                text_color: Some(text_color),
                background_color: Some(background_color),
            },
        }
    }
}

// Manually implement Clone and Copy to avoid requiring F to implement Clone/Copy
impl<'a, F: Font, C: PixelColor> Clone for EmbeddedEtfRenderer<'a, F, C> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, F: Font, C: PixelColor> Copy for EmbeddedEtfRenderer<'a, F, C> {}

impl<'a, F: Font, C: PixelColor> CharacterStyle for EmbeddedEtfRenderer<'a, F, C> {
    type Color = C;

    fn set_text_color(&mut self, text_color: Option<Self::Color>) {
        self.style.text_color = text_color;
    }

    fn set_background_color(&mut self, background_color: Option<Self::Color>) {
        self.style.background_color = background_color;
    }
}

impl<'a, F: Font, C: PixelColor> TextRenderer for EmbeddedEtfRenderer<'a, F, C> {
    type Color = C;

    fn draw_string<D>(
        &self,
        text: &str,
        position: EgPoint,
        baseline: Baseline,
        target: &mut D,
    ) -> Result<EgPoint, D::Error>
    where
        D: DrawTarget<Color = Self::Color>,
    {
        let ascent = self.font.ascent() as i32;
        let descent = self.font.descent() as i32;
        let baseline_y = self.baseline_y(position, baseline);

        let layout = layout_text(text, CorePoint::new(position.x, baseline_y), self.font);
        for (_, glyph, top_left) in layout {
            // Draw background if set
            if let Some(bg_color) = self.style.background_color {
                let glyph_bg = Rectangle::new(
                    EgPoint::new(top_left.x, baseline_y - ascent),
                    EgSize::new(glyph.width as u32, (ascent + descent) as u32),
                );
                target.fill_solid(&glyph_bg, bg_color)?;
            }

            // Draw foreground pixels
            for y in 0..glyph.height {
                if let Some(row_bytes) = glyph.bitmap.row(y) {
                    let row_bytes = row_bytes.as_slice();
                    for x in 0..glyph.width {
                        let byte_idx = x as usize / 8;
                        let bit_idx = 7 - (x % 8);
                        let is_on = if byte_idx < row_bytes.len() {
                            (row_bytes[byte_idx] & (1 << bit_idx)) != 0
                        } else {
                            false
                        };

                        if is_on && let Some(fg_color) = self.style.text_color {
                            let px = top_left.x + x as i32;
                            let py = top_left.y + y as i32;
                            target.draw_iter(core::iter::once(Pixel(
                                EgPoint::new(px, py),
                                fg_color,
                            )))?;
                        }
                    }
                }
            }
        }

        // Calculate next x position
        let mut end_x = position.x;
        let next_layout = layout_text(text, CorePoint::new(position.x, baseline_y), self.font);
        for (_, glyph, _) in next_layout {
            end_x += glyph.advance_x as i32;
        }

        Ok(EgPoint::new(end_x, position.y))
    }

    fn draw_whitespace<D>(
        &self,
        width: u32,
        position: EgPoint,
        baseline: Baseline,
        target: &mut D,
    ) -> Result<EgPoint, D::Error>
    where
        D: DrawTarget<Color = Self::Color>,
    {
        let ascent = self.font.ascent() as i32;
        let descent = self.font.descent() as i32;
        let line_height = ascent + descent;
        let baseline_y = self.baseline_y(position, baseline);

        if let Some(bg_color) = self.style.background_color {
            let top_left = EgPoint::new(position.x, baseline_y - ascent);
            let size = EgSize::new(width, line_height as u32);
            target.fill_solid(&Rectangle::new(top_left, size), bg_color)?;
        }

        Ok(EgPoint::new(position.x + width as i32, position.y))
    }

    fn measure_string(&self, text: &str, position: EgPoint, baseline: Baseline) -> TextMetrics {
        let ascent = self.font.ascent() as i32;
        let descent = self.font.descent() as i32;
        let baseline_y = self.baseline_y(position, baseline);

        let mut end_x = position.x;
        let layout = layout_text(text, CorePoint::new(position.x, baseline_y), self.font);
        for (_, glyph, _) in layout {
            end_x += glyph.advance_x as i32;
        }

        let width = (end_x - position.x) as u32;
        let top_left_y = baseline_y - ascent;
        let height = (ascent + descent) as u32;

        TextMetrics {
            bounding_box: Rectangle::new(
                EgPoint::new(position.x, top_left_y),
                EgSize::new(width, height),
            ),
            next_position: EgPoint::new(end_x, position.y),
        }
    }

    fn line_height(&self) -> u32 {
        (self.font.ascent() + self.font.descent() + self.font.line_gap()) as u32
    }
}
