#![no_std]

pub mod gb2312_table;

/// A zero-allocation, lightweight GB2312/GBK-to-Unicode decoder iterator.
///
/// Decodes a GB2312 (EUC-CN) or GBK-encoded byte slice into Unicode `char`
/// values on the fly. Supports:
///
/// - ASCII (0x00 – 0x7F)
/// - GB2312 double-byte range (lead 0xA1–0xFE, trail 0xA1–0xFE)
///
/// Full GBK extends beyond GB2312 with additional lead/trail byte ranges
/// that require larger mapping tables. Those extended ranges (lead 0x81–0xA0
/// and 0xAA–0xAF, trail 0x40–0x7E and 0x80–0xA0) are **not** currently
/// mapped and will produce `U+FFFD` (replacement character).
#[derive(Debug, Clone)]
pub struct GbkDecoder<'a> {
    bytes: &'a [u8],
    index: usize,
}

impl<'a> GbkDecoder<'a> {
    /// Create a new GBK decoder over the given bytes.
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, index: 0 }
    }
}

impl<'a> Iterator for GbkDecoder<'a> {
    type Item = char;

    fn next(&mut self) -> Option<Self::Item> {
        if self.index >= self.bytes.len() {
            return None;
        }

        let b1 = self.bytes[self.index];
        self.index += 1;

        // 1. ASCII character (0x00 - 0x7F)
        if b1 <= 0x7F {
            return Some(b1 as char);
        }

        // 2. Double-byte GB2312 / GBK character
        if self.index < self.bytes.len() {
            let b2 = self.bytes[self.index];
            self.index += 1;

            // GB2312 (EUC-CN) range: Lead 0xA1–0xFE, Trail 0xA1–0xFE
            if (0xA1..=0xFE).contains(&b1) && (0xA1..=0xFE).contains(&b2) {
                let zone = b1 - 0xA0;
                let cell = b2 - 0xA0;
                let idx = (zone as usize - 1) * 94 + (cell as usize - 1);
                if idx < gb2312_table::GB2312_TO_UNICODE.len() {
                    let u = gb2312_table::GB2312_TO_UNICODE[idx];
                    if u != 0
                        && let Some(c) = core::char::from_u32(u as u32)
                    {
                        return Some(c);
                    }
                }
            }

            // Unmapped GBK extension or undefined code point
            Some('\u{FFFD}')
        } else {
            // Malformed trailing byte
            Some('\u{FFFD}')
        }
    }
}

/// A 2D point representing screen or layout coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// A unique identifier for a glyph in a font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GlyphId(pub u32);

/// A decoded bitmap row.
///
/// Raw bitmaps can borrow their storage. Decoded rows own their temporary
/// storage so a later call to `row` cannot invalidate an earlier result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitmapRow<'a> {
    Borrowed(&'a [u8]),
    Owned { data: [u8; 64], len: usize },
}

impl<'a> BitmapRow<'a> {
    /// View the row bytes, excluding unused capacity in an owned row.
    pub fn as_slice(&self) -> &[u8] {
        match self {
            Self::Borrowed(data) => data,
            Self::Owned { data, len } => &data[..*len],
        }
    }
}

/// Abstract view of a glyph's bitmap data.
pub trait BitmapView {
    /// Width of the bitmap in pixels.
    fn width(&self) -> u16;

    /// Height of the bitmap in pixels.
    fn height(&self) -> u16;

    /// Retrieve the byte slice representing a single row `y` of the bitmap.
    /// Each row is expected to be padded to byte boundaries (byte-aligned).
    fn row(&self, y: u16) -> Option<BitmapRow<'_>>;

    /// Convenient helper to get a single pixel's state.
    /// For high performance, iterate over row bytes directly.
    fn pixel(&self, x: u16, y: u16) -> bool {
        if x >= self.width() || y >= self.height() {
            return false;
        }
        if let Some(row) = self.row(y) {
            let row_bytes = row.as_slice();
            let byte_idx = x as usize / 8;
            let bit_idx = 7 - (x % 8);
            if byte_idx < row_bytes.len() {
                (row_bytes[byte_idx] & (1 << bit_idx)) != 0
            } else {
                false
            }
        } else {
            false
        }
    }
}

/// A default implementation of `BitmapView` for contiguous, row-aligned byte slices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowAlignedBitmap<'a> {
    pub width: u16,
    pub height: u16,
    pub data: &'a [u8],
}

impl<'a> RowAlignedBitmap<'a> {
    pub const fn new(width: u16, height: u16, data: &'a [u8]) -> Self {
        Self {
            width,
            height,
            data,
        }
    }
}

impl<'a> BitmapView for RowAlignedBitmap<'a> {
    fn width(&self) -> u16 {
        self.width
    }

