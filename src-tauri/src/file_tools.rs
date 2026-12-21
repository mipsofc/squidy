//! Rust adaptation of OpenCode's read, glob, grep and edit tools at
//! anomalyco/opencode@8641512341897cfd446f8cbd649154e1af99f204,
//! packages/core/src/tool/plugin/{read,glob,grep,edit}.ts. MIT, see docs/OpenCode-LICENSE.txt.
//! Squidy resolves known folders locally and scopes read snapshots to one task.
use crate::{actions::known_folder, Result, Value};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_FILE: u64 = 1024 * 1024;
const OUTPUT: usize = 3000;
#[derive(serde::Deserialize, Debug)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Tool {
    Read {
        offset: Option<usize>,
    },
    Glob {
        pattern: String,
    },
    Grep {
        pattern: String,
    },
    WriteFile {
        content: String,
    },
    Edit {
        #[serde(rename = "oldString")]
        old: String,
        #[serde(rename = "newString")]
        new: String,
    },
}

#[derive(Default)]
pub struct Files(HashMap<PathBuf, String>);

pub(super) fn path_for(input: &str) -> Result<PathBuf> {
    let mut parts = input.trim_end_matches(['/', '\\']).split(['/', '\\']);
    let root = parts.next().unwrap_or_default().trim_start_matches('$');
    let mut path = known_folder(root)
        .ok_or("Start the path with a known folder, e.g. Documents/notes.txt.")?;
    for part in parts {
        if part.is_empty()
            || part.ends_with([' ', '.'])
            || part.contains([':', '*', '?', '"', '|', '<', '>'])
            || part.chars().any(char::is_control)
        {
            return Err(
                "Invalid file path. Use ordinary filenames without traversal or wildcards.".into(),
            );
        }
        let stem = part
            .split('.')
            .next()
            .unwrap()
            .trim_end()
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
        ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem[3..].chars().count() == 1
            && stem[3..].ends_with([
                '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
            ])
        {
            return Err("Reserved device name.".into());
        }
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(m) if linked(&m) => {
                return Err("File tools do not follow links or junctions.".into())
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
    }
    Ok(path)
}

fn linked(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    m.is_symlink()
}

fn text(path: &Path) -> Result<String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE || bytes.contains(&0) {
        return Err("Expected a UTF-8 text file up to 1 MiB.".into());
    }
    String::from_utf8(bytes).map_err(|_| "Expected UTF-8 text.".into())
}

// OpenCode read.toModelContent: one-based offsets and explicit continuation.
fn page<'a>(lines: impl Iterator<Item = &'a str>, offset: usize, numbered: bool) -> Result<String> {
    if offset == 0 {
        return Err("Offset starts at 1.".into());
    }
    let mut output = String::new();
    for (i, line) in lines.enumerate().skip(offset - 1) {
        let prefix = if numbered {
            format!("{}: ", i + 1)
        } else {
            String::new()
        };
        if output.len() + prefix.len() + line.len() + 1 > OUTPUT {
            if output.is_empty() {
                output.push_str(&format!(
                    "{prefix}{}… [line clipped]\n",
                    &line[..line.floor_char_boundary(OUTPUT - 32)]
                ));
                output.push_str(&format!("[Continue reading with offset: {}]", i + 2));
            } else {
                output.push_str(&format!(
                    "[Output truncated. Continue reading with offset: {}]",
                    i + 1
                ));
            }
            break;
        }
        output.push_str(&prefix);
        output.push_str(line);
        output.push('\n');
    }
    if output.is_empty() {
        return Ok(if offset == 1 {
            "[Empty]"
        } else {
            "[Offset past end]"
        }
        .into());
    }
    Ok(output)
}

