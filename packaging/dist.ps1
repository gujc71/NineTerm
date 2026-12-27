# dist\NineTerm 배포 폴더를 만든다: 릴리스 빌드, 라이선스 목록
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    cargo run -p xtask
    if ($LASTEXITCODE) { throw '라이선스 목록을 만들지 못했습니다.' }
    cargo build --release -p nineterm
    if ($LASTEXITCODE) { throw '빌드하지 못했습니다.' }

    $out = New-Item -ItemType Directory -Force "$root\dist\NineTerm"
    Copy-Item target\release\NineTerm.exe, LICENSE, THIRD_PARTY_LICENSES.txt $out
    Get-ChildItem $out | Select-Object Name, Length
} finally {
    Pop-Location
}
