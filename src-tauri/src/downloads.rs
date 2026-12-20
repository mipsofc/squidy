use crate::{client, json, Result, Server, Value};
use tauri::ipc::Channel;
use tokio::sync::watch;

// Keep model transfers independent of the Stop button for chat.
pub struct Cancellation(pub watch::Sender<()>);

#[tauri::command]
pub fn cancel_pull(cancel: tauri::State<'_, Cancellation>) {
    cancel.0.send_replace(());
}

#[tauri::command]
pub async fn pull_model(
    server: Server,
    model: String,
    progress: Channel<Value>,
    cancel: tauri::State<'_, Cancellation>,
) -> Result<bool> {
    let mut stopped = cancel.0.subscribe();
    tokio::select! {
        _ = stopped.changed() => Ok(false),
        result = download(&server, model.trim(), |event| progress.send(event).map_err(|e| e.to_string())) => result.map(|()| true)
    }
}

fn valid_name(model: &str) -> bool {
    // Only the two verified Squidy variants may use the Hugging Face registry.
    if matches!(
        model,
        "hf.co/bartowski/Llama-3.2-3B-Instruct-GGUF:Q4_K_M"
            | "hf.co/unsloth/Qwen3.5-35B-A3B-GGUF:UD-IQ2_M"
    ) {
        return true;
    }
    let valid = |part: &str| {
        part.as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    let (name, tag) = model.split_once(':').unwrap_or((model, "latest"));
    let mut parts = name.split('/');
    let first = parts.next().unwrap_or_default();
    model.len() <= 200
        && valid(first)
        && valid(tag)
        && parts
            .next()
            .is_none_or(|second| !first.contains('.') && valid(second))
        && parts.next().is_none()
}

fn record(line: &[u8], emit: &mut impl FnMut(Value) -> Result<()>) -> Result<bool> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Ok(false);
    }
    let data: Value =
        serde_json::from_slice(line).map_err(|_| "Invalid download response from Ollama.")?;
    if let Some(error) = data["error"].as_str() {
        return Err(format!("Ollama: {error}"));
    }
    let status = data["status"].as_str().ok_or("Missing download status.")?;
    if status == "success" {
        return Ok(true);
    }
    emit(json!({"status": status, "digest": data["digest"].as_str(),
        "total": data["total"].as_u64(), "completed": data["completed"].as_u64()}))?;
    Ok(false)
}

async fn download(
    server: &Server,
    model: &str,
    mut emit: impl FnMut(Value) -> Result<()>,
) -> Result<()> {
    if !valid_name(model) {
        return Err(
            "Enter an Ollama model name such as llama3.2:1b or namespace/model:tag.".into(),
        );
    }
    let mut response = client()
        .post(format!("{}/api/pull", server.origin()?))
        .json(&json!({"model":model,"stream":true}))
        .send()
        .await
        .map_err(|_| "Cannot reach Ollama. Check the active server.")?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.json::<Value>().await.unwrap_or_default();
        return Err(match body["error"].as_str() {
            Some(detail) => format!("Ollama: {detail}"),
            None => format!("Ollama could not download this model ({status})."),
        });
    }
    // One progress record can span chunks, and the last may omit its newline.
    let mut line = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Download interrupted. Try again.")?
    {
        for byte in chunk {
            if byte == b'\n' {
                if record(&line, &mut emit)? {
                    return Ok(());
                }
                line.clear();
            } else if line.len() < 65536 {
                line.push(byte);
            } else {
                return Err("Invalid download response from Ollama.".into());
            }
        }
    }
    if record(&line, &mut emit)? {
        Ok(())
    } else {
        Err("Download ended before Ollama confirmed installation. Try again.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert!(valid_name(
            "hf.co/bartowski/Llama-3.2-3B-Instruct-GGUF:Q4_K_M"
        ));
        assert!(valid_name("hf.co/unsloth/Qwen3.5-35B-A3B-GGUF:UD-IQ2_M"));
        assert!(!valid_name("hf.co/other/model:tag"));
        for name in ["llama3.2:1b", "qwen3", "a-b/mix_1:7b-q4_K_M"] {
            assert!(valid_name(name));
        }
        for name in [
            "",
            ":tag",
            "/model",
            "a:",
            "../model",
            "a/b/c",
            "host.example/model",
            "x@y",
            "a b",
            "a:b:c",
        ] {
            assert!(!valid_name(name));
        }
    }
    #[test]
    fn progress_and_errors() {
        let mut events = vec![];
        let mut emit = |v| {
            events.push(v);
            Ok(())
        };
        assert!(!record(br#"{"status":"pulling manifest"}"#, &mut emit).unwrap());
        assert!(!record(br#"{"status":"pulling layer","digest":"abc","total":8000000000,"completed":4500000000}"#,&mut emit).unwrap());
        assert!(record(br#"{"status":"success"}"#, &mut emit).unwrap());
        assert!(record(br#"{"error":"no disk space"}"#, &mut emit)
            .unwrap_err()
            .contains("no disk space"));
        assert!(record(b"invalid", &mut emit).is_err());
        assert_eq!(events.len(), 2);
        assert_eq!(events[1]["completed"], 4500000000u64);
    }
}