// OpenCode edit.matchView, countBefore and lineEnding. Only accept an exact,
// unique match. Retain the original bytes outside the LF-normalized match.
fn line_ending<'a>(text: &str, fallback: &'a str) -> &'a str {
    let crlf = text.matches("\r\n").count();
    match crlf.cmp(&(text.matches('\n').count() - crlf)) {
        std::cmp::Ordering::Greater => "\r\n",
        std::cmp::Ordering::Less => "\n",
        std::cmp::Ordering::Equal => fallback,
    }
}
fn replace(source: &str, old: &str, new: &str) -> Result<String> {
    let view = source.replace("\r\n", "\n");
    let search = old.replace("\r\n", "\n");
    if search.is_empty() {
        return Err("oldString cannot be empty.".into());
    }
    let mut matches = view.match_indices(&search);
    let (start, _) = matches
        .next()
        .ok_or("Could not find oldString. Match whitespace and indentation exactly.")?;
    if matches.next().is_some() {
        return Err("Multiple matches. Add surrounding context to make oldString unique.".into());
    }
    let removed: Vec<_> = source
        .match_indices("\r\n")
        .enumerate()
        .map(|(i, (pos, _))| pos - i)
        .collect();
    let original = |pos| pos + removed.partition_point(|&p| p < pos);
    let range = original(start)..original(start + search.len());
    let ending = line_ending(&source[range.clone()], line_ending(source, "\n"));
    let replacement = new.replace("\r\n", "\n").replace('\n', ending);
    let mut updated = source.to_owned();
    updated.replace_range(range, &replacement);
    if updated == source {
        return Err("No changes to apply.".into());
    }
    Ok(updated)
}

impl Files {
    pub fn run(&mut self, action: &Value) -> Result<String> {
        let input = action["input"].as_str().ok_or("Missing path")?;
        let path = path_for(input)?;
        let tool: Tool = serde_json::from_value(action.clone()).map_err(|e| e.to_string())?;
        self.execute(&path, tool)
    }

    fn execute(&mut self, path: &Path, tool: Tool) -> Result<String> {
        match tool {
            Tool::Read { offset } if path.is_dir() => {
                let mut names = Vec::new();
                for item in fs::read_dir(path).map_err(|e| e.to_string())? {
                    let entry = item.map_err(|e| e.to_string())?;
                    if names.len() >= 10000 {
                        return Err("Large directory. Use glob with a narrower pattern.".into());
                    }
                    let mut name = entry.file_name().to_string_lossy().into_owned();
                    if entry.file_type().is_ok_and(|t| t.is_dir()) {
                        name.push('/')
                    }
                    names.push(name);
                }
                names.sort();
                page(names.iter().map(String::as_str), offset.unwrap_or(1), false)
            }
            Tool::Read { offset } => {
                let source = text(path)?;
                let output = page(source.lines(), offset.unwrap_or(1), true)?;
                self.0.insert(path.into(), source);
                Ok(output)
            }
            Tool::Glob { pattern } => search(path, &pattern, false),
            Tool::Grep { pattern } => search(path, &pattern, true),
            Tool::WriteFile { content } => self.commit(path, content, false),
            Tool::Edit { old, new } => {
                let source = self
                    .0
                    .get(path)
                    .ok_or("Read this file before editing it.")?;
                let updated = replace(source, &old, &new)?;
                self.commit(path, updated, true)
            }
        }
    }

    fn commit(&mut self, path: &Path, content: String, edit: bool) -> Result<String> {
        if content.len() as u64 > MAX_FILE || content.contains('\0') {
            return Err("Invalid text or file too large.".into());
        }
        let mut temp =
            tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing parent folder")?)
                .map_err(|e| e.to_string())?;
        temp.write_all(content.as_bytes())
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        if edit {
            if self.0.get(path) != Some(&text(path)?) {
                return Err("File changed since read. Read it again.".into());
            }
            temp.persist(path).map_err(|e| e.error.to_string())?;
        } else {
            temp.persist_noclobber(path)
                .map_err(|e| e.error.to_string())?;
        }
        self.0.remove(path);
        if text(path)? != content {
            return Err("File changed during verification. Inspect it before continuing.".into());
        }
        Ok(format!(
            "{} {} ({} bytes, verified)",
            if edit { "Edited" } else { "Created" },
            path.display(),
            content.len()
        ))
    }
}

