//! Check one explicitly selected server before attempting an online login.
fn main() -> anyhow::Result<()> {
    let address = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:25565".to_string());
    let peer = leafish_native::check_server(&address)?;
    println!(
        "{peer} accepts the {} protocol ({})",
        leafish_native::VERSION,
        leafish_native::PROTOCOL
    );
    Ok(())
}