    fn height(&self) -> u16 {
        self.height
    }

    fn row(&self, y: u16) -> Option<BitmapRow<'_>> {
        if y >= self.height {
            return None;
        }
        let row_bytes = (self.width as usize).div_ceil(8);
        let start = y as usize * row_bytes;
        let end = start + row_bytes;
        if end <= self.data.len() {
            Some(BitmapRow::Borrowed(&self.data[start..end]))
        } else {
            None
        }
    }
}

/// A bitmap view for RLE PackBits compressed monochrome glyphs.
///
/// Supports glyphs up to 512 pixels wide (64-byte row buffer).
#[derive(Debug, Clone)]
pub struct RleBitmap<'a> {
    pub width: u16,
    pub height: u16,
    pub data: &'a [u8],
}

impl<'a> RleBitmap<'a> {
    pub const fn new(width: u16, height: u16, data: &'a [u8]) -> Self {
        Self {
            width,
            height,
            data,
        }
    }
}

impl<'a> BitmapView for RleBitmap<'a> {
    fn width(&self) -> u16 {
        self.width
    }

    fn height(&self) -> u16 {
        self.height
    }

    fn row(&self, y: u16) -> Option<BitmapRow<'_>> {
        if y >= self.height {
            return None;
        }
        let row_bytes = (self.width as usize).div_ceil(8);
        if row_bytes > 64 {
            return None; // Exceeds stack buffer size (max 512px wide)
        }

        let mut buf = [0; 64];
        decompress_packbits_row(self.data, y as usize * row_bytes, row_bytes, &mut buf);
        Some(BitmapRow::Owned {
            data: buf,
            len: row_bytes,
        })
    }
}

/// Helper function to decompress a specific range of PackBits RLE bytes.
pub fn decompress_packbits_row(data: &[u8], skip_bytes: usize, read_bytes: usize, out: &mut [u8]) {
    let read_bytes = read_bytes.min(out.len());
    let mut src_idx = 0;
    let mut decompressed_count = 0;
    let mut out_idx = 0;

    while src_idx < data.len() && out_idx < read_bytes {
        let cmd = data[src_idx];
        src_idx += 1;

        if cmd == 128 {
            continue; // No-op
        }

        if cmd < 128 {
            let run_len = cmd as usize + 1;
            for _ in 0..run_len {
                if src_idx < data.len() {
                    let b = data[src_idx];
                    src_idx += 1;
                    if decompressed_count >= skip_bytes && out_idx < read_bytes {
                        out[out_idx] = b;
                        out_idx += 1;
                    }
                    decompressed_count += 1;
                }
            }
        } else {
            let run_len = 257 - cmd as usize;
            if src_idx < data.len() {
                let b = data[src_idx];
                src_idx += 1;
                for _ in 0..run_len {
                    if decompressed_count >= skip_bytes && out_idx < read_bytes {
                        out[out_idx] = b;
                        out_idx += 1;
                    }
                    decompressed_count += 1;
                }
            }
        }
    }

    if out_idx < read_bytes {
        out[out_idx..read_bytes].fill(0);
    }
}

/// A combined bitmap view supporting both raw and RLE-compressed ETF font formats.
#[derive(Debug, Clone)]
pub enum EtfBitmap<'a> {
    Raw(RowAlignedBitmap<'a>),
    Rle(RleBitmap<'a>),
}

impl<'a> BitmapView for EtfBitmap<'a> {
    fn width(&self) -> u16 {
        match self {
            Self::Raw(b) => b.width(),
            Self::Rle(b) => b.width(),
        }
    }

    fn height(&self) -> u16 {
        match self {
            Self::Raw(b) => b.height(),
            Self::Rle(b) => b.height(),
        }
    }

    fn row(&self, y: u16) -> Option<BitmapRow<'_>> {
        match self {
            Self::Raw(b) => b.row(y),
            Self::Rle(b) => b.row(y),
        }
    }
}

/// A glyph representing metrics and a bitmap source.
#[derive(Debug, PartialEq, Eq)]
pub struct Glyph<B> {
    pub width: u16,
    pub height: u16,
    pub bearing_x: i16,
    pub bearing_y: i16,
    pub advance_x: i16,
    pub bitmap: B,
}

impl<B: Clone> Clone for Glyph<B> {
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            bearing_x: self.bearing_x,
            bearing_y: self.bearing_y,
            advance_x: self.advance_x,
            bitmap: self.bitmap.clone(),
        }
    }
}

impl<B: Copy> Copy for Glyph<B> {}

