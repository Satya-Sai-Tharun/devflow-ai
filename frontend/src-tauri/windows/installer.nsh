; Offers the `devflow` command on the PATH. A silent install changes nothing.
!macro NSIS_HOOK_POSTINSTALL
  MessageBox MB_YESNO|MB_ICONQUESTION "Add the devflow command to your PATH, so a terminal finds it?" /SD IDNO IDNO devflow_path_done
  nsExec::Exec 'powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\path.ps1" -Dir "$INSTDIR"'
  Pop $0
  StrCmp $0 "0" devflow_path_done
  MessageBox MB_OK|MB_ICONEXCLAMATION "The PATH was not changed. devflow.exe is in $INSTDIR." /SD IDOK
  devflow_path_done:
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\path.ps1" -Dir "$INSTDIR" -Remove'
  Pop $0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  MessageBox MB_OK "Your projects, tasks and settings stay in $LOCALAPPDATA\DevFlow. Delete that folder to remove them." /SD IDOK
!macroend
