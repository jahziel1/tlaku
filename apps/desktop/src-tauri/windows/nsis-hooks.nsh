; Ganchos del instalador .exe (NSIS) de Tauri. Los usa `bundle.windows.nsis.installerHooks`.
;
; El .exe instala por usuario (%LOCALAPPDATA%\Tlaku) y el .msi por equipo, pero el .msi de Tauri
; reutiliza la carpeta del .exe: con los dos quedan dos entradas en «Aplicaciones instaladas» sobre
; los mismos archivos, y desinstalar una rompe la otra. Por eso el .exe no se instala encima de una
; instalación hecha con el .msi. El .msi tiene la regla simétrica en `wix-exe-check.wxs`.
;
; Las actualizaciones (/UPDATE, las lanza la app) siguen siempre: cortarlas dejaría sin
; actualizar a quien ya tenga las dos instalaciones.

!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode <> 1
    Push $R9
    ; El .msi es de 64 bits y escribe en la vista de 64 bits del registro; el .exe es de 32.
    SetRegView 64
    ReadRegStr $R9 HKLM "Software\${MANUFACTURER}\${PRODUCTNAME}" "InstallDir"
    SetRegView default
    ${If} $R9 != ""
      Pop $R9
      MessageBox MB_ICONSTOP|MB_OK "Tlaku ya está instalado en este equipo con el paquete .msi. Para no dejar dos instalaciones, desinstálalo primero en Configuración > Aplicaciones (tus ajustes se conservan) o actualiza con el .msi.$\r$\n$\r$\nTlaku is already installed on this computer from the .msi package. To avoid two installations, remove it first in Settings > Apps (your settings are kept), or update it with the .msi." /SD IDOK
      SetErrorLevel 3
      Quit
    ${EndIf}
    Pop $R9
  ${EndIf}
!macroend
