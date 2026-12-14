// Runs the widget unseen so its idle cost can be measured: cargo run --release --example idle -- 60
fn main() {
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    vitals::widget::run_hidden(seconds);
}
