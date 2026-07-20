#![no_std]

use embedded_text_font_core::{BitmapView, Font, Glyph, Point};

/// How text is broken when [`LayoutConfig::max_width`] is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WrapMode {
    /// Break as soon as the next glyph would exceed the line width.
    ///
    /// Suitable for CJK and other scripts where each character is a valid break.
    #[default]
    Character,
    /// Prefer breaking at whitespace; CJK characters may still break between glyphs.
    ///
    /// Oversized tokens that exceed `max_width` alone fall back to character wrapping.
    Word,
}

/// Layout configuration options for text layout and rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutConfig {
    /// Optional maximum width in pixels for line wrapping.
    pub max_width: Option<u32>,
    /// Extra spacing between lines in pixels (added to default line height).
    pub line_spacing: i32,
    /// If true, control characters like `\n` are ignored and layout stays on a single line.
    pub single_line: bool,
    /// Wrapping strategy used when `max_width` is set.
    pub wrap_mode: WrapMode,
}

impl LayoutConfig {
    /// Create a new layout configuration with default settings (no wrap, multiline enabled).
    pub const fn new() -> Self {
        Self {
            max_width: None,
            line_spacing: 0,
            single_line: false,
            wrap_mode: WrapMode::Character,
        }
    }

    /// Set a maximum width in pixels for wrapping.
    pub const fn with_max_width(mut self, max_width: u32) -> Self {
        self.max_width = Some(max_width);
        self
    }

    /// Set extra line spacing in pixels.
    pub const fn with_line_spacing(mut self, line_spacing: i32) -> Self {
        self.line_spacing = line_spacing;
        self
    }

    /// Set whether layout is restricted to a single line.
    pub const fn with_single_line(mut self, single_line: bool) -> Self {
        self.single_line = single_line;
        self
    }

    /// Set the wrapping strategy used with `max_width`.
    pub const fn with_wrap_mode(mut self, wrap_mode: WrapMode) -> Self {
        self.wrap_mode = wrap_mode;
        self
    }
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// An iterator yielding glyphs and their layout coordinates.
///
/// Supports multi-line layout via `\n` and automatic wrapping if configured.
pub struct TextLayout<'a, F: Font> {
    font: &'a F,
    text: &'a str,
    /// Byte index into `text`.
    index: usize,
    start_pos: Point,
    cursor: Point,
    config: LayoutConfig,
    line_height: i32,
    /// True after whitespace / CJK / line start so the next glyph begins a wrap token.
    after_break: bool,
}

impl<'a, F: Font> TextLayout<'a, F> {
    fn newline(&mut self) {
        self.cursor.x = self.start_pos.x;
        self.cursor.y += self.line_height;
    }

    fn glyph_advance(font: &F, ch: char) -> i32 {
        font.lookup(ch)
            .and_then(|id| font.glyph(id))
            .map(|g| g.advance_x as i32)
            .unwrap_or(0)
    }

    /// Scripts that may break between adjacent characters (CJK and related).
    fn is_break_anywhere(ch: char) -> bool {
        matches!(
            ch,
            '\u{1100}'..='\u{11FF}'
                | '\u{2E80}'..='\u{9FFF}'
                | '\u{A960}'..='\u{A97F}'
                | '\u{AC00}'..='\u{D7AF}'
                | '\u{F900}'..='\u{FAFF}'
                | '\u{FE30}'..='\u{FE4F}'
                | '\u{FF00}'..='\u{FFEF}'
                | '\u{20000}'..='\u{2FA1F}'
        )
    }

    /// Advance width of the next wrap token starting at `first`.
    ///
    /// - Whitespace / CJK: a single character
    /// - Otherwise: a run of non-whitespace, non-CJK characters (a Latin-style word)
    fn measure_token_width(font: &F, first: char, rest: &str) -> i32 {
        let mut width = Self::glyph_advance(font, first);
        if first.is_whitespace() || Self::is_break_anywhere(first) {
            return width;
        }
        for ch in rest.chars() {
            if ch.is_whitespace() || ch == '\n' || ch == '\r' || Self::is_break_anywhere(ch) {
                break;
            }
            width += Self::glyph_advance(font, ch);
        }
        width
    }
}

