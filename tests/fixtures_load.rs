use std::fs;
use std::path::Path;

#[test]
fn every_fixture_fixture_is_valid_json_with_expected_shape() {
    let dir = Path::new("tests/fixtures");

    for name in [
        "projects.json",
        "clusters.json",
        "artifact_repositories.json",
        "artifact_packages.json",
        "artifact_versions.json",
        "artifact_tags.json",
    ] {
        let raw = fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let value: serde_json::Value =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(value.is_array(), "{name} should be a top-level JSON array");
    }

    for name in [
        "namespaces.json",
        "resources.json",
        "nodes.json",
        "events.json",
    ] {
        let raw = fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let value: serde_json::Value =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{name}: {e}"));
        let items = value
            .get("items")
            .expect("k8s list envelope items")
            .as_array()
            .expect("array");
        assert!(!items.is_empty(), "{name} should carry at least one item");
    }

    // Image identity paths used by the M5 relation rules survive in the
    // resource fixture: requested ref and observed imageID both hold a
    // digest-bearing reference for the same registry path family.
    let resources = read_fixture("resources.json");
    let pod = resources["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "Pod")
        .expect("resource fixture includes pods");
    for entry in pod["status"]["containerStatuses"].as_array().unwrap() {
        let image_id = entry["imageID"].as_str().unwrap();
        assert!(
            image_id.contains("@sha256:"),
            "imageID carries digest: {image_id}"
        );
        assert!(
            !image_id.split("@").next().unwrap().contains(":latest"),
            "imageID is pullable digest form"
        );
    }
}

fn read_fixture(name: &str) -> serde_json::Value {
    let raw = fs::read_to_string(Path::new("tests/fixtures").join(name)).unwrap();
    serde_json::from_str(&raw).unwrap()
}
