use std::fs;
use std::path::Path;

pub fn init_package(dir: &Path, name: &str) -> Result<(), String> {
    let manifest_path = dir.join("velox.toml");
    if manifest_path.exists() {
        return Err("velox.toml already exists".into());
    }
    let content = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\n\n[dependencies]\n",
        name
    );
    fs::write(&manifest_path, content).map_err(|e| format!("failed to write velox.toml: {}", e))?;
    Ok(())
}

pub fn add_dependency(dir: &Path, dep: &str, version: &str) -> Result<(), String> {
    let manifest_path = dir.join("velox.toml");
    let mut content = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read velox.toml: {}", e))?;
    if !content.contains("[dependencies]") {
        content.push_str("\n[dependencies]\n");
    }
    let entry = format!("{} = \"{}\"\n", dep, version);
    if content
        .lines()
        .any(|l| l.trim_start().starts_with(&format!("{} =", dep)))
    {
        return Err(format!("dependency `{}` already present", dep));
    }
    content.push_str(&entry);
    fs::write(&manifest_path, content)
        .map_err(|e| format!("failed to update velox.toml: {}", e))?;
    Ok(())
}

pub fn list_dependencies(dir: &Path) -> Result<Vec<(String, String)>, String> {
    let manifest_path = dir.join("velox.toml");
    let content = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read velox.toml: {}", e))?;
    let mut in_deps = false;
    let mut deps = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_deps = trimmed == "[dependencies]";
            continue;
        }
        if in_deps && !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some((k, v)) = trimmed.split_once('=') {
                deps.push((k.trim().to_string(), v.trim().trim_matches('"').to_string()));
            }
        }
    }
    Ok(deps)
}
