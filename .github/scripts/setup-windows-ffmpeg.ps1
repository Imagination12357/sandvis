param([switch]$Build)

$ErrorActionPreference = 'Stop'

$release = 'https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-26-12-56'
$file = 'ffmpeg-n9.0.2-982-g836df4e858-win64-gpl-shared-9.0.zip'
$archive = Join-Path $env:RUNNER_TEMP $file
$directory = Join-Path $env:RUNNER_TEMP 'sandvis-ffmpeg'
Invoke-WebRequest -Uri "$release/$file" -OutFile $archive
Expand-Archive -LiteralPath $archive -DestinationPath $directory
$sdk = (Get-ChildItem -LiteralPath $directory -Directory | Select-Object -First 1).FullName
$bin = Join-Path $sdk 'bin'
if (-not (Test-Path -LiteralPath (Join-Path $bin 'ffprobe.exe') -PathType Leaf)) {
    throw 'FFmpeg archive is missing ffprobe.exe'
}
Add-Content -LiteralPath $env:GITHUB_PATH -Value $bin -Encoding utf8

if ($Build) {
    $llvm = Join-Path $env:ProgramFiles 'LLVM/bin'
    if (-not (Test-Path -LiteralPath (Join-Path $llvm 'libclang.dll') -PathType Leaf)) {
        throw 'The Windows runner is missing LLVM libclang.dll'
    }
    Add-Content -LiteralPath $env:GITHUB_ENV -Value @("FFMPEG_DIR=$sdk", "LIBCLANG_PATH=$llvm") -Encoding utf8
}
