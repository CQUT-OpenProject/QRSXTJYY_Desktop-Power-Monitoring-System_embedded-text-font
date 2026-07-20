#![no_std]

use core::convert::TryInto;
use embedded_text_font_core::{
    BitmapRow, BitmapView, EtfBitmap, FontMap, Glyph, GlyphId, GlyphProvider, ReadStorage,
    RleBitmap, RowAlignedBitmap,
};

/// An ETF (Embedded Text Font) parser and implementation of the `Font` trait.
///
/// This parser is designed for `no_std` systems and performs strict bounds checks
/// on all offsets and counts to prevent out-of-bounds panics, supporting fuzz testing.
#[derive(Debug, Clone, Copy)]
pub struct EtfFont<'a> {
    data: &'a [u8],
    num_glyphs: u32,
    ascent: u16,
    descent: u16,
    line_gap: u16,
    fallback_glyph_id: GlyphId,
    index_table_offset: usize,
    glyph_table_offset: usize,
    bitmap_table_offset: usize,
}

impl<'a> EtfFont<'a> {
    /// Parse an ETF font from a byte slice.
    ///
    /// Returns `Some(EtfFont)` if the magic matches and all internal offsets and lengths
    /// are validated to fit safely within the slice. Returns `None` otherwise.
    pub fn parse(data: &'a [u8]) -> Option<Self> {
        // Minimum validated header is 38 bytes (V1 header with all fields below).
        if data.len() < 38 {
            return None;
        }

        // 1. Validate magic bytes
        if &data[0..4] != b"ETF\x00" {
            return None;
        }

        // 2. Read header fields safely
        let version = u16::from_le_bytes(data[4..6].try_into().unwrap());
        if version != 1 {
            return None; // Phase 1 only supports Version 1
        }

        let header_size = u16::from_le_bytes(data[6..8].try_into().unwrap()) as usize;
        if header_size < 38 || header_size > data.len() {
            return None;
        }

        let _flags = u16::from_le_bytes(data[8..10].try_into().unwrap());
        // flags: currently unused; reserved for future format extensions
        let num_glyphs = u32::from_le_bytes(data[10..14].try_into().unwrap());
        let ascent = u16::from_le_bytes(data[14..16].try_into().unwrap());
        let descent = u16::from_le_bytes(data[16..18].try_into().unwrap());
        let line_gap = u16::from_le_bytes(data[18..20].try_into().unwrap());
        // skipped reserved: data[20..22]
        let fallback_glyph_id = GlyphId(u32::from_le_bytes(data[22..26].try_into().unwrap()));
        let index_table_offset = u32::from_le_bytes(data[26..30].try_into().unwrap()) as usize;
        let glyph_table_offset = u32::from_le_bytes(data[30..34].try_into().unwrap()) as usize;
        let bitmap_table_offset = u32::from_le_bytes(data[34..38].try_into().unwrap()) as usize;

        // 3. Validate offsets and tables bounds
        let index_table_size = (num_glyphs as usize).checked_mul(8)?; // Each entry is (u32, u32)
        let glyph_table_size = (num_glyphs as usize).checked_mul(20)?; // Each entry is 20 bytes

        // Check if index table fits
        let index_end = index_table_offset.checked_add(index_table_size)?;
        if index_end > data.len() {
            return None;
        }

        // Check if glyph table fits
        let glyph_end = glyph_table_offset.checked_add(glyph_table_size)?;
        if glyph_end > data.len() {
            return None;
        }

        // Check if bitmap table start is within bounds
        if bitmap_table_offset > data.len() {
            return None;
        }

        Some(Self {
            data,
            num_glyphs,
            ascent,
            descent,
            line_gap,
            fallback_glyph_id,
            index_table_offset,
            glyph_table_offset,
            bitmap_table_offset,
        })
    }

    /// Ascent of the font (distance above the baseline).
    pub fn ascent(&self) -> u16 {
        self.ascent
    }

