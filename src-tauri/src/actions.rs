use crate::{json, Result, Value};
use regex::Regex;
use std::path::Path;

fn downloads_base() -> Option<std::path::PathBuf> {
    #[cfg(test)]
    {
        Some(std::env::temp_dir())
    }
    #[cfg(not(test))]
    {
        dirs::download_dir()
    }
}

fn folder(base: &Path, name: &str) -> Result<Value> {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
    {
        return Err("Choose a single valid folder name.".into());
    }
    Ok(json!({"action":"folder","input":base.join(name).to_string_lossy()}))
}

pub fn local(prompt: &str, previous: &str) -> Result<Option<Value>> {
    let prompt = prompt.trim().trim_end_matches(['.', '!', '?']);
    let correction=Regex::new(r"(?i)^(?:i said |ek het gesê )?(?:in|under|on) (?:(?:my|the|die) )?(downloads|documents|desktop)$").unwrap();
    let corrected = correction.captures(prompt);
    let request = if corrected.is_some() {
        previous
    } else {
        prompt
    };
    let create=Regex::new(r"(?i)^(?:i said |please )?(?:make|create|maak|skep) (?:(?:a|an|new|n|'n|nuwe) )*(?:folder|directory|gids|vouer)\b(.*)$").unwrap();
    if let Some(c) = create.captures(request.trim()) {
        let location=Regex::new(r"(?i)\b(?:in|on|under) (?:(?:my|the|die) )?(downloads|documents|desktop)(?: directory| folder)?\b").unwrap();
        let rest = &c[1];
        let found = location.captures(rest);
        let dest = corrected
            .as_ref()
            .or(found.as_ref())
            .ok_or("Specify Downloads, Documents or Desktop.")?;
        let base = match dest[1].to_ascii_lowercase().as_str() {
            "downloads" => downloads_base(),
            "desktop" => dirs::desktop_dir(),
            _ => dirs::document_dir(),
        }
        .ok_or("Windows could not locate that folder.")?;
        let remaining = location.replace(rest, "");
        let name = Regex::new(r"(?i)^(?:called|named|with the name|genaamd|met die naam) +")
            .unwrap()
            .replace(remaining.trim(), "");
        let name = name.trim_matches(['"', '\'', '“', '”']);
        return folder(&base, name).map(Some);
    }
    if corrected.is_some() {
        return Err("Please include the folder name and location.".into());
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn downloads() {
        let q = r#"make a folder in my downloads directory called "Kraken made this folder""#;
        for (prompt, last) in [
            (q, ""),
            ("i said in downloads", q),
            (
                r#"i said make a folder called "Kraken made this folder" in the downloads"#,
                "",
            ),
        ] {
            let action = local(prompt, last).unwrap().unwrap();
            assert_eq!(
                Path::new(action["input"].as_str().unwrap()),
                downloads_base().unwrap().join("Kraken made this folder")
            );
        }
        assert!(local("create a folder named ../oops in downloads", "").is_err());
    }
}

fn directory_stamp(path: &Path) -> Result<String> {
    let meta = path
        .symlink_metadata()
        .map_err(|e| format!("Cannot find {}: {e}", path.display()))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("Cannot recycle a linked folder.".into());
        }
    }
    if !meta.is_dir() {
        return Err("That is not a regular folder.".into());
    }
    Ok(format!("{:?}", meta.created().map_err(|e| e.to_string())?))
}

pub fn created(path: &Path) -> Result<Value> {
    Ok(json!({"path":path,"stamp":directory_stamp(path)?}))
}

pub fn recycle(path: &Path, stamp: &str) -> Result<Option<String>> {
    if directory_stamp(path)? != stamp {
        return Err("The folder changed. Please check the target.".into());
    }
    #[cfg(windows)]
    let prior = bin_matches(path)?;
    trash::delete(path).map_err(|e| format!("Could not recycle {}: {e}", path.display()))?;
    #[cfg(windows)]
    if let Ok(mut items) = bin_matches(path) {
        items.retain(|i| !prior.contains(i));
        if items.len() == 1 {
            return Ok(items.pop().unwrap().id.into_string().ok());
        }
    }
    Ok(None)
}

