@echo off
rem Builds and tests the driver, and puts it in package\.
rem usage: build.cmd <unpacked driver kit> <LLVM's bin folder>
rem   The driver kit is the NuGet package Microsoft.Windows.WDK.x64. The Windows SDK has to be installed too.
setlocal
if "%~2"=="" (echo usage: build.cmd ^<unpacked driver kit^> ^<LLVM's bin folder^> & exit /b 1)
set "WDK=%~f1\c"
set "LIBCLANG_PATH=%~f2"
set "Version_Number=10.0.26100.0"
if not exist "%WDK%\Include\wdf\umdf\2.15\wdf.h" (echo No driver kit in %WDK% & exit /b 1)
if not exist "%LIBCLANG_PATH%\libclang.dll" (echo No libclang.dll in %LIBCLANG_PATH% & exit /b 1)
set "PATH=%PATH%;C:\Program Files (x86)\Microsoft Visual Studio\Installer"
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "PATH=%USERPROFILE%\.cargo\bin;%LIBCLANG_PATH%;%PATH%"
cd /d "%~dp0"

rem Microsoft's build script wants the SDK and the driver kit in one folder.
set "WDKContentRoot=%~dp0target\kit"
if exist target\kit\ready goto kit_ready
for %%d in (Include Lib) do robocopy "%ProgramFiles(x86)%\Windows Kits\10\%%d\%Version_Number%" "target\kit\%%d\%Version_Number%" /e /mt /njh /njs /nfl /ndl /np >nul & if errorlevel 8 exit /b 1
for %%d in (Include Lib bin build) do robocopy "%WDK%\%%d" "target\kit\%%d" /e /mt /njh /njs /nfl /ndl /np >nul & if errorlevel 8 exit /b 1
echo ok> target\kit\ready
:kit_ready

rem The flags in .cargo\config.toml, plus one that keeps your user name out of the driver.
set "RUSTFLAGS=-C target-feature=+crt-static -C control-flow-guard=yes --remap-path-prefix=%USERPROFILE%=~"
cargo build --release --locked -p fire-remote-driver || exit /b 1
set "LIB=%LIB%;%WDKContentRoot%\Lib\wdf\umdf\x64\2.15"
cargo test --quiet --release --locked -p profiles -p umdf-filter || exit /b 1
copy /y target\release\fire_remote_driver.dll target\FireRemoteFix.dll >nul || exit /b 1
rem Microsoft's build script marks the driver as "check integrity". With that, Windows only loads it if Microsoft signed it.
editbin /nologo /integritycheck:no target\FireRemoteFix.dll || exit /b 1
dumpbin /nologo /headers target\FireRemoteFix.dll | findstr /c:"Check integrity" >nul && (echo The driver still needs Microsoft's signature & exit /b 1)

cl /nologo /W3 /O2 /EHsc /MT /std:c++17 /DUNICODE /D_UNICODE /DUMDF_VERSION_MAJOR=2 /DUMDF_VERSION_MINOR=15 /D_WIN32_WINNT=0x0A00 /wd4005 ^
  /I"%WDK%\Include\wdf\umdf\2.15" /I"%WDK%\Include\%Version_Number%\km" test\harness.cpp /Fo:target\ /Fe:target\harness.exe psapi.lib >target\harness.log || (type target\harness.log & exit /b 1)
set "H=target\harness.exe target\FireRemoteFix.dll"
%H% > target\normal.txt || (type target\normal.txt & exit /b 1)
fc /w target\normal.txt test\expected.txt >nul || (echo The driver answers differently than test\expected.txt & exit /b 1)
%H% noid > target\noid.txt || (type target\noid.txt & exit /b 1)
fc /w target\noid.txt test\expected.txt >nul || (echo The driver answers differently when Windows doesn't name the device & exit /b 1)
for %%m in (longid unknown race leak stress) do (%H% %%m > target\%%m.txt || (echo Test failed: %%m & type target\%%m.txt & exit /b 1))
copy /y target\FireRemoteFix.dll package\ >nul || exit /b 1
echo The driver passed its tests and is in driver\package.
