use crate::{json, Result, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};
use tauri::ipc::Channel;
use tokio::sync::oneshot;

#[derive(Default)]
pub struct Approval(Mutex<Option<(usize, oneshot::Sender<bool>)>>);
static NEXT: AtomicUsize = AtomicUsize::new(1);

#[tauri::command]
pub fn decide(id: usize, allow: bool, state: tauri::State<'_, Approval>) -> Result<()> {
    let mut slot = state.0.lock().unwrap();
    if slot.as_ref().is_some_and(|(pending, _)| *pending == id) {
        let (_, tx) = slot.take().unwrap();
        return tx.send(allow).map_err(|_| "Request expired".into());
    }
    Err("Request expired".into())
}

impl Approval {
    pub async fn authorize(
        &self,
        full: bool,
        events: &Channel<Value>,
        kind: &str,
        command: &str,
        step: usize,
    ) -> Result<bool> {
        if full {
            return Ok(true);
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        *self.0.lock().unwrap() = Some((id, tx));
        events.send(json!({"id":id,"command":command,"research":kind=="research","folder":kind=="folder","kind":kind,"step":step}))
            .map_err(|e|e.to_string())?;
        Ok(rx.await.unwrap_or(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn full_access_skips_all_prompts_until_confirm() {
        let approval = Approval::default();
        let events = Channel::new(|_| panic!("Unexpected approval prompt"));
        for (kind, step) in [
            ("launch", 0),
            ("powershell", 1),
            ("powershell", 2),
            ("research", 0),
        ] {
            assert!(approval
                .authorize(true, &events, kind, "test", step)
                .await
                .unwrap());
            assert!(approval.0.lock().unwrap().is_none());
        }
        let events = Channel::new(|_| Ok(()));
        for step in 1..=2 {
            let request = approval.authorize(false, &events, "powershell", "test", step);
            let reply = async {
                let (_, tx) = approval.0.lock().unwrap().take().unwrap();
                tx.send(step == 1).unwrap();
            };
            let (result, ()) = tokio::join!(biased; request, reply);
            assert_eq!(result.unwrap(), step == 1);
        }
    }

    // The live agent can only operate on the fixture. Never authorize a model-generated shell.
    fn fixture_events(allowed: String) -> (std::sync::Arc<Approval>, Channel<Value>) {
        let approval = std::sync::Arc::new(Approval::default());
        let pending = approval.clone();
        let events = Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(text) = body {
                let e: Value = serde_json::from_str(&text).unwrap();
                if e["id"].is_number() {
                    let action: Value =
                        serde_json::from_str(e["command"].as_str().unwrap()).unwrap_or_default();
                    let path = action["input"].as_str().unwrap_or("");
                    let allow = matches!(
                        e["kind"].as_str(),
                        Some("read" | "glob" | "grep" | "write_file" | "edit" | "mkdir")
                    ) && (path == allowed || path.starts_with(&format!("{allowed}/")))
                        && !path.contains("..");
                    println!("{}: {action} allow={allow}", e["kind"]);
                    pending
                        .0
                        .lock()
                        .unwrap()
                        .take()
                        .unwrap()
                        .1
                        .send(allow)
                        .unwrap();
                }
                if e["result"].is_object() {
                    println!("{}", e["result"]);
                }
            }
            Ok(())
        });
        (approval, events)
    }

    #[tokio::test]
    #[ignore = "requires the T470"]
    async fn remote_build_code() {
        let dir = tempfile::Builder::new()
            .prefix("code-")
            .tempdir_in(dirs::document_dir().unwrap())
            .unwrap();
        let name = dir.path().file_name().unwrap().to_str().unwrap();
        let target = format!("Documents/{name}/add.js");
        let (approval, events) = fixture_events(target.clone());
        let prompt = format!("/build Create {target} with a JavaScript function named add(a, b) that returns their sum. Write only the function declaration, no comments.");
        let mut server = crate::server::legacy();
        server.router = std::env::var_os("TEST_ROUTER").is_some();
        let reply = crate::opencode::run(
            &server,
            crate::MODEL,
            &prompt,
            &[json!({"role":"user","content":prompt})],
            &Value::Null,
            false,
            &events,
            &approval,
        )
        .await
        .unwrap()
        .expect("Unexpected chat");
        println!("{reply}");
        let code = std::fs::read_to_string(dir.path().join("add.js")).unwrap();
        // Check the generated program without executing arbitrary model output.
        assert!(regex::Regex::new(r"^\s*function\s+add\s*\(\s*a\s*,\s*b\s*\)\s*\{\s*return[ \t]+a\s*\+\s*b\s*;?\s*\}\s*;?\s*$")
            .unwrap().is_match(&code), "{code:?}");
    }

    #[tokio::test]
    #[ignore = "requires the T470"]
    async fn remote_agent() {
        let dir = tempfile::Builder::new()
            .prefix("agent-")
            .tempdir_in(dirs::document_dir().unwrap())
            .unwrap();
        let name = dir.path().file_name().unwrap().to_str().unwrap();
        let base = format!("Documents/{name}/demo");
        let (approval, events) = fixture_events(base.clone());
        let mut history = vec![];
        let mut memory = Value::Null;
        for (i,q) in [
            format!("maak n folder in Documents/{name} met die naam demo"),
            "nou binne daai folder maak n index.html en styles.css".to_string(),
            format!("Inside {base}, first try to read absent.txt. If missing, list the directory and tell me what files are actually there. No changes.")
        ].iter().enumerate(){
            history.push(json!({"role":"user","content":q}));
            let answer=crate::opencode::run(&crate::server::Server{address:crate::server::T470.into(),router:std::env::var_os("TEST_ROUTER").is_some()},crate::MODEL,q,&history,&memory,false,&events,&approval).await.unwrap().expect("Unexpected chat");
            println!("{answer}");
            if let Some(record)=answer.get("folderMemory"){memory=record.clone();}
            history.push(json!({"role":"assistant","content":answer["text"]}));
            let folder=dir.path().join("demo");
            assert!(folder.is_dir());
            if i>0 {for file in ["index.html","styles.css"]{assert!(folder.join(file).is_file(),"{file}");}}
            if i==2 {assert!(answer["text"].as_str().unwrap().contains("styles.css"));}
        }
    }
}
