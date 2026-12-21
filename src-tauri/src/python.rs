//! Validated Python tools. The agent chooses them like any other tool.
use crate::{file_tools, Result, Value};
use regex::Regex;

pub fn script(action: &Value) -> Result<String> {
    let input = action["input"].as_str().ok_or("Missing input")?;
    if action["action"] == "pip" {
        if !Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9._-]*$")
            .unwrap()
            .is_match(input)
        {
            return Err("Provide one package name".into());
        }
        return Ok(format!("{PYTHON}\n{}", install_script(input)));
    }
    let path = file_tools::path_for(input)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Missing filename")?;
    if !Regex::new(r"^[a-zA-Z0-9_-]+\.py$").unwrap().is_match(name) {
        return Err("Provide a simple .py filename".into());
    }
    let folder = path.parent().ok_or("Missing folder")?.display().to_string();
    if folder.contains(['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}']) {
        return Err("Unsupported folder quotes".into());
    }
    let code = source(action["content"].as_str().ok_or("Missing source")?)?;
    if blocking_callback(code) {
        return Err("Blocking tkinter loop. Schedule one tick at a time.".into());
    }
    Ok(create_script(
        &format!("'{}'", folder.replace('\'', "''")),
        name,
        code,
        false,
    ))
}
const PYTHON: &str = r#"$python = (Get-Command py.exe,python.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
if (!$python) { throw 'Python was not found on PATH.' }
$env:PYTHONSAFEPATH = '1'
$env:PYTHONUTF8 = '1'
$python = & $python -c 'import sys; print(sys.executable)'
if ($LASTEXITCODE -or !$python) { throw 'Python could not start.' }
$python"#;

fn install_script(package: &str) -> String {
    if package.eq_ignore_ascii_case("pygame") {
        return r#"$env:PYGAME_HIDE_SUPPORT_PROMPT = '1'
& $python -c 'import importlib.util, sys; sys.exit(importlib.util.find_spec(\"pygame\") is None)'
if ($LASTEXITCODE) {
    & $python -m pip install --no-input --only-binary=:all: pygame
    if ($LASTEXITCODE) {
        Write-Output 'Trying the compatible pygame-ce package instead.'
        & $python -m pip install --no-input --only-binary=:all: pygame-ce
        if ($LASTEXITCODE) { throw 'Could not install pygame or pygame-ce.' }
    }
}
& $python -c 'import pygame; print(pygame.version.ver, pygame.__file__)'
if ($LASTEXITCODE) { throw 'pygame import failed.' }"#
            .into();
    }
    format!("& $python -m pip install --no-input '{package}'\nif ($LASTEXITCODE) {{ throw 'pip install failed.' }}\n& $python -m pip show '{package}'")
}

fn source(raw: &str) -> Result<&str> {
    let raw = raw.trim();
    let fence = "\x60\x60\x60";
    let code = if raw.starts_with(fence) {
        raw.split_once('\n')
            .and_then(|(_, rest)| rest.strip_suffix(fence))
            .ok_or("Incomplete code block.")?
            .trim_end()
    } else {
        raw
    };
    // PowerShell also treats typographic single quotes as delimiters.
    if code.is_empty()
        || code.contains(fence)
        || code.split(['\n', '\r']).any(|line| {
            line.trim_start()
                .strip_prefix(['\'', '‘', '’', '‚', '‛'])
                .is_some_and(|s| s.starts_with('@'))
        })
    {
        return Err("Could not safely embed this source in PowerShell.".into());
    }
    Ok(code)
}

// Inspect scopes without executing generated code. Catch helpers reading names
// that exist only inside main().
const CHECK: &str = r#"& $python -I -S -c @'
import ast, builtins, os, symtable
code = os.environ['SQUIDY_SOURCE']
compile(code, 'program.py', 'exec')
tree = ast.parse(code)
if not any(isinstance(n, (ast.Call, ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)) for n in ast.walk(tree)):
    raise ValueError('Code check: missing a runnable program')
table = symtable.symtable(code, 'program.py', 'exec')
# The normal interpreter loads site. This isolated check disables it with -S.
known = set(dir(builtins)) | {'__file__', '__cached__', '__annotations__', 'quit', 'exit', 'help'}
known.update(s.get_name() for s in table.get_symbols() if s.is_assigned() or s.is_imported() or s.is_namespace())
def check(scope):
    for s in scope.get_symbols():
        if s.is_referenced() and s.is_global() and s.get_name() not in known:
            raise ValueError(f'Code check: undefined {s.get_name()} in {scope.get_name()}. Pass it explicitly.')
    for child in scope.get_children():
        check(child)
