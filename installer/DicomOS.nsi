Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "x64.nsh"
!define EXE "DICOMcraft-Ortho.exe"
!define VERB "SeonJinYoon.DicomOS.Analyze"
!define LABEL "정형외과 DICOM분석"
!ifdef TESTID
  !define ROOT "Software\DicomOSSetupTest\${TESTID}"
  InstallDir "${STAGE}\${TESTID}"
!else
  !define ROOT "Software"
  InstallDir "$LOCALAPPDATA\Programs\DicomOS"
!endif
!define REMOVE "${ROOT}\Microsoft\Windows\CurrentVersion\Uninstall\SeonJinYoon.DicomOS"
Name "DICOMcraft Ortho"
OutFile "${OUTPUT}"
BrandingText "DICOMcraft Ortho ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1042 "ProductName" "DICOMcraft Ortho"
VIAddVersionKey /LANG=1042 "CompanyName" "Seon-Jin Yoon"
VIAddVersionKey /LANG=1042 "FileDescription" "DICOMcraft Ortho 설치 프로그램"
VIAddVersionKey /LANG=1042 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1042 "LegalCopyright" "© Seon-Jin Yoon"
!define MUI_ICON "app.ico"
!define MUI_UNICON "app.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "DICOMcraft Ortho 설치"
!define MUI_WELCOMEPAGE_TEXT "현재 Windows 계정에 무료 정형외과 영상 뷰어를 설치합니다.$\r$\n$\r$\n폴더와 .dcm 파일의 우클릭 메뉴에 ‘${LABEL}’을 추가합니다. 기존 기본 앱은 유지됩니다.$\r$\n$\r$\n업데이트 전에는 작업을 저장하고 DICOMcraft Ortho를 닫아 주세요.$\r$\n$\r$\n의료기기 인증 및 임상 검증을 거치지 않았습니다."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${STAGE}\LICENSE.txt"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Korean"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "64비트 Windows가 필요합니다." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  !ifndef TESTID
    ReadRegStr $0 HKCU "Software\DICOMcraft\Ortho" "MsiPath"
    ${If} $0 != ""
      MessageBox MB_ICONSTOP "MSI 버전이 설치되어 있습니다. DICOMcraft-Ortho.msi로 업데이트하세요." /SD IDOK
      Abort
    ${EndIf}
  !endif
FunctionEnd

!macro RegisterMenu suffix args
  WriteRegStr HKCU "${ROOT}\Classes\${suffix}\shell\${VERB}" "" "${LABEL}"
  WriteRegStr HKCU "${ROOT}\Classes\${suffix}\shell\${VERB}" "Icon" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${ROOT}\Classes\${suffix}\shell\${VERB}" "MultiSelectModel" "Document"
  WriteRegStr HKCU "${ROOT}\Classes\${suffix}\shell\${VERB}\command" "" '"$INSTDIR\${EXE}" ${args}'
!macroend

Section
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  SetOverwrite on
  ClearErrors
  File "${STAGE}\${EXE}"
  File "${STAGE}\LICENSE.txt"
  File "${STAGE}\THIRD-PARTY.txt"
  File "${STAGE}\HIP-FORMAT.md"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors failed
  WriteRegStr HKCU "${REMOVE}" "DisplayName" "DICOMcraft Ortho"
  WriteRegStr HKCU "${REMOVE}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${REMOVE}" "Publisher" "Seon-Jin Yoon"
  WriteRegStr HKCU "${REMOVE}" "DisplayIcon" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${REMOVE}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REMOVE}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${REMOVE}" "NoModify" 1
  WriteRegDWORD HKCU "${REMOVE}" "NoRepair" 1
  !insertmacro RegisterMenu "Directory" '"%1"'
  !insertmacro RegisterMenu "Directory\Background" '"%V"'
  !insertmacro RegisterMenu "SystemFileAssociations\.dcm" '--folder-of "%1"'
  !ifndef TESTID
    CreateShortcut "$SMPROGRAMS\DICOMcraft Ortho.lnk" "$INSTDIR\${EXE}"
    IfErrors failed
    IfFileExists "$SMPROGRAMS\DICOM OS.lnk" 0 +2
      Delete "$SMPROGRAMS\DICOM OS.lnk"
  !endif
  IfErrors failed
  ; The previous version used the same private install directory.
  Delete "$INSTDIR\dicom-os.exe"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  Goto done
  failed:
    MessageBox MB_ICONSTOP "설치하지 못했습니다. 뷰어를 닫고 다시 시도하세요." /SD IDOK
    SetErrorLevel 1
    Abort
  done:
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\${EXE}"
  IfErrors 0 +4
    MessageBox MB_ICONSTOP "DICOMcraft Ortho를 닫은 후 다시 제거하세요." /SD IDOK
    SetErrorLevel 1
    Abort
  DeleteRegKey HKCU "${ROOT}\Classes\Directory\shell\${VERB}"
  DeleteRegKey HKCU "${ROOT}\Classes\Directory\Background\shell\${VERB}"
  DeleteRegKey HKCU "${ROOT}\Classes\SystemFileAssociations\.dcm\shell\${VERB}"
  DeleteRegKey HKCU "${REMOVE}"
  !ifndef TESTID
    Delete "$SMPROGRAMS\DICOMcraft Ortho.lnk"
  !endif
  Delete "$INSTDIR\dicom-os.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY.txt"
  Delete "$INSTDIR\HIP-FORMAT.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
