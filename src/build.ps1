# 一键编译脚本（只依赖 Windows 自带的 .NET Framework 编译器，无需安装任何东西）
$ErrorActionPreference = 'Stop'

$src  = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = Split-Path -Parent $src
$csc  = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'

if (-not (Test-Path -LiteralPath $csc)) {
    Write-Host "找不到系统编译器：$csc" -ForegroundColor Red
    exit 1
}

Write-Host "[1/3] 生成图标 ..." -ForegroundColor Cyan
$a1 = @(
    '/nologo', '/target:exe', "/out:$src\genicon.exe",
    "$src\genicon.cs", '/r:System.Drawing.dll'
)
& $csc $a1
if ($LASTEXITCODE -ne 0) { throw "图标工具编译失败" }

& "$src\genicon.exe" "$root\launcher.ico"
if ($LASTEXITCODE -ne 0) { throw "图标生成失败" }

Write-Host "[2/3] 编译主程序 ..." -ForegroundColor Cyan

# 版本号一致性检查：程序里的 CurrentVersion 和文件属性里的 AssemblyFileVersion 必须对上
$code = Get-Content -LiteralPath "$src\Launcher.cs" -Raw -Encoding UTF8
$cur  = [regex]::Match($code, 'CurrentVersion\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"').Groups[1].Value
$fv   = [regex]::Match($code, 'AssemblyFileVersion\("([0-9]+\.[0-9]+\.[0-9.]+)"\)').Groups[1].Value
if ($cur -and $fv -and -not $fv.StartsWith("$cur.")) {
    Write-Host "版本号不一致：CurrentVersion=$cur，AssemblyFileVersion=$fv" -ForegroundColor Red
    throw "请把 Launcher.cs 里的 CurrentVersion 和 AssemblyFileVersion 改成同一版本再编译"
}
if ($cur) { Write-Host "      版本 v$cur" -ForegroundColor DarkGray }

$a2 = @(
    '/nologo', '/target:winexe', '/platform:anycpu', '/optimize+', '/codepage:65001',
    "/out:$root\Launcher.exe",
    "/win32icon:$root\launcher.ico",
    "/win32manifest:$src\app.manifest",
    '/r:System.dll', '/r:System.Core.dll', '/r:System.Drawing.dll', '/r:System.Windows.Forms.dll', '/r:Microsoft.VisualBasic.dll',
    "$src\Launcher.cs"
)
& $csc $a2
if ($LASTEXITCODE -ne 0) { throw "主程序编译失败" }

Write-Host "[3/3] 完成" -ForegroundColor Cyan
Get-Item -LiteralPath "$root\Launcher.exe" | Select-Object Name, Length, LastWriteTime | Format-List