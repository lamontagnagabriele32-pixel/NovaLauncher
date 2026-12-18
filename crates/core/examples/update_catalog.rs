use nova_core::{editions, net};
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let v = editions::catalog(&net::client()?).await?;
    for l in editions::LOADERS {
        println!("{l} {}", editions::options(&v, l, "").len())
    }
    std::fs::write("assets/editions.json", serde_json::to_vec(&v)?)?;
    Ok(())
}
