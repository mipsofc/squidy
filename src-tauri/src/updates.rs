use crate::{client, json, Result, Value};
use rsa::{
    pkcs8::DecodePublicKey,
    sha2::{Digest, Sha256},
    Pkcs1v15Sign, RsaPublicKey,
};
use semver::Version;
use std::time::Duration;

const REPO: &str = "mipsofc/squidy";

fn release(tag: &str, current: &Version) -> Result<Value> {
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag))
        .map_err(|_| "The latest release has an invalid version tag.")?;
    if !version.pre.is_empty() {
        return Err("No stable version found.".into());
    }
    Ok(
        json!({"version":version.to_string(),"newer":version.cmp_precedence(current).is_gt(),
        "inApp":cfg!(all(windows,target_arch="x86_64"))}),
    )
}

fn verify(bytes: &[u8], signature: &[u8]) -> Result<()> {
    let key = RsaPublicKey::from_public_key_pem(include_str!("../../docs/release-public.pem"))
        .map_err(|_| "Invalid update verification key.")?;
    key.verify(
        Pkcs1v15Sign::new::<Sha256>(),
        &Sha256::digest(bytes),
        signature,
    )
    .map_err(|_| "Update signature verification failed. Nothing was installed.".into())
}

async fn download(version: &str, mut progress: impl FnMut(u64)) -> Result<Vec<u8>> {
    let url = format!(
        "https://github.com/{REPO}/releases/download/v{version}/Squidy_{version}_x64-setup.exe"
    );
    let http = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .user_agent("Squidy")
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|_| "Could not start the download.")?;
    let mut data = Vec::new();
    let mut signature = Vec::new();
    let mut last = 0;
    for (link, buf, limit, report) in [
        (format!("{url}.sig"), &mut signature, 4096, false),
        (url, &mut data, 128 * 1024 * 1024, true),
    ] {
        let mut response = http
            .get(link)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| "Could not download the signed update. Please try again.")?;
        let total = response
            .content_length()
            .filter(|&n| n > 0 && n <= limit)
            .ok_or("Invalid update size.")?;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Update download interrupted.")?
        {
            if (buf.len() + chunk.len()) as u64 > total {
                return Err("Invalid update size.".into());
            }
            buf.extend_from_slice(&chunk);
            let percent = buf.len() as u64 * 100 / total;
            if report && percent > last {
                progress(percent);
                last = percent;
            }
        }
        if buf.len() as u64 != total {
            return Err("Incomplete update.".into());
        }
    }
    verify(&data, &signature)?;
    Ok(data)
}

#[tauri::command]
pub async fn install_update(
    app: tauri::AppHandle,
    version: String,
    progress: tauri::ipc::Channel<u64>,
) -> Result<()> {
    use std::io::Write;
    use tauri::Manager;
    let latest = check_update(app.clone()).await?;
    if latest["inApp"] != true || latest["newer"] != true || latest["version"] != version {
        return Err("Please check for updates again.".into());
    }
    let bytes = download(&version, |n| {
        let _ = progress.send(n);
    })
    .await?;
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    // NSIS reopens its own file after Squidy exits. Keep it until the next update.
    let path = dir.join("Squidy-setup.exe");
    drop(file.persist(&path).map_err(|e| e.to_string())?);
    std::process::Command::new(&path)
        .args(["/P", "/UPDATE", "/R"])
        .spawn()
        .map_err(|_| "Windows could not start the update. Please try again.")?;
    app.exit(0);
    Ok(())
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
    #[tokio::test]
    #[ignore = "downloads the signed Windows release without launching it"]
    async fn signed_download() {
        let mut progress = Vec::new();
        let bytes = download("1.0.7", |n| progress.push(n)).await.unwrap();
        assert_eq!(progress.last(), Some(&100));
        assert!(progress.windows(2).all(|w| w[0] < w[1]));
        assert!(bytes.starts_with(b"MZ"));
        assert!(verify(&bytes, &[0; 384]).is_err());
    }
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
