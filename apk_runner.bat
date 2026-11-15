@echo off
set "JAVA_HOME=C:\Program Files\Microsoft\jdk-17.0.21.21-hotspot"
set "ANDROID_HOME=C:\android-sdk"
set "ANDROID_NDK_ROOT=C:\android-sdk\android-ndk-r26d"
set "PATH=C:\Users\Elang\Documents\hiress projek\w64devkit\bin;C:\Users\Elang\.cargo\bin;%JAVA_HOME%\bin;%PATH%"
cd /d "C:\Users\Elang\Documents\hiress projek\NotMusic"
cargo apk %*
