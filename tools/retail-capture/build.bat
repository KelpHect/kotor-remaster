@echo off
rem Builds the retail capture mod (32-bit, like swkotor.exe) into %1 (default: .\out), separate from the engine build.
rem One compiler process at a time, below-normal priority. Needs the VS 2022 Build Tools x86 environment.
setlocal
set HERE=%~dp0
set OUT=%~1
if "%OUT%"=="" set OUT=%HERE%out
if not exist "%OUT%" mkdir "%OUT%"
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars32.bat" >nul || exit /b 1
set CF=/nologo /O2 /EHsc /std:c++17 /W3 /MT /D_CRT_SECURE_NO_WARNINGS
del "%OUT%\retailcap.dll" "%OUT%\retailcap_launch.exe" "%OUT%\campath_export.exe" 2>nul
start "" /belownormal /b /wait cl %CF% /LD "%HERE%retailcap.cpp" /Fo"%OUT%\\" /Fe"%OUT%\retailcap.dll" /link opengl32.lib user32.lib gdi32.lib || exit /b 1
if not exist "%OUT%\retailcap.dll" exit /b 1
start "" /belownormal /b /wait cl %CF% "%HERE%launch.cpp" /Fo"%OUT%\\" /Fe"%OUT%\retailcap_launch.exe" || exit /b 1
if not exist "%OUT%\retailcap_launch.exe" exit /b 1
start "" /belownormal /b /wait cl %CF% /I"%HERE%..\..\engine\src" "%HERE%campath_export.cpp" "%HERE%..\..\engine\src\app\Cinema.cpp" /Fo"%OUT%\\" /Fe"%OUT%\campath_export.exe" || exit /b 1
if not exist "%OUT%\campath_export.exe" exit /b 1
echo built: %OUT%
