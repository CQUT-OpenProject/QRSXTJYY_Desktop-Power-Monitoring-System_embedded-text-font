use embedded_text_font_font::AsciiFont8x16;
use example_shared::render_font_text;

fn main() {
    render_font_text(
        &AsciiFont8x16,
        "Whereas recognition of the inherent dignity and of the equal and inalienable rights of all members of the human family is the foundation of freedom, justice and peace in the world",
    );
}