// OpenCode's bounded search and grep.render, using Windows file APIs instead of a sidecar.
fn search(root: &Path, pattern: &str, grep: bool) -> Result<String> {
    if pattern.trim().is_empty() || pattern.len() > 512 {
        return Err("Use a pattern of 1–512 bytes.".into());
    }
    let regex = if grep {
        Some(regex::Regex::new(pattern).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let glob = glob::Pattern::new(if grep { "*" } else { pattern }).map_err(|e| e.to_string())?;
    let mut dirs = vec![root.to_owned()];
    let mut output = String::new();
    let mut count = 0;
    let mut visited = 0;
    let mut bytes = 0;
    let mut skipped = 0;
    let mut truncated = false;
    'walk: while let Some(dir) = dirs.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == root => return Err(e.to_string()),
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        for item in entries {
            visited += 1;
            if visited > 10000 {
                truncated = true;
                break 'walk;
            }
            let Ok(entry) = item else {
                skipped += 1;
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                skipped += 1;
                continue;
            };
            let path = entry.path();
            let name = entry.file_name();
            if linked(&meta) || name.to_string_lossy().starts_with('.') || name == "node_modules" {
                continue;
            }
            if meta.is_dir() {
                dirs.push(path);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let mut add = |line: String| {
                if count >= 100 || output.len() + line.len() + 1 > OUTPUT {
                    return false;
                }
                output.push_str(&line);
                output.push('\n');
                count += 1;
                true
            };
            if let Some(re) = &regex {
                if meta.len() > MAX_FILE {
                    skipped += 1;
                    continue;
                }
                bytes += meta.len();
                if bytes > 32 * MAX_FILE {
                    truncated = true;
                    break 'walk;
                }
                let Ok(source) = text(&path) else {
                    skipped += 1;
                    continue;
                };
                let mut first = true;
                for (index, line) in source.lines().enumerate() {
                    if let Some(hit) = re.find(line) {
                        let start = line.ceil_char_boundary(hit.start().saturating_sub(100));
                        let end = line.floor_char_boundary((start + 500).min(line.len()));
                        let heading = if first {
                            format!("{relative}:\n")
                        } else {
                            String::new()
                        };
                        first = false;
                        if !add(format!(
                            "{heading}  Line {}: {}{}{}",
                            index + 1,
                            if start > 0 { "…" } else { "" },
                            &line[start..end],
                            if end < line.len() { "…" } else { "" }
                        )) {
                            truncated = true;
                            break 'walk;
                        }
                    }
                }
            } else if glob.matches_with(
                if pattern.contains('/') {
                    &relative
                } else {
                    relative.rsplit('/').next().unwrap()
                },
                glob::MatchOptions {
                    case_sensitive: false,
                    require_literal_separator: true,
                    require_literal_leading_dot: true,
                },
            ) && !add(relative.clone())
            {
                truncated = true;
                break 'walk;
            }
        }
    }
    if count == 0 && !truncated {
        output.push_str(if grep {
            "No matches found\n"
        } else {
            "No files found\n"
        })
    }
    if truncated {
        output.push_str(&format!("(Results are truncated: showing first {count} results. Use a more specific path or pattern.)\n"))
    }
    if skipped > 0 {
        output.push_str(&format!(
            "Skipped {skipped} unreadable or unsupported entries."
        ))
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_edit() {
        assert_eq!(
            replace("é\r\na\r\nb\r\nc\n", "a\nb", "X\nY").unwrap(),
            "é\r\nX\r\nY\r\nc\n"
        );
        for old in ["", "a", "missing"] {
            assert!(replace("a a", old, "b").is_err())
        }
        for bad in ["Home/../test", "Home/C:foo", "Home/NUL.txt", "Home/./foo"] {
            assert!(path_for(bad).is_err())
        }
    }
    #[test]
    fn files_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.txt");
        let mut f = Files::default();
        let create = || Tool::WriteFile {
            content: "hello\r\nworld".into(),
        };
        let edit = || Tool::Edit {
            old: "world".into(),
            new: "Squidy".into(),
        };
        f.execute(&path, create()).unwrap();
        assert!(f.execute(&path, create()).is_err());
        assert!(f.execute(&path, edit()).is_err());
        assert_eq!(
            f.execute(&path, Tool::Read { offset: Some(2) }).unwrap(),
            "2: world\n"
        );
        f.execute(&path, edit()).unwrap();
        assert_eq!(text(&path).unwrap(), "hello\r\nSquidy");
        assert!(search(dir.path(), "*.TXT", false)
            .unwrap()
            .contains("test.txt"));
        assert!(search(dir.path(), "Squ.dy", true)
            .unwrap()
            .contains("Line 2: Squidy"));
        f.execute(&path, Tool::Read { offset: None }).unwrap();
        fs::write(&path, "other").unwrap();
        assert!(f
            .execute(
                &path,
                Tool::Edit {
                    old: "hello".into(),
                    new: "hi".into()
                }
            )
            .is_err());
        assert_eq!(text(&path).unwrap(), "other");
    }
}
