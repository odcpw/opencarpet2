use super::*;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn missing_and_corrupt_outputs_name_the_resource_to_restore() {
    let source = test_language_cache();
    let manifest: Value =
        serde_json::from_slice(&fs::read(source.join("manifest.json")).unwrap()).unwrap();
    let tag = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let scratch = Scratch(generated.join(format!("locale-error-{}-{tag}", std::process::id())));
    fs::create_dir_all(&scratch.0).unwrap();
    fs::copy(
        source.join("manifest.json"),
        scratch.0.join("manifest.json"),
    )
    .unwrap();
    let outputs = manifest["outputs"].as_array().unwrap();
    for row in outputs {
        let path = Path::new(row["path"].as_str().unwrap());
        let destination = scratch.0.join(path);
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::copy(source.join(path), destination).unwrap();
    }
    InstalledLanguages::load(&scratch.0).unwrap();
    let relative = outputs
        .iter()
        .map(|row| row["path"].as_str().unwrap())
        .find(|path| path.starts_with("text/") && path.ends_with("records-nul.u8"))
        .unwrap();
    let target = scratch.0.join(relative);
    let expected = target.canonicalize().unwrap().display().to_string();
    fs::remove_file(&target).unwrap();
    let error = InstalledLanguages::load(&scratch.0).unwrap_err();
    assert!(error.contains(&expected), "{error}");
    fs::copy(source.join(relative), &target).unwrap();
    let mut bytes = fs::read(&target).unwrap();
    bytes[0] ^= 1;
    fs::write(&target, bytes).unwrap();
    let error = InstalledLanguages::load(&scratch.0).unwrap_err();
    assert!(
        error.contains("identity mismatch") && error.contains(&expected),
        "{error}"
    );
}
