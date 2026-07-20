use example_shared::render_etf_text;

fn main() {
    render_etf_text(
        include_bytes!("../chinese.etf"),
        "鉴于对人类家庭所有成员的固有尊严及其平等的和不移的权利的承认,乃是世界自由、正义与和平的基础",
    );
}