    /// Descent of the font (distance below the baseline).
    pub fn descent(&self) -> u16 {
        self.descent
    }

    /// Line gap (recommended spacing between lines).
    pub fn line_gap(&self) -> u16 {
        self.line_gap
    }

    /// Total number of glyphs in the font.
    pub fn num_glyphs(&self) -> u32 {
        self.num_glyphs
    }
}

impl<'a> FontMap for EtfFont<'a> {
    fn lookup(&self, ch: char) -> Option<GlyphId> {
        let code_point = ch as u32;
        let mut low = 0usize;
        let mut high = self.num_glyphs as usize;

        while low < high {
            let mid = low + (high - low) / 2;
            let offset = self.index_table_offset.checked_add(mid.checked_mul(8)?)?;
            if offset + 8 > self.data.len() {
                return None;
            }

            let entry_cp = u32::from_le_bytes(self.data[offset..offset + 4].try_into().unwrap());
            if entry_cp == code_point {
                let glyph_index =
                    u32::from_le_bytes(self.data[offset + 4..offset + 8].try_into().unwrap());
                return Some(GlyphId(glyph_index));
            } else if entry_cp < code_point {
                low = mid + 1;
            } else {
                high = mid;
            }
        }

        // Fallback if configured and valid
        if self.fallback_glyph_id.0 != u32::MAX && self.fallback_glyph_id.0 < self.num_glyphs {
            Some(self.fallback_glyph_id)
        } else {
            None
        }
    }

    fn ascent(&self) -> u16 {
        self.ascent
    }

    fn descent(&self) -> u16 {
        self.descent
    }

    fn line_gap(&self) -> u16 {
        self.line_gap
    }
}

impl<'a> GlyphProvider for EtfFont<'a> {
    type Bitmap = EtfBitmap<'a>;

    fn glyph(&self, id: GlyphId) -> Option<Glyph<Self::Bitmap>> {
        let idx = id.0 as usize;
        if idx >= self.num_glyphs as usize {
            return None;
        }

        let entry_offset = self.glyph_table_offset.checked_add(idx.checked_mul(20)?)?;
        if entry_offset + 20 > self.data.len() {
            return None;
        }

        let width = u16::from_le_bytes(
            self.data[entry_offset..entry_offset + 2]
                .try_into()
                .unwrap(),
        );
        let height = u16::from_le_bytes(
            self.data[entry_offset + 2..entry_offset + 4]
                .try_into()
                .unwrap(),
        );
        let bearing_x = i16::from_le_bytes(
            self.data[entry_offset + 4..entry_offset + 6]
                .try_into()
                .unwrap(),
        );
        let bearing_y = i16::from_le_bytes(
            self.data[entry_offset + 6..entry_offset + 8]
                .try_into()
                .unwrap(),
        );
        let advance_x = i16::from_le_bytes(
            self.data[entry_offset + 8..entry_offset + 10]
                .try_into()
                .unwrap(),
        );
        let bitmap_format = u16::from_le_bytes(
            self.data[entry_offset + 10..entry_offset + 12]
                .try_into()
                .unwrap(),
        );
        let bitmap_offset = u32::from_le_bytes(
            self.data[entry_offset + 12..entry_offset + 16]
                .try_into()
                .unwrap(),
        ) as usize;
        let bitmap_len = u32::from_le_bytes(
            self.data[entry_offset + 16..entry_offset + 20]
                .try_into()
                .unwrap(),
        ) as usize;

        if bitmap_format != 0 && bitmap_format != 1 {
            return None;
        }

        let bitmap_start = self.bitmap_table_offset.checked_add(bitmap_offset)?;
        let bitmap_end = bitmap_start.checked_add(bitmap_len)?;
        if bitmap_end > self.data.len() {
            return None;
        }

        let bitmap_data = &self.data[bitmap_start..bitmap_end];
        let bitmap = match bitmap_format {
            0 => EtfBitmap::Raw(RowAlignedBitmap::new(width, height, bitmap_data)),
            1 => EtfBitmap::Rle(RleBitmap::new(width, height, bitmap_data)),
            _ => return None,
        };

        Some(Glyph {
            width,
            height,
            bearing_x,
            bearing_y,
            advance_x,
            bitmap,
        })
    }
}

