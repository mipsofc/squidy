use crate::{client, json, Result, Value};
use semver::Version;
use std::time::Duration;

const REPO: &str = "mipsofc/squidy";

fn release(tag: &str, current: &Version) -> Result<Value> {
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag))
        .map_err(|_| "The latest release has an invalid version tag.")?;
    if !version.pre.is_empty() {
        return Err("No stable version found.".into());
    }
    Ok(json!({"version":version.to_string(),"newer":version.cmp_precedence(current).is_gt()}))
}

#[tauri::command]
pub fn update_info(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub async fn check_update(app: tauri::AppHandle) -> Result<Value> {
    let response = client()
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .header("User-Agent", "Squidy")
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|_| "Could not reach GitHub. Check your connection.")?;
    match response.status().as_u16() {
        200 => {}
        404 => return Ok(Value::Null),
        403 | 429 => return Err("GitHub limited update checks. Try again later.".into()),
        _ => return Err("Could not check for updates. Try again later.".into()),
    }
    let data = response
        .json::<Value>()
        .await
        .map_err(|_| "Invalid GitHub response.")?;
    release(
        data["tag_name"].as_str().unwrap_or_default(),
        &app.package_info().version,
    )
}

#[tauri::command]
pub fn open_release() -> Result<()> {
    let url = format!("https://github.com/{REPO}/releases/latest");
    #[cfg(target_os = "windows")]
    let program = "explorer.exe";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let program = "xdg-open";
    std::process::Command::new(program)
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|_| "Could not open GitHub in your browser.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_stable_versions() {
        let current = Version::new(1, 0, 5);
        for (tag, newer) in [
            ("v1.0.10", true),
            ("1.0.4", false),
            ("v1.0.5", false),
            ("v1.0.5+build", false),
        ] {
            assert_eq!(release(tag, &current).unwrap()["newer"], newer);
        }
        assert!(release("v1.0.6-beta", &current).is_err());
        assert!(release("unexpected", &current).is_err());
    }
}
