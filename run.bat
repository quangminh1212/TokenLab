@echo off
setlocal
set "ROOT=%~dp0"
where cargo >nul 2>&1
if errorlevel 1 (
  echo [ERROR] Rust ^(cargo^) not found.
  exit /b 1
)
if not exist "%ROOT%web\dist\index.html" (
  where npm >nul 2>&1
  if errorlevel 1 (
    echo [ERROR] web\dist is missing and npm ^(Node 22^) was not found.
    exit /b 1
  )
  echo Building the web UI...
  pushd "%ROOT%web"
  call npm ci
  if errorlevel 1 ( popd & exit /b 1 )
  call npm run build
  if errorlevel 1 ( popd & exit /b 1 )
  popd
)
cd /d "%ROOT%rust"
echo === TokenLab ^(Rust^) === http://127.0.0.1:3737
cargo run --release -- serve %*
exit /b %errorlevel%
