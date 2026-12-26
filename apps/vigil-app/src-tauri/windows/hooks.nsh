!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\vigil-helper.exe"
    nsExec::ExecToLog '"$INSTDIR\vigil-helper.exe" stop'
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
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
