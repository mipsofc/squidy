# Fixed script. All variable input is data from the environment, never script text.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$mode = $env:SQUIDY_OPERATION
if ($mode -eq 'close') {
    $p = Get-Process -Id ([int]$env:SQUIDY_PID)
    if ($p.StartTime.Ticks.ToString() -ne $env:SQUIDY_STARTED -or !$p.MainWindowHandle.ToInt64()) { throw 'Window changed. Try again.' }
    if (!$p.CloseMainWindow()) { throw 'The application declined the close request.' }
    if ($p.WaitForExit(900)) { 'Closed' } else { 'Close requested. Check for unsaved work in' }
    exit
}
if ($mode -eq 'browser') {
    Start-Process -FilePath $env:SQUIDY_URL
    exit
}
$shell = New-Object -ComObject Shell.Application
$apps = $shell.Namespace('shell:AppsFolder').Items()
if ($mode -eq 'activate') {
    foreach ($app in $apps) {
        if ($app.Path -ceq $env:SQUIDY_ID -and $app.Name -ceq $env:SQUIDY_NAME) {
            $app.InvokeVerb()
            exit
        }
    }
    throw 'This application is no longer registered.'
}
$entries = @(
    foreach ($app in $apps) {
        $target = $app.ExtendedProperty('System.Link.TargetParsingPath')
        [pscustomobject]@{name=$app.Name; id=$app.Path; exe=[string]$target}
    }
    foreach ($root in 'HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths','HKLM:\Software\Microsoft\Windows\CurrentVersion\App Paths') {
        foreach ($key in (Get-ChildItem -LiteralPath $root -ErrorAction SilentlyContinue)) {
            $exe = ([string]$key.GetValue('')).Trim('"')
            if ($exe -match '^[A-Za-z]:\\.*\.exe$' -and [IO.File]::Exists($exe)) {
                [pscustomobject]@{name=[IO.Path]::GetFileNameWithoutExtension($key.PSChildName);exe=$exe}
            }
        }
    }
    foreach ($p in (Get-Process | Where-Object { $_.MainWindowHandle -ne 0 })) {
        try {
            [pscustomobject]@{name=$p.ProcessName;title=$p.MainWindowTitle;product=$p.Product;exe=$p.Path;pid=$p.Id;started=$p.StartTime.Ticks.ToString()}
        } catch { continue }
    }
)
ConvertTo-Json -InputObject $entries -Compress
