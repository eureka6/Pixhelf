@echo off
setlocal
pushd "%~dp0" || exit /b 1

set "PIXHELF_CARGO_CHANNEL="
set "PIXHELF_PINNED_RUST="
for /f "tokens=3" %%v in ('findstr /b /c:"channel = " rust-toolchain.toml') do set "PIXHELF_PINNED_RUST=%%~v"
for /f "tokens=2" %%v in ('rustup.exe run stable rustc --version 2^>nul') do if "%%v"=="%PIXHELF_PINNED_RUST%" set "PIXHELF_CARGO_CHANNEL=+stable"

rem Run Cargo on a new console without a batch job on its command stack.
set "PIXHELF_PREVIEW_WINDOW=1"
start "Pixhelf Preview" /D "%CD%" "%ComSpec%" /d /c cargo.exe %PIXHELF_CARGO_CHANNEL% xtask preview
set "PIXHELF_PREVIEW_STATUS=%ERRORLEVEL%"
popd
exit /b %PIXHELF_PREVIEW_STATUS%
