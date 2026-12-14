@echo off
rem GNU toolchain: MSVC here lacks the Windows SDK import libraries.
set PATH=C:\Strawberry\c\bin;%USERPROFILE%\.cargo\bin;%PATH%
cd /d "C:\Work Related\WeWorkRem\Hack\own"
cargo +stable-x86_64-pc-windows-gnu %*
