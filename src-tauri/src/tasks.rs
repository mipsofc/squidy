use crate::{json, Result, Value};
use std::time::Duration;

pub(super) fn validate(script: &str) -> Result<()> {
    if script.trim().is_empty() || script.len() > 12000 ||
        script.chars().any(|c| (c.is_control() && !matches!(c,'\n'|'\r'|'\t'))
            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'..='\u{200f}'|'\u{feff}')) {
        return Err("Cannot safely display this step.".into());
    }
    Ok(())
}

pub(super) fn planning_error(input: &str, failed: bool) -> Option<&'static str> {
    if regex::Regex::new(
        r"(?i)[\\/](?:users[\\/](?:your[ _-]?(?:user[ _-]?)?name|<[^>]+>|user[ _-]?name)|path[\\/]to)[\\/]",
    )
    .unwrap()
    .is_match(input)
    {
        return Some("Placeholder user path. Use $HOME or the supplied known folder variables.");
    }
    if failed
        && regex::Regex::new(r"(?i)^\s*(?:write-output|write-host|echo)\s+['\x22][^;\r\n]*$")
            .unwrap()
            .is_match(input)
    {
        return Some("Printing a message cannot correct a failure. Diagnose or fix it, or finish with the blocker.");
    }
    None
}

#[cfg(windows)]
pub(super) async fn read_output(
    mut pipe: impl tokio::io::AsyncRead + Unpin,
) -> std::io::Result<String> {
    use tokio::io::AsyncReadExt;
    const LIMIT: usize = 3000;
    let mut bytes = Vec::new();
    let mut buf = [0; 4096];
    let mut truncated = false;
    loop {
        let n = pipe.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        let keep = n.min(LIMIT - bytes.len());
        bytes.extend_from_slice(&buf[..keep]);
        truncated |= keep < n;
    }
    let mut text = String::from_utf8_lossy(&bytes).trim().to_string();
    if truncated {
        text.push_str("\n[output truncated]");
    }
    Ok(text)
}

#[cfg(windows)]
pub(super) async fn execute(script: &str) -> Result<Value> {
    use std::process::Stdio;
    let exe =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows unavailable")?)
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    // Pass the approved text verbatim, independent of Windows command-line quoting.
    let mut command = tokio::process::Command::new(exe);
    for folder in [
        "Downloads",
        "Desktop",
        "Documents",
        "Pictures",
        "Music",
        "Videos",
    ] {
        command.env(
            format!("SQUIDY_{folder}"),
            crate::actions::known_folder(folder).unwrap_or_default(),
        );
    }
    let mut child = command
        .creation_flags(0x08000000)
        .kill_on_drop(true)
        .current_dir(dirs::home_dir().ok_or("Home folder unavailable")?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("SQUIDY_STEP", script)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"
            [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
            $ErrorActionPreference = 'Stop'
            foreach ($folder in 'Downloads','Desktop','Documents','Pictures','Music','Videos') {
                Set-Variable -Name $folder -Value ([Environment]::GetEnvironmentVariable("SQUIDY_$folder"))
            }
            $step = [scriptblock]::Create($env:SQUIDY_STEP)
            Remove-Item Env:SQUIDY_STEP
            & $step
            if ($LASTEXITCODE) { exit $LASTEXITCODE }
        "#,
        ])
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let (status, stdout, stderr) = tokio::time::timeout(Duration::from_secs(180), async {
        tokio::try_join!(child.wait(), read_output(stdout), read_output(stderr))
    })
    .await
    .map_err(|_| "PowerShell timed out. Check for partial changes before retrying.")?
    .map_err(|e| e.to_string())?;
    Ok(json!({"exit":status.code(),"stdout":stdout,"stderr":stderr}))
}

#[cfg(not(windows))]
pub(super) async fn execute(_: &str) -> Result<Value> {
    Err("Computer tasks require Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_guesses_and_fake_recovery() {
        assert!(
            planning_error(r"New-Item C:\Users\YourUsername\Desktop\remake.txt", false).is_some()
        );
        assert!(planning_error("Write-Output 'Failed to create the file.'", true).is_some());
        assert!(planning_error("Get-ChildItem -LiteralPath $Downloads", true).is_none());
    }

    #[test]
    fn only_displayable_commands() {
        assert!(validate("Write-Output 'lêer'\nGet-Date").is_ok());
        for s in [
            "",
            " \n",
            "Get-Date\0",
            "write \u{202e}hello",
            &"x".repeat(12001),
        ] {
            assert!(validate(s).is_err());
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn create_rename_and_read_file() {
        let dir = std::env::temp_dir().join(format!("Squidy-task-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.to_string_lossy().replace('\'', "''");
        let result = execute(&format!(
            r#"
            $file = Join-Path '{path}' 'before.txt'
            Set-Content -LiteralPath $file -Value 'Squidy test'
            Rename-Item -LiteralPath $file -NewName 'after.txt'
            Get-Content -LiteralPath (Join-Path '{path}' 'after.txt')
        "#
        ))
        .await
        .unwrap();
        assert_eq!(result["exit"], 0, "{result}");
        assert_eq!(result["stdout"], "Squidy test");
        assert!(!dir.join("before.txt").exists());
        std::fs::remove_file(dir.join("after.txt")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn script_results() {
        let result = execute("$s = 'lêer \"test\"'\nWrite-Output $s")
            .await
            .unwrap();
        assert_eq!(result["exit"], 0);
        assert_eq!(result["stdout"], "lêer \"test\"");
        let failure = execute("throw 'fixture error'").await.unwrap();
        assert_ne!(failure["exit"], 0);
        assert!(failure["stderr"]
            .as_str()
            .unwrap()
            .contains("fixture error"));
        let long = execute("'a' * 9000").await.unwrap();
        assert!(long["stdout"]
            .as_str()
            .unwrap()
            .ends_with("[output truncated]"));
    }
}
