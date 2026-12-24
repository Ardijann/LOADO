; Before LOADO's files are removed, LOADO takes itself out of the settings of
; AI programs, the PATH and the autostart. After an update the new version
; adds them again (see restore_integrations).
!macro NSIS_HOOK_PREUNINSTALL
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
  ${AndIf} $UpdateMode <> 1
    nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --cleanup'
    Pop $0
  ${EndIf}
!macroend

; Up to 2.0 yt-dlp was a single file.
!macro NSIS_HOOK_POSTINSTALL
  Delete "$INSTDIR\binaries\yt-dlp.exe"
!macroend
