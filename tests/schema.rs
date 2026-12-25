//! The committed `schema/*.json` must be what the types generate now.

use std::path::Path;

#[test]
fn the_committed_schemas_match_the_types() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("schema");
    for (name, schema) in edgegauge::schema::documents() {
        let committed = std::fs::read_to_string(dir.join(format!("{name}.json")));
        assert!(
            committed.is_ok_and(|text| text == edgegauge::schema::text(&schema)),
            "schema/{name}.json is out of date: run `cargo run -- schema schema`"
        );
    }
    let files = std::fs::read_dir(&dir).expect("schema/ exists").count();
    assert_eq!(
        files,
        edgegauge::schema::documents().len(),
        "a file too many in schema/"
    );
}
