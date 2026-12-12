mod config;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = config::AppConfig::load()?;
    println!("{:?}", cfg);
    Ok(())
}
