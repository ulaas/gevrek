fn main() -> Result<(), Box<dyn std::error::Error>> {
    std::env::set_var("PROTOC", protoc_bin_vendored::protoc_bin_path()?);

    tonic_prost_build::configure()
        .build_server(true)
        .build_client(true)
        // Every message can be written as JSON (`gevrek state --json`).
        .type_attribute(".", "#[derive(serde::Serialize)]")
        .compile_protos(&["proto/gevrek.proto"], &["proto"])?;
    Ok(())
}
