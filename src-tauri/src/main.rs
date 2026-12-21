#![windows_subsystem = "windows"]
mod actions;
mod apps;
mod computer;
mod downloads;
mod file_tools;
mod opencode;
mod python;
mod research;
mod server;
mod tasks;
mod updates;
mod voice;
use serde_json::{json, Value};
use server::Server;
use std::time::Duration;
use tauri::ipc::Channel;
use tokio::sync::watch;

const MODEL: &str = "kraken:latest";
type Result<T> = std::result::Result<T, String>;
fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .read_timeout(Duration::from_secs(180))
        .build()
        .unwrap()
}
const SQUIDY: &str = "Llama-3.2-3B-Instruct-Q4_K_M";
const SQUIDY_V2: &str = "Qwen3.5-35B-A3B-UD-IQ2_M";

async fn catalog(url: String, key: &str, field: &str) -> Result<Vec<String>> {
    let data = client()
        .get(url)
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .json::<Value>()
        .await
        .map_err(|e| e.to_string())?;
    Ok(data[key]
        .as_array()
        .ok_or("Invalid model list")?
        .iter()
        .filter_map(|m| m[field].as_str().map(str::to_owned))
        .collect())
}

#[tauri::command]
async fn list_models(server: Server) -> Result<Value> {
    let address = server.origin()?;
    let extra = async {
        if !server.router {
            return Err("Router disabled".to_owned());
        }
        catalog(
            format!("{}/v1/models", server.router_origin()?),
            "data",
            "id",
        )
        .await
    };
    let (ollama, router) = tokio::join!(
        catalog(format!("{address}/api/tags"), "models", "name"),
        extra
    );
    if ollama.is_err() && router.is_err() {
        return Err(
            "Cannot connect. Check the address and make sure the server is running.".into(),
        );
    }
    let can_pull = ollama.is_ok();
    let mut models = ollama.unwrap_or_default();
    models.retain(|id| !id.trim().is_empty() && !server.routes(id));
    models.sort();
    models.dedup();
    models.retain(|id| id != server::LOCAL_KRAKEN);
    if models.iter().any(|id| id == server::LOCAL_BASE)
        && server.kraken_model(server::LOCAL_KRAKEN).is_ok()
    {
        models.push(server::LOCAL_KRAKEN.into());
    }
    let available = router.unwrap_or_default();
    for id in [SQUIDY, SQUIDY_V2] {
        if available.iter().any(|name| name == id) {
            models.push(id.to_owned());
        }
    }
    Ok(json!({"address":address,"models":models,"canPull":can_pull}))
}

fn request_body(router: bool, model: &str, level: usize, messages: Vec<Value>) -> Value {
    let limit = [1024, 4096, 5120, 6144].get(level).copied().unwrap_or(4096);
    if router {
        return json!({"model":model,"messages":messages,"stream":true,
            "stream_options":{"include_usage":true},"max_tokens":limit,"cache_prompt":true,
            "chat_template_kwargs":{"enable_thinking":false}});
    }
    let mut body = json!({"model": model, "messages": messages, "stream": true,
        "options": {"num_ctx": 8192, "num_predict": limit}});
    if model == server::LOCAL_KRAKEN {
        body["model"] = json!(server::LOCAL_BASE);
    }
    if matches!(model, MODEL | server::LOCAL_KRAKEN) {
        body["think"] = json!(false);
        body["options"]["temperature"] = json!(0);
        body["keep_alive"] = json!("30m");
    }
    body
}

// The router keeps one model resident. Never preload both on discovery.
#[tauri::command]
async fn warm_squidy(server: Server, model: String) -> Result<()> {
    if !server.routes(&model) {
        return Err("Unknown router model".into());
    }
    let response = client()
        .post(format!("{}/models/load", server.router_origin()?))
        .json(&json!({"model":model}))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if response.status().is_success() {
        return Ok(());
    }
    let error = response.text().await.unwrap_or_default();
    if error.contains("model is already running") {
        return Ok(());
    }
    Err(error)
}

