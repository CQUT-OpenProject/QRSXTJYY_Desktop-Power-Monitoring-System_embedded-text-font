use embedded_text_font::{ExternalEtfFont, GlyphCache};
use example_shared::{MockSpiFlash, render_font_text};

const TEXT: &str = "Whereas recognition of the inherent dignity and of the equal and inalienable rights of all members of the human family is the foundation of freedom, justice and peace in the world";

fn main() {
    let flash = MockSpiFlash::new(include_bytes!("../../latin/latin.etf"));
    let external = ExternalEtfFont::new(&flash).expect("Failed to parse ETF from mock SPI flash");
    let font = GlyphCache::<_, 32, 256>::new(external);

    render_font_text(&font, TEXT);
    println!("cache hits={} misses={}", font.hits(), font.misses());
}
