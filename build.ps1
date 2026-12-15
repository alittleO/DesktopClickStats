[CmdletBinding()]
param(
    [switch]$Test,
    [switch]$DesktopTest,
    [switch]$Preview,
    [switch]$Package,
    [string]$MinGW
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# 使用系统自带的 .NET Framework 编译器，支持带空格和中文的检出路径。
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (!(Test-Path -LiteralPath $compiler)) { throw '需要 Windows x64 和 .NET Framework 4.8。' }
$output = Join-Path $PSScriptRoot 'artifacts'
$exe = Join-Path $output 'DesktopClickStats.exe'
$panel = Join-Path $output 'DesktopClickStats.Panel.exe'
$icon = Join-Path $PSScriptRoot 'assets\stats.ico'
$flags = @('/nologo', '/platform:x64', '/optimize+', '/warn:4', '/warnaserror+',
    '/r:System.Drawing.dll', '/r:System.Windows.Forms.dll', '/r:System.Web.Extensions.dll')
$source = @(Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'src') -File -Filter '*.cs' |
    Sort-Object Name | Select-Object -ExpandProperty FullName)
[IO.Directory]::CreateDirectory($output) | Out-Null
& $compiler @flags /target:winexe "/win32icon:$icon" "/out:$panel" @source
if ($LASTEXITCODE -ne 0) { throw '编译失败' }

# 支持本地 MSYS2 UCRT64 和 Windows 构建机上的独立 MinGW-w64 工具链。
if (!$MinGW) {
    foreach ($dir in @('C:\msys64\ucrt64\bin', 'C:\mingw64\bin')) {
        if (Test-Path -LiteralPath (Join-Path $dir 'g++.exe')) { $MinGW = $dir; break }
    }
}
if (!$MinGW) { $MinGW = (Get-Command g++.exe -ErrorAction Stop).Source | Split-Path }
$cc = Join-Path $MinGW 'g++.exe'
$windres = Join-Path $MinGW 'windres.exe'
$common = @('-std=c++17', '-D_WIN32_WINNT=0x0A00', '-DNOMINMAX', '-municode', '-Os', '-static',
    '-s', '-fno-exceptions', '-fno-rtti', '-Wall', '-Wextra', '-Werror', '-finput-charset=UTF-8')
$libs = @('-loleacc', '-loleaut32', '-lole32', '-lshell32', '-luuid', '-luser32', '-ladvapi32')
$nativeTests = Join-Path $output 'NativeTests.exe'
$originalPath = $env:Path
# MinGW 的资源编译器会再启动预处理器，始终使用相对路径以兼容中文检出目录。
Push-Location -LiteralPath $PSScriptRoot
try {
    $env:Path = "$MinGW;$originalPath"
    if ((& $cc -dumpmachine) -ne 'x86_64-w64-mingw32') { throw '请使用 x64 MinGW-w64。' }
    $resource = 'artifacts/stats.o'
    & $windres -I assets src/Stats.rc -O coff -o $resource
    if ($LASTEXITCODE -ne 0) { throw '图标资源编译失败' }
    & $cc @common -mwindows src/Tray.cpp $resource -o artifacts/DesktopClickStats.exe @libs
    if ($LASTEXITCODE -ne 0) { throw '托盘编译失败' }
    if ($Test -or $Package -or $DesktopTest) {
        & $cc @common -mconsole tests/NativeTests.cpp -o artifacts/NativeTests.exe @libs
        if ($LASTEXITCODE -ne 0) { throw '原生测试程序编译失败' }
    }
} finally {
    $env:Path = $originalPath
    Pop-Location
}
Write-Host "构建成功  $exe  $panel"

function Invoke-CheckProgram([string]$Name, [string[]]$Options) {
    $program = Join-Path $output "$Name.exe"
    $entry = Join-Path $PSScriptRoot "tests\$Name.cs"
    & $compiler @flags /target:exe "/main:$Name" "/out:$program" @source $entry
    if ($LASTEXITCODE -ne 0) { throw "$Name 编译失败" }
    & $program @Options
    if ($LASTEXITCODE -ne 0) { throw "$Name 运行失败" }
}

if ($Test -or $Package) { Invoke-CheckProgram 'Tests' @() }
if ($DesktopTest) {
    & $nativeTests --desktop
    if ($LASTEXITCODE -ne 0) { throw '真实桌面检查失败' }
}
if ($Preview) {
    Invoke-CheckProgram 'Preview' @($exe, (Join-Path $PSScriptRoot 'docs\dashboard.png'))
}

if ($Package) {
    # 发布内容使用白名单，避免混入开发文件、统计数据和测试产物。
    if (!(Test-Path -LiteralPath (Join-Path $PSScriptRoot 'LICENSE') -PathType Leaf)) {
        throw '发布包需要仓库根目录中的 LICENSE 文件。'
    }
    $version = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
    if ($version -ne (Get-Item -LiteralPath $panel).VersionInfo.ProductVersion) { throw '两个组件的版本不匹配' }
    $dist = Join-Path $PSScriptRoot 'dist'
    [IO.Directory]::CreateDirectory($dist) | Out-Null
    $archive = Join-Path $dist "DesktopClickStats-v$version-win-x64.zip"
    $inputs = @($exe, $panel, (Join-Path $PSScriptRoot 'LICENSE'), (Join-Path $PSScriptRoot 'docs\使用说明.txt'))
    Compress-Archive -LiteralPath $inputs -DestinationPath $archive -Force
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $([IO.Path]::GetFileName($archive))" | Set-Content -LiteralPath "$archive.sha256" -Encoding ASCII
    Write-Host "便携包  $archive"
}
