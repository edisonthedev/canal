# Activates the project-local Rust toolchain for THIS PowerShell session only.
# Nothing is written to the registry or your user/system PATH. Close the terminal and it's gone.
# Usage:  . D:\Repositories\HeadsetBridge\env.ps1
$tc = Join-Path $PSScriptRoot 'toolchain'
$env:RUSTUP_HOME = Join-Path $tc 'rustup'
$env:CARGO_HOME  = Join-Path $tc 'cargo'
$env:PATH = (Join-Path $tc 'cargo\bin') + ';' + (Join-Path $tc 'llvm-mingw\bin') + ';' + $env:PATH
$env:CARGO_BUILD_TARGET = 'x86_64-pc-windows-gnullvm'
'Headset bridge toolchain active: ' + (& rustc --version)