impl<'a, F: Font> Iterator for TextLayout<'a, F> {
    type Item = (char, Glyph<F::Bitmap>, Point);

    fn next(&mut self) -> Option<Self::Item> {
        while self.index < self.text.len() {
            let rest = &self.text[self.index..];
            let ch = rest.chars().next()?;
            let ch_len = ch.len_utf8();

            // Carriage return is ignored so \r\n parses as a single newline
            if ch == '\r' {
                self.index += ch_len;
                continue;
            }

            if ch == '\n' {
                if !self.config.single_line {
                    self.newline();
                }
                self.index += ch_len;
                continue;
            }

            let Some(id) = self.font.lookup(ch) else {
                self.index += ch_len;
                continue;
            };
            let Some(glyph) = self.font.glyph(id) else {
                self.index += ch_len;
                continue;
            };

            if let Some(max_w) = self.config.max_width {
                let max_x = self.start_pos.x + max_w as i32;
                let right_edge = self.cursor.x + glyph.bearing_x as i32 + glyph.width as i32;
                let on_line = self.cursor.x > self.start_pos.x;

                match self.config.wrap_mode {
                    WrapMode::Character => {
                        if on_line && right_edge > max_x {
                            self.newline();
                        }
                    }
                    WrapMode::Word => {
                        // Drop spaces that would sit alone at the start of a wrapped line.
                        if ch.is_whitespace() && !on_line {
                            self.index += ch_len;
                            self.after_break = true;
                            continue;
                        }

                        if !ch.is_whitespace() {
                            // Only look ahead at token boundaries. Mid-word glyphs of an
                            // oversized token must use character wrapping, not re-measure.
                            let at_token_start =
                                self.after_break || Self::is_break_anywhere(ch) || !on_line;
                            if at_token_start {
                                let after = &self.text[self.index + ch_len..];
                                let token_w = Self::measure_token_width(self.font, ch, after);
                                if on_line && self.cursor.x + token_w > max_x {
                                    self.newline();
                                }
                            }
                            // Oversized token / mid-word overflow: per-glyph wrap.
                            let right_edge =
                                self.cursor.x + glyph.bearing_x as i32 + glyph.width as i32;
                            if self.cursor.x > self.start_pos.x && right_edge > max_x {
                                self.newline();
                            }
                        }
                    }
                }
            }

            let top_left = Point::new(
                self.cursor.x + glyph.bearing_x as i32,
                self.cursor.y - glyph.bearing_y as i32,
            );
            self.cursor.x += glyph.advance_x as i32;
            self.index += ch_len;
            self.after_break = ch.is_whitespace() || Self::is_break_anywhere(ch);
            return Some((ch, glyph, top_left));
        }
        None
    }
}

/// Compute character layout for text starting at the given position (single-line only).
pub fn layout_text<'a, F: Font>(text: &'a str, start: Point, font: &'a F) -> TextLayout<'a, F> {
    let line_height = font.ascent() as i32 + font.descent() as i32 + font.line_gap() as i32;
    TextLayout {
        font,
        text,
        index: 0,
        start_pos: start,
        cursor: start,
        config: LayoutConfig {
            max_width: None,
            line_spacing: 0,
            single_line: true,
            wrap_mode: WrapMode::Character,
        },
        line_height,
        after_break: true,
    }
}

/// Compute character layout for text using advanced multi-line and wrapping settings.
pub fn layout_multiline_text<'a, F: Font>(
    text: &'a str,
    start: Point,
    font: &'a F,
    config: LayoutConfig,
) -> TextLayout<'a, F> {
    let line_height =
        font.ascent() as i32 + font.descent() as i32 + font.line_gap() as i32 + config.line_spacing;
    TextLayout {
        font,
        text,
        index: 0,
        start_pos: start,
        cursor: start,
        config,
        line_height,
        after_break: true,
    }
}

