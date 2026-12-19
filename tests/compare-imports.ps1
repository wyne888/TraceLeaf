#requires -Version 7
# Read only. -Binary accepts a real EXE/DLL or an installed application's folder.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [string]$Exe=(Join-Path $PSScriptRoot '..\traceleaf.exe'),
    [string]$Dumpbin
)
$ErrorActionPreference='Stop'
$Exe=(Resolve-Path -LiteralPath $Exe).ProviderPath
if (!$Dumpbin) {
    $Dumpbin=(Get-Command dumpbin.exe -ErrorAction SilentlyContinue).Source
    if (!$Dumpbin) {
        $finder=Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
        if (Test-Path -LiteralPath $finder){
            $Dumpbin= & $finder -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe' | Select-Object -First 1
        }
    }
}
if (!$Dumpbin){throw 'DUMPBIN not found. Pass -Dumpbin with the path from the MSVC tools.'}
$base=Get-Item -LiteralPath $Binary
if ($base.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Use a local path without links.'}
$files=if($base.PSIsContainer){
    Get-ChildItem -LiteralPath $base.FullName -File -Force |
        Where-Object {$_.Extension -in '.dll','.exe' -and !($_.Attributes -band [IO.FileAttributes]::ReparsePoint)} |
        Sort-Object Name
}else{$base}
if (!$files){throw 'No EXE or DLL found in this directory.'}
$version=& $Exe --version
if ($LASTEXITCODE){throw 'Could not read TraceLeaf version.'}
Write-Host "TraceLeaf $version | SHA-256 $((Get-FileHash -LiteralPath $Exe).Hash)"
$failed=0
foreach($f in $files){
    $kind=''
    $expected=@{direct=@();delayed=@()}
    $rows= & $Dumpbin /nologo /dependents $f.FullName
    $baselineOK=$LASTEXITCODE -eq 0
    foreach($line in $rows){
        if($line -match '^  Image has the following (delay load )?dependencies:'){
            $kind=if($Matches[1]){'delayed'}else{'direct'}
        }elseif($line -match '^  Summary'){break}
        elseif($kind -and $line -match '^    (\S.*)$'){
            $expected[$kind]+=$Matches[1].Trim().ToLowerInvariant()
        }
    }
    if(!$baselineOK -or !$kind){
        $failed++
        Write-Warning "$($f.Name) could not be verified. Check DUMPBIN and its output language."
        continue
    }
    $raw= & $Exe file $f.FullName --json
    if ($LASTEXITCODE){$failed++;Write-Warning "TraceLeaf failed for $($f.Name)";continue}
    $r=$raw|ConvertFrom-Json -AsHashtable
    if (!$r.native -or $r.native.error){$failed++;Write-Warning "Unreadable imports for $($f.Name)";continue}
    foreach($k in 'direct','delayed'){
        $ref=@($expected[$k]|Sort-Object -Unique)
        $obs=@($r.native[$k]|Sort-Object -Unique)
        $miss=@($ref|Where-Object {$_ -notin $obs})
        $extra=@($obs|Where-Object {$_ -notin $ref})
        if($miss.Count -or $extra.Count){$failed++}
        [pscustomobject]@{
            File=$f.Name;Kind=$k;Expected=$ref.Count;Found=$obs.Count
            Missing=($miss -join ', ');Extra=($extra -join ', ')
        }
    }
}
if ($failed){throw "$failed mismatched or unverified checks. Inspect the rows and warnings."}