/// An external ETF font reader that pulls metadata and glyphs directly from any `ReadStorage` device.
pub struct ExternalEtfFont<'a, S: ReadStorage> {
    storage: &'a S,
    num_glyphs: u32,
    ascent: u16,
    descent: u16,
    line_gap: u16,
    fallback_glyph_id: GlyphId,
    index_table_offset: u32,
    glyph_table_offset: u32,
    bitmap_table_offset: u32,
}

impl<'a, S: ReadStorage> ExternalEtfFont<'a, S> {
    /// Initialize and parse the ETF header from the given storage device.
    pub fn new(storage: &'a S) -> Option<Self> {
        let mut header = [0u8; 38];
        if storage.read(0, &mut header).is_err() {
            return None;
        }

        if &header[0..4] != b"ETF\x00" {
            return None;
        }

        let version = u16::from_le_bytes(header[4..6].try_into().unwrap());
        if version != 1 {
            return None;
        }

        let num_glyphs = u32::from_le_bytes(header[10..14].try_into().unwrap());
        let ascent = u16::from_le_bytes(header[14..16].try_into().unwrap());
        let descent = u16::from_le_bytes(header[16..18].try_into().unwrap());
        let line_gap = u16::from_le_bytes(header[18..20].try_into().unwrap());
        let fallback_glyph_id = GlyphId(u32::from_le_bytes(header[22..26].try_into().unwrap()));
        let index_table_offset = u32::from_le_bytes(header[26..30].try_into().unwrap());
        let glyph_table_offset = u32::from_le_bytes(header[30..34].try_into().unwrap());
        let bitmap_table_offset = u32::from_le_bytes(header[34..38].try_into().unwrap());

        Some(Self {
            storage,
            num_glyphs,
            ascent,
            descent,
            line_gap,
            fallback_glyph_id,
            index_table_offset,
            glyph_table_offset,
            bitmap_table_offset,
        })
    }
}

impl<'a, S: ReadStorage> FontMap for ExternalEtfFont<'a, S> {
    fn lookup(&self, ch: char) -> Option<GlyphId> {
        let code_point = ch as u32;
        let mut low = 0u32;
        let mut high = self.num_glyphs;

        let mut buf = [0u8; 8];
        while low < high {
            let mid = low + (high - low) / 2;
            let offset = self.index_table_offset.checked_add(mid.checked_mul(8)?)?;
            if self.storage.read(offset, &mut buf).is_err() {
                return None;
            }

            let entry_cp = u32::from_le_bytes(buf[0..4].try_into().unwrap());
            if entry_cp == code_point {
                let glyph_index = u32::from_le_bytes(buf[4..8].try_into().unwrap());
                return Some(GlyphId(glyph_index));
            } else if entry_cp < code_point {
                low = mid + 1;
            } else {
                high = mid;
            }
        }

        if self.fallback_glyph_id.0 != u32::MAX && self.fallback_glyph_id.0 < self.num_glyphs {
            Some(self.fallback_glyph_id)
        } else {
            None
        }
    }

    fn ascent(&self) -> u16 {
        self.ascent
    }
    fn descent(&self) -> u16 {
        self.descent
    }
    fn line_gap(&self) -> u16 {
        self.line_gap
    }
}

/// A bitmap view for a glyph stored on external storage, loaded on-demand.
pub struct ExternalBitmap<'a, S: ReadStorage> {
    storage: &'a S,
    width: u16,
    height: u16,
    format: u16,
    offset: u32,
    len: u32,
}

