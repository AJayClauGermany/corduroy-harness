//! X46. Describe the same type that reads the JSON passed to activate.

#[path = "src/settings.rs"]
mod settings;

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=src/settings.rs");
    let schema = schemars::generate::SchemaSettings::draft07()
        .with(|settings| settings.inline_subschemas = true)
        .into_generator()
        .into_root_schema_for::<settings::Policy>();
    let target = PathBuf::from(std::env::var("OUT_DIR")?).join("config.json");
    std::fs::write(target, serde_json::to_vec(&schema)?)?;
    Ok(())
}
