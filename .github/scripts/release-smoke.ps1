param(
    [Parameter(Mandatory)][string]$Target,
    [switch]$Inspect
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

if ($Inspect) {
    $video = ffprobe -v error -count_frames -show_streams -of json smoke/clip.mp4 | ConvertFrom-Json
    $stream = $video.streams[0]
    $codec = $stream.codec_name
    if ($video.streams.Count -ne 1 -or $stream.codec_type -ne 'video' -or
        $codec -cnotin @('h264', 'mpeg4') -or $stream.width -ne 1280 -or $stream.height -ne 720 -or
        $stream.avg_frame_rate -ne '30/1' -or $stream.nb_read_frames -ne '30') {
        throw "Unexpected MP4 from ${Target}: $($video | ConvertTo-Json -Depth 5 -Compress)"
    }

    $image = ffprobe -v error -count_frames -show_streams -of json smoke/preview.png | ConvertFrom-Json
    $stream = $image.streams[0]
    if ($image.streams.Count -ne 1 -or $stream.codec_name -ne 'png' -or
        $stream.width -ne 1280 -or $stream.height -ne 720 -or $stream.nb_read_frames -ne '1') {
        throw "Unexpected PNG from ${Target}: $($image | ConvertTo-Json -Depth 5 -Compress)"
    }

    Write-Output "$Target rendered one second of silent 720p MP4 ($codec) at 30 fps and a 720p PNG."
    exit 0
}

$archives = @(Get-ChildItem -LiteralPath dist -File -Filter "sandvis-$Target-v*" |
    Where-Object { $_.Name -match '\.(zip|tar\.gz)$' })
if ($archives.Count -ne 1) { throw "Expected one release archive for $Target" }
$archive = $archives[0]
$checksum = Get-Content -LiteralPath "$($archive.FullName).sha256" -Raw
$hash = (Get-FileHash -LiteralPath $archive.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
if ($checksum.TrimEnd() -cne "$hash  $($archive.Name)") {
    throw "Checksum mismatch for $($archive.Name)"
}

$directory = (New-Item -ItemType Directory -Path smoke).FullName
if ($IsWindows) {
    Expand-Archive -LiteralPath $archive.FullName -DestinationPath $directory
} else {
    tar -xzf $archive.FullName -C $directory
}
$name = $archive.Name -replace '\.(zip|tar\.gz)$', ''
$binary = if ($IsWindows) { 'sandvis.exe' } else { 'sandvis' }
$executable = Join-Path $directory "$name/$binary"

if ($IsLinux) {
    $linked = ldd $executable
    $linked | Write-Output
    if ($linked -match 'not found') { throw 'Missing shared libraries' }
} elseif ($IsMacOS) {
    otool -L $executable
    otool -l $executable | Select-String -Pattern 'LC_BUILD_VERSION|LC_VERSION_MIN_MACOSX' -Context 0,4
} elseif (Get-Command llvm-objdump -ErrorAction SilentlyContinue) {
    llvm-objdump -p $executable | Select-String -SimpleMatch 'DLL Name:'
}
& $executable --version

$readme = Get-Content -LiteralPath README.md -Encoding utf8 -Raw
$score = [regex]::Match($readme, '(?ms)^## Quick start\r?\n.*?^\x60{3}yaml\r?\n(.*?)^\x60{3}').Groups[1].Value
if (-not $score) { throw 'README quick start score is missing' }
Set-Content -LiteralPath smoke/score.yaml -Value $score -Encoding utf8
& $executable render smoke/score.yaml --end 1 --resolution 1280x720 --fps 30 -o smoke/clip.mp4
& $executable preview smoke/score.yaml --at 0.75 --resolution 1280x720 --show-tempo --show-unit --show-progress-bar -o smoke/preview.png