/// Draw multi-line wrapping text pixel-by-pixel using a closure.
pub fn draw_multiline_text<F, D, E>(
    text: &str,
    start: Point,
    font: &F,
    config: LayoutConfig,
    mut draw_pixel: D,
) -> Result<(), E>
where
    F: Font,
    D: FnMut(i32, i32, bool) -> Result<(), E>,
{
    let layout = layout_multiline_text(text, start, font, config);
    for (_, glyph, top_left) in layout {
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
                    let px = top_left.x + x as i32;
                    let py = top_left.y + y as i32;
                    draw_pixel(px, py, is_on)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    extern crate alloc;

    use super::*;
    use alloc::string::String;
    use alloc::vec::Vec;
    use embedded_text_font_font::AsciiFont8x16;

    #[test]
    fn test_multiline_newline() {
        let font = AsciiFont8x16;
        let config = LayoutConfig::new(); // no wrapping

        let text = "A\nB";
        let mut layout = layout_multiline_text(text, Point::new(10, 20), &font, config);

        // 'A' top-left: x = 10, y = 20 - 12 = 8
        let (ch1, _, pt1) = layout.next().unwrap();
        assert_eq!(ch1, 'A');
        assert_eq!(pt1, Point::new(10, 8));

        // 'B' should wrap to second line: x = 10, y = 8 + 16 = 24
        let (ch2, _, pt2) = layout.next().unwrap();
        assert_eq!(ch2, 'B');
        assert_eq!(pt2, Point::new(10, 24));

        assert!(layout.next().is_none());
    }

    #[test]
    fn test_multiline_wrapping() {
        let font = AsciiFont8x16;
        // Wrap at 16 pixels. Since 'A' and 'B' have advance_x = 8,
        // "AB" takes exactly 16 pixels.
        // "ABC" with wrap at 16 should wrap 'C' to the next line.
        let config = LayoutConfig::new().with_max_width(16);

        let text = "ABC";
        let mut layout = layout_multiline_text(text, Point::new(0, 16), &font, config);

        // 'A' top-left: x = 0, y = 16 - 12 = 4
        let (ch1, _, pt1) = layout.next().unwrap();
        assert_eq!(ch1, 'A');
        assert_eq!(pt1, Point::new(0, 4));

        // 'B' top-left: x = 8, y = 4
        let (ch2, _, pt2) = layout.next().unwrap();
        assert_eq!(ch2, 'B');
        assert_eq!(pt2, Point::new(8, 4));

        // 'C' should wrap: x = 0, y = 4 + 16 = 20
        let (ch3, _, pt3) = layout.next().unwrap();
        assert_eq!(ch3, 'C');
        assert_eq!(pt3, Point::new(0, 20));

        assert!(layout.next().is_none());
    }

    #[test]
    fn test_word_wrapping_prefers_spaces() {
        let font = AsciiFont8x16;
        // 8px advance → 9 chars fit in 72px. "Hello World" should break after the space.
        let config = LayoutConfig::new()
            .with_max_width(72)
            .with_wrap_mode(WrapMode::Word);

        let text = "Hello World";
        let mut layout = layout_multiline_text(text, Point::new(0, 16), &font, config);

        let mut first_line = String::new();
        let mut second_line = String::new();
        let mut first_y = None;
        for (ch, glyph, top_left) in layout.by_ref() {
            let baseline = top_left.y + glyph.bearing_y as i32;
            match first_y {
                None => {
                    first_y = Some(baseline);
                    first_line.push(ch);
                }
                Some(y) if baseline == y => first_line.push(ch),
                Some(_) => second_line.push(ch),
            }
        }

        assert_eq!(first_line, "Hello ");
        assert_eq!(second_line, "World");
    }

    #[test]
    fn test_word_wrapping_falls_back_for_long_token() {
        let font = AsciiFont8x16;
        // "ABCDEFGHI" = 72px exactly at 8px/char; "ABCDEFGHIJ" must character-break.
        let config = LayoutConfig::new()
            .with_max_width(72)
            .with_wrap_mode(WrapMode::Word);

        let text = "ABCDEFGHIJ";
        let chars: Vec<_> = layout_multiline_text(text, Point::new(0, 16), &font, config)
            .map(|(ch, glyph, top_left)| (ch, top_left.y + glyph.bearing_y as i32))
            .collect();

        assert_eq!(chars[0], ('A', 16));
        assert_eq!(chars[8], ('I', 16));
        assert_eq!(chars[9], ('J', 32));
    }
}
