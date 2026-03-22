use prost_build::Config;
use std::io::Result;

fn main() -> Result<()> {
    let mut config = Config::new();

    // Configure the Snowflake type
    // config.type_attribute("snowflake.MyMessage", r#"#[derive(snowflake_prost_derive::ReplaceSnowflake)]"#);

    // config.field_attribute(
    //     "snowflake.SnowflakeId.value",
    //     "#[serde(serialize_with = \"snowflake_serde::serialize\")]",
    // );
    // config.field_attribute(
    //     "snowflake.SnowflakeId.value",
    //     "#[serde(deserialize_with = \"snowflake_serde::deserialize\")]",
    // );

    config.compile_protos(&["proto/message.proto"], &["proto"])?;
    Ok(())
}
