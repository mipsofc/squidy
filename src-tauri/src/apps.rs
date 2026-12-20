use crate::{json, Result, Value};
use regex::Regex;
use std::path::Path;

fn request(text: &str) -> Option<(&str, &str)> {
    let pat=Regex::new(r"(?i)^(?:(?:can|could|would) you |kan jy )?(?:please |asseblief )?(?:(open|launch|start|reopen|close|quit|sluit) (?:the )?(.+?)|maak (.+?) (oop|toe))(?: again| please| asseblief)?$").unwrap();
    let c = pat.captures(text.trim().trim_end_matches(['.', '!', '?']))?;
    let verb = c.get(1).or(c.get(4))?.as_str().to_lowercase();
    let name = c
        .get(2)
        .or(c.get(3))?
        .as_str()
        .trim_end_matches(" weer")
        .trim_matches('"');
    Some((
        if matches!(verb.as_str(), "close" | "sluit" | "quit" | "toe") {
            "close"
        } else {
            "launch"
        },
        name,
    ))
}

pub fn parse(prompt: &str, previous: &str) -> Result<Option<Value>> {
    let Some((kind, name)) = request(prompt) else {
        return Ok(None);
    };
    let target = if matches!(
        name.to_lowercase().as_str(),
        "it" | "dit" | "that app" | "the app"
    ) {
        request(previous).ok_or("Which app do you mean?")?.1
    } else {
        name
    };
    if matches!(
        target.to_lowercase().as_str(),
        "everything" | "all" | "all apps" | "it" | "dit"
    ) {
        return Err("Specify one app.".into());
    }
    Ok(Some(json!({"action":kind,"input":target})))
}

#[cfg(windows)]
async fn shell(mode: &str, fields: &[(&str, &str)]) -> Result<String> {
    let path =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows unavailable")?)
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut cmd = tokio::process::Command::new(path);
    cmd.creation_flags(0x08000000)
        .kill_on_drop(true)
        .env("SQUIDY_OPERATION", mode)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("apps.ps1"),
        ]);
    for (k, v) in fields {
        cmd.env(k, v);
    }
    let result = tokio::time::timeout(std::time::Duration::from_secs(12), cmd.output())
        .await
        .map_err(|_| "Windows took too long to respond.")?
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr)
            .lines()
            .next()
            .unwrap_or("Application action failed")
            .into());
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().into())
}
#[cfg(not(windows))]
async fn shell(_: &str, _: &[(&str, &str)]) -> Result<String> {
    Err("App control requires Windows.".into())
}

