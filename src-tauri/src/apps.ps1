# Fixed script. All variable input is data from the environment, never script text.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$mode = $env:SQUIDY_OPERATION
if ($mode -eq 'open') {
    Invoke-Item -LiteralPath $env:SQUIDY_PATH
    exit
}
if ($mode -in 'close','controls','press','fill') {
    $p = Get-Process -Id ([int]$env:SQUIDY_PID)
    if ($p.SessionId -ne (Get-Process -Id $PID).SessionId -or $p.MainWindowHandle.ToInt64().ToString() -ne $env:SQUIDY_WINDOW) { throw 'Window changed. Try again.' }
    if ($p.StartTime.Ticks.ToString() -ne $env:SQUIDY_STARTED -or !$p.MainWindowHandle.ToInt64()) { throw 'Window changed. Try again.' }
    if ($mode -ne 'close') {
        Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
        $root = [System.Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle)
        $walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
        $queue = New-Object System.Collections.Queue
        $queue.Enqueue($root)
        $items = @()
        $visited = 0
        while ($queue.Count -and $visited -lt 800 -and $items.Count -lt 100) {
            $element = $queue.Dequeue()
            $visited++
            $info = $element.Current
            if ($info.IsPassword) { continue }
            if (!$info.IsOffscreen -and $info.IsEnabled) {
                $invoke = $null
                $value = $null
                $press = $element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$invoke)
                $fill = $info.ControlType -eq [System.Windows.Automation.ControlType]::Edit -and $element.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$value) -and !$value.Current.IsReadOnly
                if ($press -or $fill) {
                    $id = $element.GetRuntimeId() -join ','
                    $name = [string]$info.Name
                    if ($name.Length -gt 80) { $name = $name.Substring(0,80) }
                    if ($mode -eq 'controls') {
                        $items += [pscustomobject]@{key=$id; name=$name; type=$info.ControlType.ProgrammaticName.Substring(12); press=$press; fill=$fill}
                    } elseif ($id -ceq $env:SQUIDY_CONTROL -and $name -ceq [string]$env:SQUIDY_LABEL) {
                        if ($mode -eq 'press' -and $press) {
                            $invoke.Invoke()
                            'Invoked. Inspect the window again to verify the result.'
                            exit
                        }
                        if ($mode -eq 'fill' -and $fill) {
                            $value.SetValue([string]$env:SQUIDY_TEXT)
                            if ($value.Current.Value -cne [string]$env:SQUIDY_TEXT) { throw 'Could not verify the new value.' }
                            'Field updated and verified.'
                            exit
                        }
                    }
                }
            }
            $child = $walker.GetFirstChild($element)
            while ($null -ne $child -and ($queue.Count + $visited) -lt 800) {
                $queue.Enqueue($child)
                $child = $walker.GetNextSibling($child)
            }
        }
        if ($mode -ne 'controls') { throw 'Control changed. Inspect the window again.' }
        ConvertTo-Json -InputObject $items -Compress
        exit
    }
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
    $session = (Get-Process -Id $PID).SessionId
    foreach ($p in (Get-Process | Where-Object { $_.SessionId -eq $session -and $_.MainWindowHandle -ne 0 })) {
        try {
            [pscustomobject]@{name=$p.ProcessName;title=$p.MainWindowTitle;product=$p.Product;exe=$p.Path;pid=$p.Id;started=$p.StartTime.Ticks.ToString();window=$p.MainWindowHandle.ToInt64().ToString()}
        } catch { continue }
    }
)
ConvertTo-Json -InputObject $entries -Compress
