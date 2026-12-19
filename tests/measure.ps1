#requires -Version 7
# Time actual, already installed software. No generated corpus or permanent scan database.
param(
    [string]$Exe=(Join-Path $PSScriptRoot '..\traceleaf.exe'),
    [Parameter(Mandatory)][string]$Directory,
    [int]$Runs=5,
    [ValidateSet('project','workspace')][string]$Scope='project'
)
$ErrorActionPreference='Stop'
$Exe=(Resolve-Path -LiteralPath $Exe).Path
$Directory=(Resolve-Path -LiteralPath $Directory).Path
foreach ($mode in 'exact','fast') {
    for ($i=1; $i -le $Runs; $i++){
        $p=[Diagnostics.Process]::new()
        $p.StartInfo.FileName=$Exe
        $p.StartInfo.UseShellExecute=$false
        $p.StartInfo.CreateNoWindow=$true
        foreach ($s in $Scope,$Directory,'--json'){$p.StartInfo.ArgumentList.Add($s)}
        if ($mode -eq 'fast'){$p.StartInfo.ArgumentList.Add('--fast')}
        $p.StartInfo.RedirectStandardOutput=$true
        $p.StartInfo.StandardOutputEncoding=[Text.Encoding]::UTF8
        $peak=0L
        $watch=[Diagnostics.Stopwatch]::StartNew()
        $null=$p.Start()
        $read=$p.StandardOutput.ReadToEndAsync()
        while (!$p.WaitForExit(5)){
            try { $p.Refresh(); $peak=[math]::Max($peak,$p.PeakWorkingSet64) }catch [System.InvalidOperationException] { break }
        }
        $p.WaitForExit()
        $watch.Stop()
        $raw=$read.GetAwaiter().GetResult()
        if($p.ExitCode -ne 0){throw "TraceLeaf returned $($p.ExitCode)"}
        $r=$raw|ConvertFrom-Json -AsHashtable
        $rows=if ($Scope -eq 'workspace') {$r.reports} else {$r}
        [pscustomobject]@{
            Mode=$mode;Run=$i;ElapsedMs=$watch.ElapsedMilliseconds;ScanMs=$r.ms
            PeakSample=$peak;JsonBytes=[Text.Encoding]::UTF8.GetByteCount($raw)
            Files=($rows|ForEach-Object {$_.space.files}|Measure-Object -Sum).Sum
            Bytes=($rows|ForEach-Object {$_.space.path_bytes}|Measure-Object -Sum).Sum
            Warnings=($rows|ForEach-Object {$_.warnings}|Measure-Object -Sum).Sum
            RegistrySkips=$r.registry_skips
        }
        $p.Dispose()
    }
}