fn key(s: &str) -> String {
    s.to_lowercase()
        .trim_end_matches(".exe")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect()
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn resolve(entries: &[Value], name: &str, close: bool) -> Result<Value> {
    let wanted = key(name);
    if wanted.is_empty() {
        return Err("Specify the app name.".into());
    }
    let mut hits = Vec::new();
    for app in entries {
        let running = app["pid"].is_number();
        if close && !running {
            continue;
        }
        let exe = field(app, "exe");
        let title = field(app, "title");
        let display = field(app, "name");
        if display.is_empty()
            || (!close && app["id"].is_null() && !exe.to_lowercase().ends_with(".exe"))
        {
            continue;
        }
        let stem = exe.rsplit(['/', '\\']).next().unwrap_or("");
        let mut rank = if key(display) == wanted {
            0
        } else if key(stem) == wanted
            || key(field(app, "product")) == wanted
            || key(title) == wanted
        {
            1
        } else if close
            && entries.iter().any(|a| {
                key(field(a, "name")) == wanted
                    && !exe.is_empty()
                    && field(a, "exe").eq_ignore_ascii_case(exe)
            })
        {
            1
        } else if wanted.len() >= 3 && display.split_whitespace().any(|w| key(w) == wanted) {
            2
        } else {
            continue;
        };
        if !close {
            rank = rank * 3
                + if app["id"].is_string() {
                    0
                } else if running {
                    2
                } else {
                    1
                }
        }
        hits.push((rank, app));
    }
    hits.sort_by_key(|h| h.0);
    let Some(&(rank, app)) = hits.first() else {
        return Err(format!(
            "No matching {} for {name}. Try the full Windows app name.",
            if close {
                "open window"
            } else {
                "installed app"
            }
        ));
    };
    let matches = hits
        .iter()
        .take_while(|h| h.0 == rank)
        .map(|h| h.1)
        .collect::<Vec<_>>();
    if matches
        .iter()
        .any(|a| a["exe"] != app["exe"] || a["id"] != app["id"] || close && a["pid"] != app["pid"])
    {
        return Err(format!(
            "Multiple matches. Specify one by name or window title: {}",
            matches
                .iter()
                .map(|a| if close {
                    field(a, "title")
                } else {
                    field(a, "name")
                })
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let label = field(app, "name").to_lowercase();
    if [
        "uninstall",
        "uninstal",
        "remove ",
        "reset this pc",
        "recovery drive",
        "format ",
        "shutdown",
        "restart ",
    ]
    .iter()
    .any(|p| label.contains(p))
        || matches!(key(&label).as_str(),"squidy"|"explorer" if close)
    {
        return Err("This system action is unavailable.".into());
    }
    Ok(app.clone())
}

pub async fn lookup(name: &str, close: bool) -> Result<Value> {
    let apps: Vec<Value> = serde_json::from_str(&shell("inventory", &[]).await?)
        .map_err(|_| "Cannot read the Windows app list.")?;
    resolve(&apps, name, close)
}
pub async fn perform(app: &Value, close: bool) -> Result<String> {
    let name = field(app, "name");
    if close {
        let status = shell(
            "close",
            &[
                ("SQUIDY_PID", &app["pid"].to_string()),
                ("SQUIDY_STARTED", field(app, "started")),
            ],
        )
        .await?;
        return Ok(format!("{status} {name}."));
    }
    let exe = Path::new(field(app, "exe"));
    if exe.is_absolute()
        && exe
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
        && exe.is_file()
        && !exe
            .to_string_lossy()
            .to_lowercase()
            .contains(r"\windowsapps\")
    {
        std::process::Command::new(exe)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not launch {name}: {e}"))?;
    } else if app["id"].is_string() {
        shell(
            "activate",
            &[("SQUIDY_ID", field(app, "id")), ("SQUIDY_NAME", name)],
        )
        .await?;
    } else {
        return Err("App executable unavailable.".into());
    }
    Ok(format!("Launch requested for {name}."))
}
pub async fn search(query: &str) -> Result<()> {
    let url =
        reqwest::Url::parse_with_params("https://www.bing.com/search", [("q", query)]).unwrap();
    shell("browser", &[("SQUIDY_URL", url.as_str())])
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn applications() {
        let list = vec![
            json!({"name":"Glyph","exe":"D:/Music/glyph.exe","id":"Glyph"}),
            json!({"name":"Store Player","id":"package!app"}),
        ];
        assert_eq!(resolve(&list, "glyph", false).unwrap(), list[0]);
        assert_eq!(resolve(&list, "Store Player", false).unwrap(), list[1]);
        assert!(resolve(&list, "glyph", true).is_err());
        assert!(resolve(&list, "glyph; shutdown", false).is_err());
        assert_eq!(
            parse("open it again", "close Glyph").unwrap().unwrap()["input"],
            "Glyph"
        );
        assert_eq!(
            parse("maak Visual Studio Code toe", "").unwrap().unwrap()["action"],
            "close"
        );
    }
    #[tokio::test]
    #[ignore]
    async fn installed_app() {
        let name = std::env::var("SQUIDY_TEST_APP").unwrap();
        let app = lookup(&name, false).await.unwrap();
        println!("{app}");
        if std::env::var_os("SQUIDY_TEST_LAUNCH").is_some() {
            println!("{}", perform(&app, false).await.unwrap())
        }
    }
}
