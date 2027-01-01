use super::*;

#[test]
fn a_file_without_nodes_keeps_its_settings_and_gets_the_default_graph() {
    let folder = std::env::temp_dir().join(format!(
        "gevrek-load-config-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&folder).expect("a folder");
    let file = folder.join("config.json");
    // A setting that is not the default's, and a graph that was emptied.
    let mut written = Config::with_default_graph();
    written.desktop.animations.speed = 150;
    let mut json = serde_json::to_value(&written).expect("as json");
    json["node_graph"]["nodes"] = serde_json::json!({});
    json["node_graph"]["connections"] = serde_json::json!([]);
    std::fs::write(&file, json.to_string()).expect("written");

    let (read, from_file, error) = load_config(&file);
    let _ = std::fs::remove_dir_all(&folder);
    assert!(from_file && error.is_none(), "{error:?}");
    assert!(!read.node_graph.nodes.is_empty(), "the default graph runs");
    assert_eq!(read.desktop.animations.speed, 150, "the settings stay");
}
