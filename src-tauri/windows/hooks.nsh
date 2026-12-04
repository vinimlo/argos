; The installer's own steps, for the current user,
; with no admin. argosd starts at logon through the window's --argosd, which opens no window and no
; console. Installing or removing over a running argosd stops it first: its sessions close, and come
; back as closed rows with "retomar". The installer carries no accounts proxy and starts none at
; logon; an install over an earlier one, which did, stops that proxy by its embedded Python's own
; path (never any other Python of his) and takes its Run key and its proxy and python folders away:
; an install of the same version runs no old uninstaller, and the new one lists neither folder.
; Both are skipped when $INSTDIR is empty, where "\proxy" would be the drive's, and each folder goes
; only with the earlier installer's own file in it (conta_proxy.py, python313._pth): he chooses the
; folder, and a python folder of his own in it stays.

!define ARGOS_RUN "Software\Microsoft\Windows\CurrentVersion\Run"

!define ARGOS_STOP_PROXY `powershell -NoProfile -NonInteractive -Command "Get-Process pythonw -ErrorAction SilentlyContinue | Where-Object { $$_.Path -like '$INSTDIR\python\*' } | Stop-Process -Force"`

!macro NSIS_HOOK_PREINSTALL
  nsExec::Exec 'taskkill /F /IM argosd.exe'
  nsExec::Exec ${ARGOS_STOP_PROXY}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "${ARGOS_RUN}" "Argos" '"$INSTDIR\argos.exe" --argosd'
  Exec '"$INSTDIR\argos.exe" --argosd'
  DeleteRegValue HKCU "${ARGOS_RUN}" "ArgosContas"
  StrCmp $INSTDIR "" +5
  IfFileExists "$INSTDIR\proxy\conta_proxy.py" 0 +2
  RMDir /r "$INSTDIR\proxy"
  IfFileExists "$INSTDIR\python\python313._pth" 0 +2
  RMDir /r "$INSTDIR\python"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegValue HKCU "${ARGOS_RUN}" "Argos"
  DeleteRegValue HKCU "${ARGOS_RUN}" "ArgosContas"
  nsExec::Exec 'taskkill /F /IM argosd.exe'
  nsExec::Exec ${ARGOS_STOP_PROXY}
  StrCmp $INSTDIR "" +5
  IfFileExists "$INSTDIR\proxy\conta_proxy.py" 0 +2
  RMDir /r "$INSTDIR\proxy"
  IfFileExists "$INSTDIR\python\python313._pth" 0 +2
  RMDir /r "$INSTDIR\python"
!macroend
