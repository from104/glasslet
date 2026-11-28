; Glasslet Calc installer (NSIS). Built by packaging/build.sh nsis:
;   makensis -DVERSION=0.1.0 -DBIN=glasslet-calc.exe -DROOT=<repo> -DOUT=<setup.exe> glasslet-calc.nsi
Unicode true
!include "MUI2.nsh"

Name "Glasslet Calc ${VERSION}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Glasslet"
InstallDirRegKey HKCU "Software\Glasslet" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "${ROOT}\packaging\icons\glasslet.ico"
!define MUI_UNICON "${ROOT}\packaging\icons\glasslet.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\glasslet-calc.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "English"

!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glasslet"

Section "Glasslet"
  SetOutPath "$INSTDIR"
  ; 0.2 installed glasslet.exe and Glasslet.lnk; this install replaces them.
  Delete "$INSTDIR\glasslet.exe"
  Delete "$SMPROGRAMS\Glasslet.lnk"
  File "/oname=glasslet-calc.exe" "${BIN}"
  File "/oname=glasslet.ico" "${ROOT}\packaging\icons\glasslet.ico"
  File "/oname=LICENSE.txt" "${ROOT}\LICENSE"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Glasslet Calc.lnk" "$INSTDIR\glasslet-calc.exe" "" "$INSTDIR\glasslet.ico"
  WriteRegStr HKCU "Software\Glasslet" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "Glasslet Calc"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "Publisher" "Seo Kihyun"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\glasslet.ico"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\Glasslet Calc.lnk"
  Delete "$INSTDIR\glasslet-calc.exe"
  Delete "$INSTDIR\glasslet.ico"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINST}"
  DeleteRegKey HKCU "Software\Glasslet"
SectionEnd
