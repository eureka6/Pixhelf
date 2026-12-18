@echo off
setlocal
pushd "%~dp0" || exit /b 1
call :launch "%~1" 9>".pixhelf-preview.lock"
set "status=%errorlevel%"
if not "%status%"=="0" pause
popd
exit /b %status%

:launch
if not exist "frontend\node_modules\.bin\vite.cmd" (
    call npm.cmd --prefix frontend ci --no-audit --no-fund || exit /b 1
)
cargo.exe build --release --locked --target-dir target || exit /b 1

if not exist ".pixhelf-preview\gallery\" mkdir ".pixhelf-preview\gallery" || exit /b 1
set "PIXHELF_AUTH_ENABLED=true"
set "PIXHELF_AUTH_PASSWORD_HASH="
set "PIXHELF_AUTH_PASSWORD_HASH_FILE="
set "PIXHELF_PUBLIC_URL="
set "PIXHELF_TRUSTED_PROXIES="

rem Keep initial administrator setup on this machine. Restart to allow LAN access.
set "hostIP=127.0.0.1"
if exist ".pixhelf-preview\cache\auth\account.json" set "hostIP=0.0.0.0"
set "port=3002"
for /f %%p in ('powershell.exe -NoProfile -Command "$s=[Net.Sockets.TcpListener]::new([ipaddress]'%hostIP%',3002); try {$s.Start()} catch {$s=[Net.Sockets.TcpListener]::new([ipaddress]'%hostIP%',0); $s.Start()}; $s.LocalEndpoint.Port; $s.Stop()"') do set "port=%%p"
echo Pixhelf Release - http://127.0.0.1:%port%/
if /i not "%~1"=="--no-open" start "" /b powershell.exe -NoProfile -Command "for ($i=0; $i -lt 50; $i++) {try {$c=[Net.Sockets.TcpClient]::new('127.0.0.1',%port%); $c.Dispose(); Start-Process 'http://127.0.0.1:%port%/'; break} catch {Start-Sleep -Milliseconds 100}}"
"target\release\pixhelf.exe" --listen "%hostIP%:%port%" --gallery-dir ".pixhelf-preview\gallery" --cache-dir ".pixhelf-preview\cache"
exit /b %errorlevel%
