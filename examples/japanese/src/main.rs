use example_shared::render_etf_text;

fn main() {
    render_etf_text(
        include_bytes!("../japanese.etf"),
        "人類社会のすべての構成員の固有の尊厳と平等で譲ることのできない権利とを承認することは",
    );
}