impl<'a, S: ReadStorage> Clone for ExternalBitmap<'a, S> {
    fn clone(&self) -> Self {
        Self {
            storage: self.storage,
            width: self.width,
            height: self.height,
            format: self.format,
            offset: self.offset,
            len: self.len,
        }
    }
}

impl<'a, S: ReadStorage> embedded_text_font_core::BitmapView for ExternalBitmap<'a, S> {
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
            return None; // Exceeds stack buffer limit
        }

        let row_start = (y as usize).checked_mul(row_bytes)?;
        let row_end = row_start.checked_add(row_bytes)?;
        if self.format == 0 && row_end > self.len as usize {
            return None;
        }

        let mut buf = [0; 64];
        if self.format == 0 {
            let offset = self
                .offset
                .checked_add((y as u32).checked_mul(row_bytes as u32)?)?;
            if self.storage.read(offset, &mut buf[..row_bytes]).is_err() {
                return None;
            }
        } else {
            // RLE format: read whole compressed block into stack buffer and decompress
            let max_compressed = 512usize;
            if self.len as usize > max_compressed {
                return None;
            }
            let mut comp_buf = [0u8; 512];
            let read_len = self.len as usize;
            if self
                .storage
                .read(self.offset, &mut comp_buf[..read_len])
                .is_err()
            {
                return None;
            }
            embedded_text_font_core::decompress_packbits_row(
                &comp_buf[..read_len],
                y as usize * row_bytes,
                row_bytes,
                &mut buf,
            );
        }
        Some(BitmapRow::Owned {
            data: buf,
            len: row_bytes,
        })
    }
}

impl<'a, S: ReadStorage> GlyphProvider for ExternalEtfFont<'a, S> {
    type Bitmap = ExternalBitmap<'a, S>;

    fn glyph(&self, id: GlyphId) -> Option<Glyph<Self::Bitmap>> {
        let idx = id.0 as usize;
        if idx >= self.num_glyphs as usize {
            return None;
        }

        let entry_offset = self
            .glyph_table_offset
            .checked_add((idx as u32).checked_mul(20)?)?;
        let mut entry = [0u8; 20];
        if self.storage.read(entry_offset, &mut entry).is_err() {
            return None;
        }

        let width = u16::from_le_bytes(entry[0..2].try_into().unwrap());
        let height = u16::from_le_bytes(entry[2..4].try_into().unwrap());
        let bearing_x = i16::from_le_bytes(entry[4..6].try_into().unwrap());
        let bearing_y = i16::from_le_bytes(entry[6..8].try_into().unwrap());
        let advance_x = i16::from_le_bytes(entry[8..10].try_into().unwrap());
        let bitmap_format = u16::from_le_bytes(entry[10..12].try_into().unwrap());
        let bitmap_offset = u32::from_le_bytes(entry[12..16].try_into().unwrap());
        let bitmap_len = u32::from_le_bytes(entry[16..20].try_into().unwrap());

        if bitmap_format != 0 && bitmap_format != 1 {
            return None;
        }

        Some(Glyph {
            width,
            height,
            bearing_x,
            bearing_y,
            advance_x,
            bitmap: ExternalBitmap {
                storage: self.storage,
                width,
                height,
                format: bitmap_format,
                offset: self.bitmap_table_offset.checked_add(bitmap_offset)?,
                len: bitmap_len,
            },
        })
    }
}

/// A cached glyph entry inside the LRU cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachedGlyph<const MAX_BITMAP_SIZE: usize> {
    pub id: GlyphId,
    pub width: u16,
    pub height: u16,
    pub bearing_x: i16,
    pub bearing_y: i16,
    pub advance_x: i16,
    pub bitmap_len: usize,
    pub bitmap_data: [u8; MAX_BITMAP_SIZE],
}

