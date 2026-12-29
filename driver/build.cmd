@echo off
rem usage: build.cmd <folder with the unpacked driver kit's "c" directory>
setlocal
set "K=%~1\c"
set "PATH=%PATH%;C:\Program Files (x86)\Microsoft Visual Studio\Installer"
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
cd /d "%~dp0"
cl /nologo /W4 /WX /O2 /GS /guard:cf /MT /DUNICODE /D_UNICODE /DUMDF_VERSION_MAJOR=2 /DUMDF_VERSION_MINOR=15 /D_WIN32_WINNT=0x0A00 ^
  /I"%K%\Include\wdf\umdf\2.15" /I"%K%\Include\10.0.26100.0\km" /wd4201 /wd4324 /c FireRemoteFix.c || exit /b 1
link /nologo /DLL /OUT:FireRemoteFix.dll /guard:cf /NXCOMPAT /DYNAMICBASE FireRemoteFix.obj "%K%\Lib\wdf\umdf\x64\2.15\WdfDriverStubUm.lib" ntdll.lib kernel32.lib || exit /b 1
cl /nologo /W4 /O2 test_fix.c /wd4996 || exit /b 1
dumpbin /nologo /exports /dependents FireRemoteFix.dll | findstr /i "Fx dll"