fn remembered(memory: &Value) -> Result<&Path> {
    let path = Path::new(
        memory["path"]
            .as_str()
            .ok_or("Please give the folder name and location.")?,
    );
    check_parent(path)?;
    if memory["stamp"] != directory_stamp(path)? {
        return Err("The previous folder was replaced.".into());
    }
    Ok(path)
}
fn check_parent(path: &Path) -> Result<()> {
    if ![downloads_base(), dirs::desktop_dir(), dirs::document_dir()]
        .into_iter()
        .flatten()
        .any(|base| Some(base.as_path()) == path.parent())
    {
        return Err("Please specify a folder in Downloads, Documents or Desktop.".into());
    }
    Ok(())
}

pub fn shortcut(prompt: &str, previous: &str, memory: &Value) -> Result<Option<Value>> {
    let text = prompt.trim().trim_end_matches(['.', '!', '?']);
    if Regex::new(r"(?i)^(?:undo(?: the| that| last)?(?: delete| deletion)?|restore (?:that|the|last) folder|herstel (?:die|daardie) vouer|maak dit ongedaan)$").unwrap().is_match(text){
        let path=memory["deleted"].as_str().ok_or("No recent folder deletion in this chat.")?;
        check_parent(Path::new(path))?;
        return Ok(Some(json!({"action":"restore","input":path})))
    }
    if let Some(action) = document(text)? {
        return Ok(Some(action));
    }
    if let Some(action) = crate::apps::parse(text, previous)? {
        return Ok(Some(action));
    }
    let delete =
        Regex::new(r"(?i)^(?:please )?(?:delete|remove|recycle|verwyder|skrap) (.+)$").unwrap();
    let Some(c) = delete.captures(text) else {
        return Ok(None);
    };
    let rest = &c[1];
    let reference=Regex::new(r"(?i)^(?:it|dit|that folder|the folder|this folder|daardie vouer|die vouer|(?:the )?(?:latest|last|newest) folder(?: (?:made|created|you made|you created))?(?: in (?:my |the )?(downloads|documents|desktop)(?: directory)?)?)$").unwrap();
    let path = if let Some(r) = reference.captures(rest) {
        let path = remembered(memory)?;
        if let Some(dest) = r.get(1) {
            let base = match dest.as_str().to_ascii_lowercase().as_str() {
                "downloads" => downloads_base(),
                "desktop" => dirs::desktop_dir(),
                _ => dirs::document_dir(),
            };
            if base.as_deref() != path.parent() {
                return Err("The last folder I made was in a different location.".into());
            }
        }
        path.to_owned()
    } else {
        let named =
            Regex::new(r"(?i)^(?:the |die )?(?:folder|directory|vouer|gids) (.+)$").unwrap();
        let Some(n) = named.captures(rest) else {
            if Regex::new(r"(?i)\b(folder|directory|vouer|gids)\b")
                .unwrap()
                .is_match(rest)
            {
                return Err("Specify one folder by name and location.".into());
            }
            return Ok(None);
        };
        let action = local(&format!("create a folder {}", &n[1]), "")?
            .ok_or("Specify a folder name and location.")?;
        Path::new(action["input"].as_str().ok_or("Missing path")?).to_owned()
    };
    Ok(Some(
        json!({"action":"recycle","input":path,"stamp":directory_stamp(&path)?}),
    ))
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "creates and recycles a unique test directory"]
async fn recycle_fixture() {
    use tauri::ipc::Channel;
    async fn send(prompt: String, memory: Value) -> Value {
        crate::computer::respond(
            "http://localhost:11434",
            prompt,
            String::new(),
            memory,
            true,
            Channel::new(|_| Ok(())),
            &crate::computer::Approval::default(),
            &mut vec![],
            &Channel::new(|_| Ok(())),
        )
        .await
        .unwrap()
        .unwrap()
    }
    let name = format!(
        "Squidy-check-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let path = downloads_base().unwrap().join(&name);
    assert!(!path.exists());
    let result = send(
        format!("make a folder in downloads directory called \"{name}\""),
        Value::Null,
    )
    .await;
    let memory = result["folderMemory"].clone();
    assert_eq!(memory, created(&path).unwrap());
    for prompt in [
        "delete that folder",
        "delete the latest folder made in downloads directory",
        &format!("delete the folder called \"{name}\" in downloads"),
    ] {
        let action = shortcut(prompt, "", &memory).unwrap().unwrap();
        assert_eq!(action["input"], memory["path"]);
        assert_eq!(action["action"], "recycle");
    }
    assert!(recycle(&path, "wrong").is_err());
    let deleted = send("delete that folder".into(), memory).await;
    assert!(!path.exists());
    send("undo the delete".into(), deleted["folderMemory"].clone()).await;
    assert!(path.is_dir());
    std::fs::remove_dir(path).unwrap();
}
fn document(text: &str) -> Result<Option<Value>> {
    if let Some(c) = Regex::new(
        r"(?i)^(?:search (?:in )?(?:my |the )?browser for|search for|soek in my blaaier vir) (.+)$",
    )
    .unwrap()
    .captures(text)
    {
        return Ok(Some(json!({"action":"browser","input":&c[1]})));
    }
    let Some(c)=Regex::new(r"(?is)^(?:create|make|write|maak|skep) (?:a |n )?(?:text )?(?:file|document|lêer|dokument) (?:called |named )?(.+?) (?:in|on) (?:my |the )?(downloads|desktop|documents)(?: (?:containing|with text|with|met) (.+))?$").unwrap().captures(text) else{return Ok(None)};
    let base = match c[2].to_lowercase().as_str() {
        "downloads" => downloads_base(),
        "desktop" => dirs::desktop_dir(),
        _ => dirs::document_dir(),
    }
    .ok_or("Folder unavailable")?;
    let mut name = c[1].trim_matches('"').to_string();
    if !name.contains('.') {
        name.push_str(".txt")
    }
    let file = folder(&base, &name)?;
    Ok(Some(
        json!({"action":"write","input":file["input"],"content":c.get(3).map_or("",|s|s.as_str())}),
    ))
}
pub fn write_document(input: &str, content: &str) -> Result<()> {
    use std::io::Write;
    let path = Path::new(input);
    check_parent(path)?;
    if !matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase()
            .as_str(),
        "txt" | "md"
    ) {
        return Err("Choose a .txt or .md document.".into());
    }
    std::fs::File::create_new(path)
        .and_then(|mut f| f.write_all(content.as_bytes()))
        .map_err(|e| e.to_string())
}

#[cfg(windows)]
fn bin_matches(path: &Path) -> Result<Vec<trash::TrashItem>> {
    Ok(trash::os_limited::list()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|i| i.original_path() == path)
        .collect())
}
#[cfg(windows)]
pub fn restore(path: &Path, id: Option<&str>) -> Result<Value> {
    if path.try_exists().map_err(|e| e.to_string())? {
        return Err("The original location is occupied. Nothing was overwritten.".into());
    }
    let mut items = bin_matches(path)?;
    if let Some(key) = id {
        items.retain(|i| i.id.to_str() == Some(key))
    }
    if items.len() != 1 {
        return Err(
            "Cannot identify a unique matching item. Check the Windows Recycle Bin.".into(),
        );
    }
    trash::os_limited::restore_all(items).map_err(|e| e.to_string())?;
    created(path)
}
#[cfg(not(windows))]
pub fn restore(_: &Path, _: Option<&str>) -> Result<Value> {
    Err("Restore requires Windows.".into())
}
