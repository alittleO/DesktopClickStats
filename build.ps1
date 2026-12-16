[CmdletBinding()]
param([switch]$Test, [switch]$DesktopTest, [switch]$Package)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$originalPath = $env:Path
$originalFlags = $env:CARGO_ENCODED_RUSTFLAGS

function Invoke-RustBuild {
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "Cargo 执行失败，退出码 $LASTEXITCODE" }
}

Push-Location -LiteralPath $PSScriptRoot
try {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        $env:Path = "$HOME\.cargo\bin;" + $env:Path
    }
    # 清除可执行文件中的本机编译路径，静态链接运行库。
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        '-C', 'target-feature=+crt-static',
        "--remap-path-prefix=$HOME=/build/home",
        "--remap-path-prefix=$PSScriptRoot=/project"
    ) -join [char]31
    if ($Test -or $Package) { Invoke-RustBuild test --release --locked }
    if ($DesktopTest) { Invoke-RustBuild test --release --locked live_desktop '--' --ignored --nocapture }
    Invoke-RustBuild build --release --locked
    $meta = (Invoke-RustBuild metadata --locked --format-version 1 | Out-String | ConvertFrom-Json)
    $project = $meta.packages | Where-Object { $_.name -eq 'desktop-click-stats' }
    $version = $project.version
    $name = "DesktopClickStats-v$version-win-x64"
    $out = Join-Path $PSScriptRoot 'artifacts'
    [void][IO.Directory]::CreateDirectory($out)
    $exe = Join-Path $out 'DesktopClickStats.exe'
    Copy-Item -LiteralPath (Join-Path $meta.target_directory 'release\DesktopClickStats.exe') -Destination $exe -Force
    if ((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -ne $version) { throw '请同步资源和清单版本号。' }
    Write-Host "构建成功  $exe"
    if ($Package) {
        # 只将明确指定的文件加入压缩包，排除数据库、旧版二进制和本机配置。
        $notices = [Text.StringBuilder]::new()
        foreach ($pkg in ($meta.packages | Sort-Object name,version)) {
            if ($pkg.id -eq $project.id) { continue }
            $dir = Split-Path -Parent $pkg.manifest_path
            if ($pkg.license -notmatch '\bMIT\b') { throw "请核对 $($pkg.name) 的分发许可" }
            $licenses = @('LICENSE-MIT')
            if ($pkg.license -match 'Unicode-3.0') { $licenses += 'LICENSE-UNICODE' }
            foreach ($file in $licenses) {
                [void]$notices.AppendLine("$($pkg.name) $($pkg.version)  $file")
                [void]$notices.AppendLine([IO.File]::ReadAllText((Join-Path $dir $file)))
            }
        }
        $noticePath = Join-Path $out 'THIRD-PARTY-NOTICES.txt'
        [IO.File]::WriteAllText($noticePath, $notices.ToString(), [Text.UTF8Encoding]::new($false))
        $dist = Join-Path $PSScriptRoot 'dist'
        [void][IO.Directory]::CreateDirectory($dist)
        $zip = Join-Path $dist "$name.zip"
        Compress-Archive -LiteralPath @($exe, $noticePath, "$PSScriptRoot\LICENSE", "$PSScriptRoot\docs\使用说明.txt") -DestinationPath $zip -Force
        $sha = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        [IO.File]::WriteAllText("$zip.sha256", "$sha  $name.zip" + [Environment]::NewLine, [Text.Encoding]::ASCII)
        Write-Host "$zip  $sha"
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $originalFlags
    $env:Path = $originalPath
    Pop-Location
}