// An empty conversation loads the runner without generating a reply.
#[tauri::command]
async fn warm_kraken(server: Server) -> Result<()> {
    client()
        .post(format!("{}/api/chat", server.origin()?))
        .json(&request_body(false, MODEL, 1, vec![]))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn completion(record: &Value) -> Value {
    let counts = record["prompt_eval_count"]
        .as_u64()
        .zip(record["eval_count"].as_u64());
    json!({"counts": counts, "truncated": record["done_reason"] == "length"})
}

async fn stream(
    server: &Server,
    model: &str,
    level: usize,
    messages: Vec<Value>,
    send: impl FnMut(String) -> Result<()>,
) -> Result<Option<Value>> {
    let router = server.routes(model);
    let url = if router {
        format!("{}/v1/chat/completions", server.router_origin()?)
    } else {
        format!("{}/api/chat", server.origin()?)
    };
    stream_body(
        url,
        router,
        model,
        request_body(router, model, level, messages),
        send,
    )
    .await
}

async fn stream_body(
    url: String,
    router: bool,
    model: &str,
    body: Value,
    mut send: impl FnMut(String) -> Result<()>,
) -> Result<Option<Value>> {
    let mut response = client()
        .post(url)
        .json(&body)
        .send()
        .await
        .map_err(|_| "Cannot reach the model server. Check your connection.")?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        let detail = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| {
                value["error"]["message"]
                    .as_str()
                    .or_else(|| value["error"].as_str())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        return Err(if status.as_u16() == 404 {
            format!("{model} is unavailable on this server. Choose another model.")
        } else if detail.is_empty() {
            format!("Model server returned {status}")
        } else {
            format!("Model server: {detail}")
        });
    }
    // A transport chunk may split a JSON record or a UTF-8 character.
    let mut pending = Vec::new();
    let mut summary = json!({"counts":null,"truncated":false});
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Connection interrupted.")?
    {
        for byte in chunk {
            if byte != b'\n' {
                pending.push(byte);
                continue;
            }
            if pending.is_empty() {
                continue;
            }
            if router {
                let line = std::str::from_utf8(&pending)
                    .map_err(|_| "Invalid server response")?
                    .trim();
                if let Some(data) = line.strip_prefix("data:") {
                    if data.trim() == "[DONE]" {
                        return Ok(Some(summary));
                    }
                    let event: Value =
                        serde_json::from_str(data).map_err(|_| "Invalid model event")?;
                    if let Some(err) = event["error"]["message"].as_str() {
                        return Err(err.into());
                    }
                    let choice = &event["choices"][0];
                    if let Some(text) = choice["delta"]["content"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                    {
                        send(text.into())?;
                    }
                    if choice["finish_reason"] == "length" {
                        summary["truncated"] = json!(true);
                    }
                    let usage = &event["usage"];
                    if let (Some(input), Some(output)) = (
                        usage["prompt_tokens"].as_u64(),
                        usage["completion_tokens"].as_u64(),
                    ) {
                        summary["counts"] = json!([input, output]);
                    }
                }
                pending.clear();
                continue;
            }
            let record: Value =
                serde_json::from_slice(&pending).map_err(|_| "Invalid response from Ollama.")?;
            pending.clear();
            if let Some(err) = record["error"].as_str() {
                return Err(err.into());
            }
            if let Some(content) = record["message"]["content"].as_str() {
                if !content.is_empty() {
                    send(content.into())?
                }
            }
            if record["done"] == true {
                return Ok(Some(completion(&record)));
            }
        }
    }
    Err("The server disconnected before the reply finished.".into())
}
#[tauri::command]
async fn chat(
    server: Server,
    model: String,
    level: usize,
    messages: Vec<Value>,
    output: Channel<String>,
    events: Channel<Value>,
    prompt: String,
    memory: Value,
    full: bool,
    approval: tauri::State<'_, computer::Approval>,
    signal: tauri::State<'_, watch::Sender<()>>,
) -> Result<Option<Value>> {
    let mut cancel = signal.subscribe();
    tokio::select! {
        result=async {
            if server.kraken_model(&model)?.is_some() {
                if let Some(mut reply)=opencode::run(&server,&model,&prompt,&messages,&memory,full,&events,&approval).await? {
                    output.send(reply["text"].take().as_str().unwrap_or_default().to_owned()).map_err(|e|e.to_string())?;
                    return Ok(Some(reply))
                }
            }else if opencode::parse(&prompt).is_some(){
                return Err("Choose Kraken on this computer or the T470 to use computer tools.".into())
            }
            stream(&server,&model,level,messages,|token|output.send(token).map_err(|e|e.to_string())).await
        }=>result,
        _=cancel.changed()=>Ok(None)
    }
}
#[tauri::command]
fn stop(signal: tauri::State<'_, watch::Sender<()>>) {
    signal.send_replace(());
}
fn history_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf> {
    use tauri::Manager;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("history.json"))
}

#[tauri::command]
fn load_history(app: tauri::AppHandle) -> Result<Option<String>> {
    match std::fs::read_to_string(history_path(&app)?) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn write_history(path: &std::path::Path, data: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(data.as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(tmp, path)
}

#[tauri::command]
async fn save_history(app: tauri::AppHandle, data: String) -> Result<()> {
    let path = history_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || write_history(&path, &data))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn main() {
    let handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
        chat,
        research::browser,
        computer::decide,
        stop,
        list_models,
        downloads::pull_model,
        downloads::cancel_pull,
        updates::update_info,
        updates::check_update,
        updates::install_update,
        updates::open_release,
        load_history,
        save_history,
        voice::dictate,
        warm_kraken,
        warm_squidy
    ];
    tauri::Builder::default()
        .manage(computer::Approval::default())
        .manage(downloads::Cancellation(watch::channel(()).0))
        .manage(watch::channel(()).0)
        .invoke_handler(move |request| {
            if request.message.webview().label() != "main" {
                return false;
            }
            handler(request)
        })
        .run(tauri::generate_context!())
        .expect("Could not start Squidy");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn custom_ollama_catalog_and_stream_use_the_selected_port() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = || Server {
            address: address.clone(),
            router: false,
        };
        let mock = async {
            for (path, body) in [
                (
                    "GET /api/tags ",
                    r#"{"models":[{"name":"test:1b"},{"name":"test:1b"}]}"#,
                ),
                (
                    "POST /api/chat ",
                    "{\"message\":{\"content\":\"hello\"},\"done\":false}\n{\"done\":true}\n",
                ),
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(socket.read_u8().await.unwrap());
                }
                let headers = String::from_utf8(request).unwrap();
                assert!(headers.starts_with(path));
                if path.starts_with("POST") {
                    let size = headers
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length: "))
                        .unwrap()
                        .parse::<usize>()
                        .unwrap();
                    let mut bytes = vec![0; size];
                    socket.read_exact(&mut bytes).await.unwrap();
                    assert_eq!(
                        serde_json::from_slice::<Value>(&bytes).unwrap()["model"],
                        "test:1b"
                    );
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            }
        };
        let run = async {
            assert_eq!(
                list_models(server()).await.unwrap()["models"],
                json!(["test:1b"])
            );
            let mut reply = String::new();
            stream(&server(), "test:1b", 1, vec![], |s| {
                reply.push_str(&s);
                Ok(())
            })
            .await
            .unwrap()
            .unwrap();
            assert_eq!(reply, "hello");
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(mock, run);
        })
        .await
        .unwrap();
    }
    #[tokio::test]
    #[ignore = "requires free local Ollama port"]
    async fn local_kraken_catalog_planning_and_stream() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:11434")
            .await
            .unwrap();
        let server = || Server {
            address: "127.0.0.1".into(),
            router: false,
        };
        let mock = async {
            for step in 0..3 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(socket.read_u8().await.unwrap());
                }
                let headers = String::from_utf8(request).unwrap();
                let body = if step == 0 {
                    assert!(headers.starts_with("GET /api/tags "));
                    json!({"models":[{"name":"qwen3:4b"}]})
                } else {
                    assert!(headers.starts_with("POST /api/chat "));
                    let size = headers
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length: "))
                        .unwrap()
                        .parse::<usize>()
                        .unwrap();
                    let mut bytes = vec![0; size];
                    socket.read_exact(&mut bytes).await.unwrap();
                    let payload: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(payload["model"], "qwen3:4b");
                    assert_eq!(payload["stream"], step == 2);
                    let content = if step == 1 {
                        json!({"calls":[{"action":"chat"}]}).to_string()
                    } else {
                        "hello".into()
                    };
                    json!({"message":{"content":content},"done":true})
                };
                let body = format!("{body}\n");
                let response = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            }
        };
        let run = async {
            let id = server::LOCAL_KRAKEN;
            assert_eq!(
                list_models(server()).await.unwrap()["models"],
                json!(["qwen3:4b", id])
            );
            let prompt = "What is six plus seven?";
            let events = Channel::new(|_| Ok(()));
            let approval = computer::Approval::default();
            assert!(opencode::run(
                &server(),
                id,
                prompt,
                &[],
                &Value::Null,
                false,
                &events,
                &approval
            )
            .await
            .unwrap()
            .is_none());
            let mut reply = String::new();
            stream(&server(), id, 1, vec![], |s| {
                reply.push_str(&s);
                Ok(())
            })
            .await
            .unwrap()
            .unwrap();
            assert_eq!(reply, "hello");
        };
        tokio::time::timeout(Duration::from_secs(6), async {
            tokio::join!(mock, run);
        })
        .await
        .unwrap();
    }
    #[test]
    fn history_replaces_previous_save() {
        let path = std::env::temp_dir().join(format!("squidy-test-{}.json", std::process::id()));
        write_history(&path, "first").unwrap();
        write_history(&path, "updated").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "updated");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn fast_settings_only_for_default() {
        let body = request_body(false, MODEL, 1, vec![]);
        assert_eq!(body["think"], false);
        assert_eq!(body["keep_alive"], "30m");
        assert!(request_body(false, "kraken:v2", 1, vec![])
            .get("think")
            .is_none());
    }
    #[test]
    fn local_agent_uses_qwen_without_changing_plain_qwen() {
        let body = request_body(false, server::LOCAL_KRAKEN, 1, vec![]);
        assert_eq!(body["model"], "qwen3:4b");
        assert_eq!(body["think"], false);
        assert!(request_body(false, server::LOCAL_BASE, 1, vec![])
            .get("think")
            .is_none());
    }
    #[test]
    fn overrides_short_model_defaults() {
        let body = request_body(false, "kraken:v2", 1, vec![]);
        assert_eq!(
            request_body(false, "kraken:v2", 3, vec![])["options"]["num_predict"],
            6144
        );
        assert_eq!(body["model"], "kraken:v2");
        let options = &body["options"];
        assert_eq!(options["num_ctx"], 8192);
        assert_eq!(options["num_predict"], 4096);
    }

    #[test]
    fn reports_cutoffs_even_without_usage() {
        assert_eq!(
            completion(&json!({"done_reason":"length"}))["truncated"],
            true
        );
        assert_eq!(
            completion(&json!({"done_reason":"stop","prompt_eval_count":10,"eval_count":20})),
            json!({"truncated":false,"counts":[10,20]})
        );
    }
    #[tokio::test]
    async fn router_settings() {
        assert!(warm_squidy(server::legacy(), MODEL.into()).await.is_err());
        assert!(request_body(false, MODEL, 1, vec![])
            .get("cache_prompt")
            .is_none());
        for id in [SQUIDY, SQUIDY_V2] {
            let body = request_body(true, id, 1, vec![]);
            assert_eq!(body["cache_prompt"], true);
            assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
        }
    }

    #[tokio::test]
    #[ignore = "requires the T470"]
    async fn remote_squidy() {
        for id in [SQUIDY, SQUIDY_V2] {
            let start = std::time::Instant::now();
            warm_squidy(server::legacy(), id.into()).await.unwrap();
            println!("{id} load request: {:?}", start.elapsed());
            let mut answer = String::new();
            let result = stream(
                &server::legacy(),
                id,
                0,
                vec![json!({"role":"user","content":"Reply only with OK."})],
                |s| {
                    if answer.is_empty() {
                        println!("First text after {:?}", start.elapsed());
                    }
                    answer.push_str(&s);
                    Ok(())
                },
            )
            .await
            .unwrap()
            .unwrap();
            println!("{id}: {answer} {result}");
            assert!(!answer.trim().is_empty());
        }
    }

    #[tokio::test]
    #[ignore = "requires the T470"]
    async fn remote_warm_v2() {
        warm_squidy(server::legacy(), SQUIDY_V2.into())
            .await
            .unwrap();
        for prompt in [
            "Reply only with OK.",
            "Reply only with OK.",
            "Reply only with YES.",
        ] {
            let start = std::time::Instant::now();
            let mut answer = String::new();
            let result = stream(
                &server::legacy(),
                SQUIDY_V2,
                0,
                vec![json!({"role":"user","content":prompt})],
                |s| {
                    if answer.is_empty() {
                        println!("First text after {:?}", start.elapsed());
                    }
                    answer.push_str(&s);
                    Ok(())
                },
            )
            .await
            .unwrap()
            .unwrap();
            println!("{answer} {result} in {:?}", start.elapsed());
            assert!(!answer.trim().is_empty());
        }
    }

    #[tokio::test]
    #[ignore = "requires the T470"]
    async fn remote_chat() {
        let response = list_models(server::legacy()).await.unwrap();
        let models = response["models"].as_array().unwrap();
        println!("Available models {models:?}");
        assert!(models.iter().any(|name| name == MODEL));
        warm_kraken(server::legacy()).await.unwrap();
        let start = std::time::Instant::now();
        let mut answer = String::new();
        let result = stream(
            &server::legacy(),
            MODEL,
            1,
            vec![json!({"role":"user","content":"What is 6 plus 7? Answer with a single number."})],
            |s| {
                if answer.is_empty() {
                    println!("First text after {:?}", start.elapsed());
                }
                answer.push_str(&s);
                Ok(())
            },
        )
        .await
        .unwrap();
        let result = result.unwrap();
        assert_eq!(result["truncated"], false);
        for i in 0..2 {
            assert!(result["counts"][i].as_u64().unwrap() > 0);
        }
        println!("Raw streamed response: {answer:?} {result}");
        assert_eq!(
            answer
                .trim()
                .trim_end_matches('.')
                .split_whitespace()
                .last(),
            Some("13")
        );
    }
}
