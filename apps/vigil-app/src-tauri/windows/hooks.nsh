!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\vigil-helper.exe"
    nsExec::ExecToLog '"$INSTDIR\vigil-helper.exe" stop'
    Pop $0
  ${EndIf}
  ; Version 1.0.0 was called vigil.exe
  ${If} ${FileExists} "$INSTDIR\vigil.exe"
    !insertmacro CheckIfAppIsRunning "$INSTDIR\vigil.exe" "${PRODUCTNAME}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Vigil"
  ${If} $0 == '"$INSTDIR\vigil.exe" --tray'
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Vigil" '"$INSTDIR\${MAINBINARYNAME}.exe" --tray'
  ${EndIf}
  DetailPrint "Setting up the admin helper"
  nsExec::ExecToLog '"$INSTDIR\vigil-helper.exe" install'
  Pop $0
  ${If} $0 != 0
    DetailPrint "The admin helper did not start. You can turn it on inside Vigil."
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode = 1
    nsExec::ExecToLog '"$INSTDIR\vigil-helper.exe" stop'
  ${Else}
    nsExec::ExecToLog '"$INSTDIR\vigil-helper.exe" uninstall'
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Vigil"
  ${EndIf}
  Pop $0
!macroend