/// Map characters to glyph IDs and query general typographical metrics.
pub trait FontMap {
    /// Map a Unicode character to a `GlyphId`.
    fn lookup(&self, ch: char) -> Option<GlyphId>;

    /// Distance from the baseline to the top of the font bounding box.
    fn ascent(&self) -> u16 {
        16
    }

    /// Distance from the baseline to the bottom of the font bounding box.
    fn descent(&self) -> u16 {
        0
    }

    /// Recommended spacing between consecutive lines of text.
    fn line_gap(&self) -> u16 {
        0
    }
}

/// Retrieve glyph objects using glyph IDs.
pub trait GlyphProvider {
    type Bitmap: BitmapView;

    /// Retrieve a `Glyph` by its `GlyphId`.
    fn glyph(&self, id: GlyphId) -> Option<Glyph<Self::Bitmap>>;
}

/// A marker trait combining FontMap and GlyphProvider.
pub trait Font: FontMap + GlyphProvider {}

impl<T> Font for T
where
    T: FontMap,
    T: GlyphProvider,
{
}

/// A simple block-read abstraction for external storage devices like SPI Flash or EEPROM.
pub trait ReadStorage {
    type Error;

    /// Read data from the device at `offset` into `buf`.
    fn read(&self, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error>;
}

/// In-memory slice backing for `ReadStorage` (useful for testing and simulators).
impl ReadStorage for &[u8] {
    type Error = core::convert::Infallible;

    fn read(&self, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
        let start = offset as usize;
        let end = start + buf.len();
        if start < self.len() {
            let actual_end = end.min(self.len());
            let read_len = actual_end - start;
            buf[..read_len].copy_from_slice(&self[start..actual_end]);
            if read_len < buf.len() {
                buf[read_len..].fill(0);
            }
        } else {
            buf.fill(0);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_row_aligned_bitmap() {
        // 10x4 bitmap, 2 bytes per row.
        // Row 0: 0xAA, 0x80 (10101010 10000000)
        // Row 1: 0x55, 0x40 (01010101 01000000)
        let data = [0xAA, 0x80, 0x55, 0x40, 0x00, 0x00, 0xFF, 0xC0];
        let bitmap = RowAlignedBitmap::new(10, 4, &data);

        assert_eq!(bitmap.width(), 10);
        assert_eq!(bitmap.height(), 4);

        assert_eq!(bitmap.row(0).unwrap().as_slice(), &[0xAA, 0x80]);
        assert_eq!(bitmap.row(3).unwrap().as_slice(), &[0xFF, 0xC0]);
        assert_eq!(bitmap.row(4), None);

        // Test pixel extraction
        assert!(bitmap.pixel(0, 0)); // 1
        assert!(!bitmap.pixel(1, 0)); // 0
        assert!(bitmap.pixel(8, 0)); // 1 (second byte first bit)
        assert!(!bitmap.pixel(9, 0)); // 0
    }

    #[test]
    fn test_glyph_clone_copy() {
        let data = [0xFF];
        let bitmap = RowAlignedBitmap::new(8, 1, &data);
        let glyph = Glyph {
            width: 8,
            height: 1,
            bearing_x: 0,
            bearing_y: 0,
            advance_x: 8,
            bitmap,
        };

        #[allow(clippy::clone_on_copy)]
        let cloned = glyph.clone();
        assert_eq!(cloned.width, 8);
        assert_eq!(cloned.bitmap.data, &data);

        let copied = glyph;
        assert_eq!(copied.advance_x, 8);
    }

    #[test]
    fn test_gbk_decoder() {
        let gbk_bytes = [0xCE, 0xC2, 0xB6, 0xC8, 0x32, 0x35, 0x43];
        let mut iter = GbkDecoder::new(&gbk_bytes);
        assert_eq!(iter.next(), Some('温'));
        assert_eq!(iter.next(), Some('度'));
        assert_eq!(iter.next(), Some('2'));
        assert_eq!(iter.next(), Some('5'));
        assert_eq!(iter.next(), Some('C'));
        assert_eq!(iter.next(), None);
    }

    #[test]
    fn rle_rows_are_independent_values() {
        // One literal PackBits run containing two decoded rows.
        let bitmap = RleBitmap::new(8, 2, &[1, 0xAA, 0x55]);
        let row0 = bitmap.row(0).unwrap();
        let row1 = bitmap.row(1).unwrap();

        assert_eq!(row0.as_slice(), &[0xAA]);
        assert_eq!(row1.as_slice(), &[0x55]);
    }

    #[test]
    fn packbits_decompression_clamps_to_output_buffer() {
        let mut out = [0; 1];
        decompress_packbits_row(&[1, 0xAA, 0x55], 0, 2, &mut out);
        assert_eq!(out, [0xAA]);
    }
}