/// Self-contained stack-allocated bitmap view returned by the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackBitmap<const MAX_BITMAP_SIZE: usize> {
    width: u16,
    height: u16,
    len: usize,
    data: [u8; MAX_BITMAP_SIZE],
}

impl<const MAX_BITMAP_SIZE: usize> embedded_text_font_core::BitmapView for StackBitmap<MAX_BITMAP_SIZE> {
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
        if end <= self.len {
            Some(BitmapRow::Borrowed(&self.data[start..end]))
        } else {
            None
        }
    }
}

/// Mutable state of the cache.
pub struct CacheState<const N: usize, const MAX_BITMAP_SIZE: usize> {
    entries: [Option<CachedGlyph<MAX_BITMAP_SIZE>>; N],
    lru_age: [u32; N],
    next_age: u32,
    hits: u32,
    misses: u32,
}

/// A zero-heap-allocation LRU glyph cache decorator.
///
/// Wraps any slower `GlyphProvider` and caches its loaded glyphs in RAM.
pub struct GlyphCache<P, const N: usize, const MAX_BITMAP_SIZE: usize> {
    provider: P,
    state: core::cell::RefCell<CacheState<N, MAX_BITMAP_SIZE>>,
}

impl<P, const N: usize, const MAX_BITMAP_SIZE: usize> GlyphCache<P, N, MAX_BITMAP_SIZE> {
    /// Create a new cache wrapping the given provider.
    pub const fn new(provider: P) -> Self {
        Self {
            provider,
            state: core::cell::RefCell::new(CacheState {
                entries: [None; N],
                lru_age: [0; N],
                next_age: 1,
                hits: 0,
                misses: 0,
            }),
        }
    }

    /// Reset cache statistics.
    pub fn reset_stats(&self) {
        let mut state = self.state.borrow_mut();
        state.hits = 0;
        state.misses = 0;
    }

    /// Get cache hits count.
    pub fn hits(&self) -> u32 {
        self.state.borrow().hits
    }

    /// Get cache misses count.
    pub fn misses(&self) -> u32 {
        self.state.borrow().misses
    }
}

impl<P: FontMap, const N: usize, const MAX_BITMAP_SIZE: usize> FontMap
    for GlyphCache<P, N, MAX_BITMAP_SIZE>
{
    fn lookup(&self, ch: char) -> Option<GlyphId> {
        self.provider.lookup(ch)
    }

    fn ascent(&self) -> u16 {
        self.provider.ascent()
    }

    fn descent(&self) -> u16 {
        self.provider.descent()
    }

    fn line_gap(&self) -> u16 {
        self.provider.line_gap()
    }
}

impl<P, const N: usize, const MAX_BITMAP_SIZE: usize> GlyphProvider
    for GlyphCache<P, N, MAX_BITMAP_SIZE>
