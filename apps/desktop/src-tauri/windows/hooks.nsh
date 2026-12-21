; Everything besides the app that can be running from the install folder, and so can't be replaced or deleted.
; The app has to close first, as it starts glassdeckd again whenever that stops.
!macro StopGlassdeck
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"

  !insertmacro RestartManager_StartSession $R0
  ${If} $R0 == ""
    Abort "Windows couldn't check whether Glassdeck is running. Restart the PC and try again."
  ${EndIf}
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\glassdeckd.exe"
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\glassdeck.exe"
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\glassdeck-shaderc.exe"
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\luau-lsp.exe"
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\slangd.exe"
  System::Call 'RSTRTMGR::RmShutdown(p R0, i ${RmForceShutdown}, p 0) i .r0'
  !insertmacro RestartManager_EndSession $R0
  ${If} $0 <> 0
    Abort "Glassdeck is still running in the background and couldn't be closed (error $0). Restart the PC and try again."
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro StopGlassdeck
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro StopGlassdeck
!macroend
