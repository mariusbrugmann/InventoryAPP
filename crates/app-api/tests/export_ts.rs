//! `cargo test -p inv-app-api --test export_ts` rewrites `ui/src/ipc/generated/`.
//! CI runs it and fails when the checked-in files differ.

use std::path::Path;

#[test]
fn export_ts() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/ipc/generated");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = ts_rs::Config::new().with_large_int("number").with_out_dir(&dir);
    inv_app_api::typescript_types(&cfg).unwrap();
    let commands = inv_app_api::typescript_commands(&cfg);
    let types = std::fs::read_to_string(dir.join("types.ts")).unwrap();
    let names: Vec<&str> = types
        .lines()
        .filter_map(|l| l.strip_prefix("export type "))
        .filter_map(|l| l.split([' ', '=']).next())
        .filter(|n| commands.split(|c: char| !c.is_alphanumeric()).any(|w| w == *n))
        .collect();
    let body = format!(
        "// Generated from crates/app-api. Do not edit.\nimport type {{ {} }} from \"./types\";\n\n{commands}",
        names.join(", ")
    );
    std::fs::write(dir.join("commands.ts"), body).unwrap();
}
