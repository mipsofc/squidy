use crate::{client, Result};
use serde_json::Value;
use std::time::Duration;
use tauri::ipc::{InvokeBody, Request};

#[tauri::command]
pub async fn dictate(request: Request<'_>) -> Result<String> {
    let InvokeBody::Raw(audio) = request.body() else {
        return Err("Missing microphone audio.".into());
    };
    if audio.is_empty() || audio.len() > 2_000_000 {
        return Err("Please record up to 30 seconds.".into());
    }
    let address = request
        .headers()
        .get("x-squidy-server")
        .and_then(|v| v.to_str().ok())
        .ok_or("Choose a server first.")?;
    transcribe(address, audio.clone()).await
}

async fn transcribe(address: &str, audio: Vec<u8>) -> Result<String> {
    let response = client()
        .post(format!(
            "{}/transcribe",
            crate::server::service(address, 8756)?
        ))
        .timeout(Duration::from_secs(90))
        .header("Content-Type", "audio/webm")
        .body(audio)
        .send()
        .await
        .map_err(|_| "Cannot reach Whisper on port 8756 of this server.")?
        .error_for_status()
        .map_err(|_| "Whisper could not process this recording.")?
        .json::<Value>()
        .await
        .map_err(|_| "Invalid transcription response.")?;
    response["text"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "No clear speech detected. Please try again.".into())
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires T470 and a synthetic test recording"]
async fn remote_voice() {
    let file = std::env::var("SQUIDY_TEST_AUDIO").unwrap();
    let text = transcribe(
        &crate::server::legacy().address,
        std::fs::read(file).unwrap(),
    )
    .await
    .unwrap();
    println!("{text}");
    let words: String = text
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect();
    assert_eq!(words, "hellomynameismichael");
}