if not any(isinstance(n, ast.alias) and n.name == '*' for n in ast.walk(tree)):
    check(table)
'@
if ($LASTEXITCODE) { throw 'Source failed Python checks.' }"#;

fn create_script(folder: &str, name: &str, code: &str, install: bool) -> String {
    let dependencies = if install && uses_pygame(code) {
        install_script("pygame")
    } else if uses_pygame(code) {
        r#"$env:PYGAME_HIDE_SUPPORT_PROMPT = '1'
& $python -c 'import importlib.util; print(\"pygame available\" if importlib.util.find_spec(\"pygame\") else \"pygame missing\")'"#.into()
    } else {
        String::new()
    };
    format!(
        r#"{PYTHON}
$path = Join-Path {folder} '{name}'
if (Test-Path -LiteralPath $path) {{ throw "Already exists: $path" }}
$env:SQUIDY_SOURCE = @'
{code}
'@
{CHECK}
{dependencies}
$bytes = [Text.Encoding]::UTF8.GetBytes($env:SQUIDY_SOURCE + [Environment]::NewLine)
$file = [IO.File]::Open($path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
try {{ $file.Write($bytes, 0, $bytes.Length) }} finally {{ $file.Dispose() }}
if ((Get-Item -LiteralPath $path).Length -ne $bytes.Length) {{ throw 'Incomplete file write.' }}
$path"#
    )
}

fn blocking_callback(code: &str) -> bool {
    if !code.contains("tkinter") {
        return false;
    }
    // Only flag a callback scheduled inside the loop. A separate loop may
    // legitimately search for a random free cell and break when it finds one.
    let mut loop_indent = None;
    for line in code.lines().filter(|s| !s.trim().is_empty()) {
        let indent = line.len() - line.trim_start().len();
        if loop_indent.is_some_and(|level| indent <= level) {
            loop_indent = None;
        }
        if line.trim() == "while True:" {
            loop_indent = Some(indent);
        }
        if loop_indent.is_some() && line.contains(".after(") {
            return true;
        }
    }
    false
}

fn uses_pygame(code: &str) -> bool {
    Regex::new(r"(?m)^\s*(?:import|from)\s+pygame\b")
        .unwrap()
        .is_match(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks;

    #[test]
    fn rejects_invalid_source() {
        assert!(blocking_callback(
            "import tkinter\nwhile True:\n    root.after(100, tick)"
        ));
        assert!(!blocking_callback(
            "import tkinter\nwhile True:\n    break\nroot.after(100, tick)"
        ));
        assert!(source("x=1\n'@; Write-Output 1").is_err());
        assert!(source("x=1\r’@").is_err());
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires Python"]
    async fn code_checks() {
        let dir = tempfile::tempdir().unwrap();
        let folder = format!("'{}'", dir.path().display().to_string().replace('\'', "''"));
        for code in [
            "def f():\n    print(missing)",
            "def main():\n    screen = 0\ndef draw():\n    print(screen)",
        ] {
            let result = tasks::execute(&create_script(&folder, "test.py", code, false))
                .await
                .unwrap();
            assert!(
                result["stderr"]
                    .as_str()
                    .unwrap()
                    .contains("Code check: undefined"),
                "{result}"
            );
            assert!(!dir.path().join("test.py").exists());
        }
        let result = tasks::execute(&create_script(
            &folder,
            "test.py",
            "print('hello')\nquit()",
            false,
        ))
        .await
        .unwrap();
        assert_eq!(result["exit"], 0, "{result}");
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires Python and downloads a wheel into a temporary environment"]
    async fn isolated_install() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().display().to_string().replace('\'', "''");
        let setup = format!(
            "{PYTHON}\n& $python -m venv '{root}\\env'\nif ($LASTEXITCODE) {{throw 'venv failed'}}"
        );
        let result = tasks::execute(&setup).await.unwrap();
        assert_eq!(result["exit"], 0, "{result}");
        let script = create_script(
            &format!("'{root}'"),
            "check.py",
            "import pygame\nprint('lêer')",
            true,
        )
        .replace(
            PYTHON,
            &format!("$python = '{root}\\env\\Scripts\\python.exe'"),
        );
        let result = tasks::execute(&script).await.unwrap();
        println!("{result}");
        assert_eq!(result["exit"], 0);
        assert!(std::fs::read_to_string(dir.path().join("check.py"))
            .unwrap()
            .contains("lêer"));
        assert_ne!(tasks::execute(&script).await.unwrap()["exit"], 0);
    }
}
