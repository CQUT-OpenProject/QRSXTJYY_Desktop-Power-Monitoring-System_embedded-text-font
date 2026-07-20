use example_shared::render_etf_text;

fn main() {
    render_etf_text(
        include_bytes!("../variable_width.etf"),
        "Whereas recognition of the inherent dignity 乃是世界自由、正义与和平的基础",
    );
}
