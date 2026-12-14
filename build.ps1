param([Parameter(Mandatory)][string]$Qt,[Parameter(Mandatory)][string]$Gcc,[switch]$TestOnly)
$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
$env:DBD_WINDRES=(Resolve-Path "$gcc/windres.exe").Path
$env:Path="$gcc;$pwd\local;$env:Path"
New-Item -ItemType Directory -Force local/assets,local/config,local/platforms | Out-Null
Copy-Item native/campfire.png,native/oak.png local/assets -Force
foreach ($dll in 'Qt6Core','Qt6Gui','Qt6Widgets') { Copy-Item "$qt/bin/$dll.dll" local -Force }
foreach ($dll in 'libwinpthread-1','libstdc++-6','libgcc_s_seh-1') { Copy-Item "$gcc/$dll.dll" local -Force }
Copy-Item "$qt/plugins/platforms/qwindows.dll" local/platforms -Force
if (!(Test-Path local/libdbdqt.dll.a) -or !(Test-Path local/dbdqt.dll) -or (Get-ChildItem native/*.hpp,native/*.cpp | Where-Object LastWriteTime -gt (Get-Item local/dbdqt.dll).LastWriteTime)) {
 & "$gcc\g++.exe" -std=c++17 -O2 -shared native/qt.cpp "-I$qt/include" "-I$qt/include/QtGui" "-I$qt/include/QtWidgets" "-I$qt/include/QtCore" "-L$qt/lib" -lQt6Widgets -lQt6Gui -lQt6Core -o local/dbdqt.dll "-Wl,--out-implib,local/libdbdqt.dll.a"
 if ($LASTEXITCODE) {throw 'Qt bridge failed'}
}
$sysroot=rustc --print sysroot
$lld=Get-ChildItem "$sysroot/lib/rustlib" -Filter ld.lld.exe -Recurse | Select-Object -First 1
if (!$lld) {throw 'Install the Rust llvm-tools component first'}
$env:Path="$($lld.DirectoryName);$env:Path"
cargo test --locked --release --features migration --bin companion
if ($LASTEXITCODE) {throw 'Tests failed'}
if ($TestOnly) {return}
cargo rustc --locked --release --features migration --bin companion -- '-Clink-arg=-fuse-ld=lld'
if ($LASTEXITCODE) {throw 'Rust build failed'}

$ErrorActionPreference='Stop'
$out='target/migration'
New-Item -ItemType Directory -Force $out | Out-Null
$files='companion.exe dbdqt.dll Qt6Core.dll Qt6Gui.dll Qt6Widgets.dll libgcc_s_seh-1.dll libstdc++-6.dll libwinpthread-1.dll platforms/qwindows.dll assets/campfire.png assets/oak.png'.Split(' ')
$components=[ordered]@{}
$patchDir=New-Item -ItemType Directory -Force "$out/components"
$lines=foreach($name in $files) {
    $source=if($name -eq 'companion.exe'){"target/release/$name"}else{"local/$name"}
    $hash=(Get-FileHash $source).Hash.ToLowerInvariant()
    $components[$name]=$hash
    $asset="patch-"+$name.Replace('/','-')+".zip"
    Compress-Archive -LiteralPath $source -DestinationPath "$patchDir/$asset" -Force
    '("'+$name+'",include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/'+$source+'")),"'+$hash+'"),'
}
$tag=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes(($lines -join "\n")))).Substring(0,20)
@("const TAG:&str=""$tag"";",'const FILES:&[(&str,&[u8],&str)]=&[',$lines,'];') | ForEach-Object { $_ } | Set-Content "$out/payload.rs" -Encoding utf8NoBOM
cargo rustc --locked --release --features bootstrap --bin bootstrap -- '-Clink-arg=-fuse-ld=lld'
if ($LASTEXITCODE) {throw 'Launcher build failed'}
$version=[ordered]@{version='Beta 2.75';runtime='rust-qt6';packaging='bootstrap-v1';changelog='New animated forest and campfire, improved variant cycling, in-place component updates and timers that stop when disabled. From 2.62 or 2.63, close the app after downloading and copy DBDCompanionOverlay.exe and version.json from the new folder into your original folder once.'}
$updater=@{repository='Werdtuy/DBD_MAP_Overlay';release_tag='latest-beta';manifest_asset='update_manifest.json';package_asset='DBDCompanionOverlay.zip';github_token=''}
$stage=New-Item -ItemType Directory "$out/$([guid]::NewGuid())"
Copy-Item target/release/bootstrap.exe "$stage/DBDCompanionOverlay.exe"
foreach ($file in 'license_config.json','streak_config.json') {
    $cfg=Get-Content "local/$file" -Raw | ConvertFrom-Json
    $cfg | Select-Object version,nonce,ciphertext,signature | ConvertTo-Json | Set-Content "$stage/$file" -Encoding utf8NoBOM
}
$updater | ConvertTo-Json | Set-Content "$stage/updater_config.json" -Encoding utf8NoBOM
$version | ConvertTo-Json | Set-Content "$stage/version.json" -Encoding utf8NoBOM
Compress-Archive "$stage/*" "$out/DBDCompanionOverlay.zip" -Force
$version.components=$components
$version.sha256=(Get-FileHash "$out/DBDCompanionOverlay.zip").Hash.ToLowerInvariant()
$version | ConvertTo-Json | Set-Content "$out/update_manifest.json" -Encoding utf8NoBOM