where
    P: GlyphProvider,
    P::Bitmap: embedded_text_font_core::BitmapView,
{
    type Bitmap = StackBitmap<MAX_BITMAP_SIZE>;

    fn glyph(&self, id: GlyphId) -> Option<Glyph<Self::Bitmap>> {
        if N == 0 {
            return None;
        }

        let mut state = self.state.borrow_mut();

        // 1. Search cache (find index first to avoid borrow conflicts)
        let mut hit_idx = None;
        for i in 0..N {
            if let Some(ref entry) = state.entries[i]
                && entry.id == id
            {
                hit_idx = Some(i);
                break;
            }
        }

        if let Some(i) = hit_idx {
            state.hits += 1;
            state.lru_age[i] = state.next_age;
            state.next_age += 1;

            let entry = state.entries[i].as_ref().unwrap();
            return Some(Glyph {
                width: entry.width,
                height: entry.height,
                bearing_x: entry.bearing_x,
                bearing_y: entry.bearing_y,
                advance_x: entry.advance_x,
                bitmap: StackBitmap {
                    width: entry.width,
                    height: entry.height,
                    len: entry.bitmap_len,
                    data: entry.bitmap_data,
                },
            });
        }

        // 2. Cache miss: borrow provider (must drop state first to allow re-borrowing)
        state.misses += 1;
        drop(state);

        let raw_glyph = self.provider.glyph(id)?;

        let mut bitmap_data = [0u8; MAX_BITMAP_SIZE];
        let mut bitmap_len = 0;
        let row_bytes = (raw_glyph.width as usize).div_ceil(8);

        for y in 0..raw_glyph.height {
            let row = raw_glyph.bitmap.row(y)?;
            let row = row.as_slice();
            let start = y as usize * row_bytes;
            let end = start.checked_add(row_bytes)?;
            if end > MAX_BITMAP_SIZE || row.len() < row_bytes {
                return None;
            }
            bitmap_data[start..end].copy_from_slice(&row[..row_bytes]);
            bitmap_len = end;
        }

        let cached = CachedGlyph {
            id,
            width: raw_glyph.width,
            height: raw_glyph.height,
            bearing_x: raw_glyph.bearing_x,
            bearing_y: raw_glyph.bearing_y,
            advance_x: raw_glyph.advance_x,
            bitmap_len,
            bitmap_data,
        };

        // 3. Insert and evict LRU
        let mut state = self.state.borrow_mut();
        let mut target_idx = 0;
        let mut min_age = u32::MAX;

        for i in 0..N {
            if state.entries[i].is_none() {
                target_idx = i;
                break;
            }
            if state.lru_age[i] < min_age {
                min_age = state.lru_age[i];
                target_idx = i;
            }
        }

        state.entries[target_idx] = Some(cached);
        state.lru_age[target_idx] = state.next_age;
        state.next_age += 1;

        Some(Glyph {
            width: raw_glyph.width,
            height: raw_glyph.height,
            bearing_x: raw_glyph.bearing_x,
            bearing_y: raw_glyph.bearing_y,
            advance_x: raw_glyph.advance_x,
            bitmap: StackBitmap {
                width: raw_glyph.width,
                height: raw_glyph.height,
                len: bitmap_len,
                data: bitmap_data,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_text_font_core::BitmapView;

    struct MockProvider {
        ascent: u16,
    }

    impl FontMap for MockProvider {
        fn lookup(&self, ch: char) -> Option<GlyphId> {
            Some(GlyphId(ch as u32))
        }
        fn ascent(&self) -> u16 {
            self.ascent
        }
        fn descent(&self) -> u16 {
            0
        }
        fn line_gap(&self) -> u16 {
            0
        }
    }

    struct MockBitmap;
    impl BitmapView for MockBitmap {
        fn width(&self) -> u16 {
            8
        }
        fn height(&self) -> u16 {
            8
        }
        fn row(&self, y: u16) -> Option<BitmapRow<'_>> {
            if y < 8 {
                Some(BitmapRow::Borrowed(&[0xAA]))
            } else {
                None
            }
        }
    }

    impl GlyphProvider for MockProvider {
        type Bitmap = MockBitmap;
        fn glyph(&self, _id: GlyphId) -> Option<Glyph<Self::Bitmap>> {
            Some(Glyph {
                width: 8,
                height: 8,
                bearing_x: 0,
                bearing_y: 0,
                advance_x: 8,
                bitmap: MockBitmap,
            })
        }
    }

    #[test]
    fn test_glyph_cache_lru() {
        let provider = MockProvider { ascent: 16 };
        // Cache size 2, max bitmap size 8 bytes
        let cache = GlyphCache::<_, 2, 8>::new(provider);

        assert_eq!(cache.hits(), 0);
        assert_eq!(cache.misses(), 0);

        // Miss U+0041
        let g1 = cache.glyph(GlyphId(0x41)).unwrap();
        assert_eq!(g1.width, 8);
        assert_eq!(cache.hits(), 0);
        assert_eq!(cache.misses(), 1);

        // Hit U+0041
        let _g1_hit = cache.glyph(GlyphId(0x41)).unwrap();
        assert_eq!(cache.hits(), 1);
        assert_eq!(cache.misses(), 1);

        // Miss U+0042
        let _g2 = cache.glyph(GlyphId(0x42)).unwrap();
        assert_eq!(cache.hits(), 1);
        assert_eq!(cache.misses(), 2);

        // Miss U+0043 (evicts oldest U+0041 since U+0042 was recently accessed)
        let _g3 = cache.glyph(GlyphId(0x43)).unwrap();
        assert_eq!(cache.hits(), 1);
        assert_eq!(cache.misses(), 3);

        // Miss U+0041 again (evicted)
        let _g1_again = cache.glyph(GlyphId(0x41)).unwrap();
        assert_eq!(cache.hits(), 1);
        assert_eq!(cache.misses(), 4);
    }

    struct HeaderStorage {
        header: [u8; 38],
    }

    impl ReadStorage for HeaderStorage {
        type Error = core::convert::Infallible;

        fn read(&self, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
            let start = offset as usize;
            buf.fill(0);
            if start < self.header.len() {
                let end = core::cmp::min(start + buf.len(), self.header.len());
                buf[..end - start].copy_from_slice(&self.header[start..end]);
            }
            Ok(())
        }
    }

    fn external_header(num_glyphs: u32) -> HeaderStorage {
        let mut header = [0; 38];
        header[..4].copy_from_slice(b"ETF\0");
        header[4..6].copy_from_slice(&1u16.to_le_bytes());
        header[10..14].copy_from_slice(&num_glyphs.to_le_bytes());
        HeaderStorage { header }
    }

    #[test]
    fn external_font_rejects_overflowing_offsets() {
        let storage = external_header(0x4000_0000);
        let font = ExternalEtfFont::new(&storage).unwrap();

        assert_eq!(font.lookup('A'), None);
        assert!(font.glyph(GlyphId(0x3FFF_FFFF)).is_none());
    }

    #[test]
    fn glyph_cache_with_zero_capacity_does_not_panic() {
        let cache = GlyphCache::<_, 0, 8>::new(MockProvider { ascent: 16 });
        assert!(cache.glyph(GlyphId(0x41)).is_none());
    }

    #[test]
    fn glyph_cache_rejects_bitmap_that_does_not_fit() {
        let cache = GlyphCache::<_, 2, 0>::new(MockProvider { ascent: 16 });
        assert!(cache.glyph(GlyphId(0x41)).is_none());
    }

    #[test]
    fn external_raw_bitmap_honors_declared_length() {
        let storage = external_header(0);
        let bitmap = ExternalBitmap {
            storage: &storage,
            width: 8,
            height: 1,
            format: 0,
            offset: 0,
            len: 0,
        };

        assert!(bitmap.row(0).is_none());
    }

    #[test]
    fn etf_font_fontmap_metrics_come_from_header() {
        let mut data = [0u8; 38];
        data[..4].copy_from_slice(b"ETF\0");
        data[4..6].copy_from_slice(&1u16.to_le_bytes());
        data[6..8].copy_from_slice(&38u16.to_le_bytes());
        data[14..16].copy_from_slice(&24u16.to_le_bytes());
        data[16..18].copy_from_slice(&6u16.to_le_bytes());
        data[18..20].copy_from_slice(&2u16.to_le_bytes());
        data[26..30].copy_from_slice(&38u32.to_le_bytes());
        data[30..34].copy_from_slice(&38u32.to_le_bytes());
        data[34..38].copy_from_slice(&38u32.to_le_bytes());

        let font = EtfFont::parse(&data).unwrap();
        assert_eq!(FontMap::ascent(&font), 24);
        assert_eq!(FontMap::descent(&font), 6);
        assert_eq!(FontMap::line_gap(&font), 2);
    }
}
