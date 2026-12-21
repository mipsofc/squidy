use crate::{json, Result, Value};
use std::path::Path;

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

// Prefer an exact stable name when both stable and preview builds are installed.
fn variant(display: &str, wanted: &str) -> bool {
    let lower = display.to_lowercase();
    ["nightly", "beta", "preview", "insiders", "dev"]
        .iter()
        .any(|tag| {
            lower
                .strip_suffix(&format!(" ({tag})"))
                .or_else(|| lower.strip_suffix(&format!(" {tag}")))
                .is_some_and(|base| key(base) == wanted)
        })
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
        let mut rank = if wanted == "terminal" {
            match (close, key(display).as_str()) {
                (
                    true,
                    "windowsterminal" | "terminal" | "conhost" | "openconsole" | "powershell"
                    | "pwsh" | "cmd",
                ) => 0,
                (false, "windowsterminal" | "terminal") => 0,
                (false, "windowspowershell") => 1,
                (false, "commandprompt") => 2,
                _ => continue,
            }
        } else if key(display) == wanted {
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
        } else if variant(display, &wanted) {
            2
        } else if wanted.len() >= 3 && display.split_whitespace().any(|w| key(w) == wanted) {
            3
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
    let mut selected = app.clone();
    if close && wanted == "terminal" {
        selected["name"] = json!("Terminal");
    }
    Ok(selected)
}

async fn inventory() -> Result<Vec<Value>> {
    serde_json::from_str(&shell("inventory", &[]).await?)
        .map_err(|_| "Cannot read the Windows app list.".into())
}
pub async fn lookup(name: &str, close: bool) -> Result<Value> {
    resolve(&inventory().await?, name, close)
}

pub const TOOLS: [&str; 7] = [
    "windows",
    "apps",
    "launch_app",
    "close_window",
    "controls",
    "press",
    "fill",
];
// Keep process identities and UI Automation handles on this PC, scoped to this task.
#[derive(Default)]
pub struct Desktop {
    targets: std::collections::HashMap<String, Value>,
    next: usize,
}

impl Desktop {
    pub(super) fn list(
        &mut self,
        kind: &str,
        items: Vec<Value>,
        filter: &str,
        parent: Option<&Value>,
    ) -> String {
        let mut lines = String::new();
        let query = key(filter);
        self.targets
            .retain(|id, _| !id.starts_with(kind) && !(kind == "W" && id.starts_with('C')));
        for mut target in items {
            let running = target["pid"].is_number();
            if kind == "A" && running || kind == "W" && !running {
                continue;
            }
            if kind == "W" && key(field(&target, "name")) == "squidy" {
                continue;
            }
            let mut label = format!("{} {}", field(&target, "name"), field(&target, "title"));
            if let Some(window) = parent {
                label = format!(
                    "{} {} {} {}",
                    field(&target, "type"),
                    field(&target, "name"),
                    if target["press"] == true { "press" } else { "" },
                    if target["fill"] == true { "fill" } else { "" }
                );
                target["parent"] = window.clone();
            }
            if query != "*" && !key(&label).contains(&query) {
                continue;
            }
            if lines.len() + label.len() > 2900 {
                lines.push_str("[Partial list. Narrow the search.]");
                break;
            }
            self.next += 1;
            let id = format!("{kind}{}", self.next);
            lines.push_str(&format!(
                "{id} {}\n",
                label.trim().replace(['\r', '\n'], " ")
            ));
            self.targets.insert(id, target);
        }
        if lines.is_empty() {
            "No matches. Try a broader search or another tool.".into()
        } else {
            lines
        }
    }

    pub fn preview(&self, action: &Value) -> Result<String> {
        let mut preview = action.clone();
        if let Some(target) = self.targets.get(field(action, "input")) {
            let window = if target["parent"].is_object() {
                &target["parent"]
            } else {
                target
            };
            preview["target"] = json!({"app":window["name"],"window":window["title"],"control":target["name"],"path":window["exe"]});
        }
        serde_json::to_string_pretty(&preview).map_err(|e| e.to_string())
    }

    pub async fn run(&mut self, action: &Value) -> Result<String> {
        let kind = field(action, "action");
        let input = field(action, "input");
        if matches!(kind, "windows" | "apps") {
            return Ok(self.list(
                if kind == "windows" { "W" } else { "A" },
                inventory().await?,
                input,
                None,
            ));
        }
        let prefix = match kind {
            "launch_app" => 'A',
            "controls" | "close_window" => 'W',
            "press" | "fill" => 'C',
            _ => return Err("Unknown desktop tool.".into()),
        };
        let target = self
            .targets
            .get(input)
            .filter(|_| input.starts_with(prefix))
            .cloned()
            .ok_or("Unknown or stale ID. List the available targets again.")?;
        if matches!(kind, "launch_app" | "close_window") {
            let close = kind == "close_window";
            let selected = resolve(std::slice::from_ref(&target), field(&target, "name"), close)?;
            return perform(&selected, close).await;
        }
        let window = if prefix == 'C' {
            &target["parent"]
        } else {
            &target
        };
        if kind == "fill" && !action["content"].is_string() {
            return Err("Supply content for fill.".into());
        }
        let result = shell(
            kind,
            &[
                ("SQUIDY_PID", &window["pid"].to_string()),
                ("SQUIDY_STARTED", field(window, "started")),
                ("SQUIDY_WINDOW", field(window, "window")),
                ("SQUIDY_CONTROL", field(&target, "key")),
                ("SQUIDY_LABEL", field(&target, "name")),
                ("SQUIDY_TEXT", field(action, "content")),
            ],
        )
        .await?;
        if kind == "controls" {
            let controls =
                serde_json::from_str(&result).map_err(|_| "Cannot read window controls.")?;
            return Ok(self.list("C", controls, "*", Some(window)));
        }
        self.targets.retain(|id, _| !id.starts_with('C'));
        Ok(result)
    }
}
pub async fn perform(app: &Value, close: bool) -> Result<String> {
    let name = field(app, "name");
    if close {
        let status = shell(
            "close",
            &[
                ("SQUIDY_PID", &app["pid"].to_string()),
                ("SQUIDY_STARTED", field(app, "started")),
                ("SQUIDY_WINDOW", field(app, "window")),
            ],
        )
        .await?;
        return Ok(format!("{status} {name}."));
    }
    if matches!(key(name).as_str(), "windowspowershell" | "commandprompt") && app["id"].is_string()
    {
        shell(
            "activate",
            &[("SQUIDY_ID", field(app, "id")), ("SQUIDY_NAME", name)],
        )
        .await?;
        return Ok(format!("Launch requested for {name}."));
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
pub async fn open_path(path: &str) -> Result<String> {
    if !Path::new(path).exists() {
        return Err(format!("No longer available: {path}"));
    }
    shell("open", &[("SQUIDY_PATH", path)]).await?;
    Ok(format!("Requested Windows to open \x60{path}\x60."))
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
    #[tokio::test]
    async fn desktop_ids_are_scoped_and_invalidated() {
        let mut d = Desktop::default();
        let app = json!({"name":"Example Suite","id":"example"});
        let win = json!({"name":"Example","title":"draft 7","pid":777});
        let rows = vec![app, win.clone()];
        assert_eq!(
            d.list("A", rows.clone(), "suite", None),
            "A1 Example Suite\n"
        );
        assert_eq!(d.list("W", rows, "*", None), "W2 Example draft 7\n");
        let c = json!({"name":"Export","type":"Button","press":true,"key":"test"});
        assert!(d
            .list("C", vec![c], "*", Some(&win))
            .contains("C3 Button Export press"));
        let press = json!({"action":"press","input":"C3"});
        assert!(d.preview(&press).unwrap().contains("draft 7"));
        assert!(d
            .run(&json!({"action":"close_window","input":"A1"}))
            .await
            .is_err());
        d.list("W", vec![], "*", None);
        assert!(d.run(&press).await.is_err());
        assert!(d
            .run(&json!({"action":"controls","input":"W2"}))
            .await
            .is_err());
    }

    #[tokio::test]
    #[ignore = "requires a visible Squidy window"]
    async fn inspect_squidy_controls() {
        let app = inventory()
            .await
            .unwrap()
            .into_iter()
            .find(|a| {
                a["pid"].is_number()
                    && matches!(key(field(a, "name")).as_str(), "squidyfilecheck" | "squidy")
            })
            .unwrap();
        let mut desktop = Desktop::default();
        desktop.targets.insert("W1".into(), app);
        let controls = desktop
            .run(&json!({"action":"controls","input":"W1"}))
            .await
            .unwrap();
        assert!(controls.contains("press"), "No accessible buttons");
    }
    #[test]
    fn terminal_commands() {
        let ps = json!({"name":"Windows PowerShell","id":"ps"});
        let wt = json!({"name":"Terminal","id":"wt"});
        assert_eq!(resolve(&[ps.clone()], "terminal", false).unwrap(), ps);
        assert_eq!(resolve(&[ps, wt.clone()], "terminal", false).unwrap(), wt);
        let console = json!({"name":"conhost","pid":23,"title":"Windows PowerShell"});
        let modern = json!({"name":"WindowsTerminal","pid":42,"title":"cmd"});
        assert_eq!(
            resolve(&[console.clone()], "terminal", true).unwrap()["pid"],
            23
        );
        assert_eq!(
            resolve(&[modern.clone()], "terminal", true).unwrap()["pid"],
            42
        );
        assert!(resolve(&[console, modern], "terminal", true).is_err());
        assert!(resolve(&[], "terminal", true).is_err());
    }
    #[test]
    fn release_channels() {
        let nightly = json!({"name":"T3 Code (Nightly)","id":"t3"});
        let stable = json!({"name":"T3 Code","id":"stable"});
        let beta = json!({"name":"T3 Code Beta","id":"beta"});
        assert_eq!(
            resolve(std::slice::from_ref(&nightly), "t3code", false).unwrap(),
            nightly
        );
        assert!(resolve(&[nightly.clone(), beta], "T3 Code", false).is_err());
        assert_eq!(
            resolve(&[nightly, stable.clone()], "t3code", false).unwrap(),
            stable
        );
    }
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
