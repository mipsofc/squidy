use crate::{json, Result, Value};
use regex::Regex;
use std::path::Path;
use std::path::PathBuf;

pub fn known_folder(name: &str) -> Option<PathBuf> {
    match name.to_ascii_lowercase().as_str() {
        "downloads" => dirs::download_dir(),
        "documents" | "dokumente" => dirs::document_dir(),
        "desktop" | "werkskerm" => dirs::desktop_dir(),
        "pictures" | "prente" => dirs::picture_dir(),
        "videos" => dirs::video_dir(),
        "music" | "musiek" => dirs::audio_dir(),
        "home" => dirs::home_dir(),
        _ => None,
    }
}

fn find_existing(name: &str, roots: impl IntoIterator<Item = PathBuf>) -> Result<PathBuf> {
    let mut matches = Vec::new();
    for root in roots {
        let file = root.join(name);
        if file.exists() && !matches.contains(&file) {
            matches.push(file);
        }
    }
    match matches.len() {
        0 => Err(format!("Could not find {name} in the requested location or usual folders. Please give the full path.")),
        1 => Ok(matches.pop().unwrap()),
        _ => Err(format!("Which {name} did you mean? {}",matches.iter().map(|p|p.display().to_string()).collect::<Vec<_>>().join(", "))),
    }
}

// An open request must never turn into a create command, even if lookup fails.
pub fn open_target(name: &str) -> Result<Option<PathBuf>> {
    if name.contains(['/', '\\']) && !Path::new(name).is_absolute() || known_folder(name).is_some()
    {
        let path = crate::file_tools::path_for(name)?;
        if !path.exists() {
            return Err(format!("Cannot find {name}."));
        }
        return Ok(Some(path));
    }
    let path = Path::new(name);
    if path.is_absolute() {
        return if path.exists() {
            Ok(Some(path.to_owned()))
        } else {
            Err(format!("Could not find {name}. Check the full path."))
        };
    }
    if !Regex::new(r"(?i)^[^:/\\*?<>|]+\.[a-z0-9]{1,12}$")
        .unwrap()
        .is_match(name)
        || name.to_lowercase().ends_with(".exe")
    {
        return Ok(None);
    }
    let roots = [
        "documents",
        "desktop",
        "downloads",
        "home",
        "pictures",
        "videos",
        "music",
    ]
    .into_iter()
    .filter_map(known_folder);
    find_existing(name, roots).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opens_existing_items_only() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let roots = [a.path().to_owned(), b.path().to_owned()];
        assert!(find_existing("remake.txt", roots.clone()).is_err());
        let path = a.path().join("remake.txt");
        assert!(!path.exists());
        std::fs::write(&path, "original").unwrap();
        assert_eq!(find_existing("remake.txt", roots.clone()).unwrap(), path);
        std::fs::write(b.path().join("remake.txt"), "other").unwrap();
        assert!(find_existing("remake.txt", roots).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "original");
        assert!(open_target("t3code").unwrap().is_none());
        if let Some(dir) = dirs::document_dir() {
            assert_eq!(open_target("Documents").unwrap(), Some(dir));
        }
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

pub fn remembered(memory: &Value) -> Result<&Path> {
    let path = Path::new(
        memory["path"]
            .as_str()
            .ok_or("Please give the folder name and location.")?,
    );
    if memory["stamp"] != directory_stamp(path)? {
        return Err("The previous folder was replaced.".into());
    }
    Ok(path)
}
pub fn check_parent(path: &Path) -> Result<()> {
    if ![
        dirs::download_dir(),
        dirs::desktop_dir(),
        dirs::document_dir(),
    ]
    .into_iter()
    .flatten()
    .any(|base| Some(base.as_path()) == path.parent())
    {
        return Err("Please specify a folder in Downloads, Documents or Desktop.".into());
    }
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "creates and recycles a unique test directory"]
fn recycle_fixture() {
    let path = tempfile::tempdir_in(dirs::document_dir().unwrap())
        .unwrap()
        .keep();
    let memory = created(&path).unwrap();
    assert_eq!(remembered(&memory).unwrap(), path);
    assert!(recycle(&path, "wrong").is_err());
    let id = recycle(&path, memory["stamp"].as_str().unwrap()).unwrap();
    assert!(!path.exists());
    restore(&path, id.as_deref()).unwrap();
    std::fs::remove_dir(path).unwrap();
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
