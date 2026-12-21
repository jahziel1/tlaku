# Reproduce en un runner de Windows cómo pasa Tlaku de una versión vieja a una nueva.
# Lo usa `.github/workflows/actualizar-windows.yml`; un caso por llamada.
#
# Salvo `exe-sobre-msi`, todos parten de la versión vieja instalada con su .exe y abierta.
#
#   actualizador     Lanza el .exe nuevo con los argumentos del actualizador (`/P /UPDATE`) y
#                    cierra la app vieja en el acto, como hace el plugin.
#   app-colgada      Igual, pero la app vieja sigue abierta (como si se hubiera colgado).
#   exe-a-mano       Abre el .exe nuevo sin argumentos (doble clic) con la app vieja abierta.
#   msi-sobre-exe    Instala el .msi nuevo: no debe dejar una segunda instalación.
#   exe-sobre-msi    En un equipo limpio instala el .msi nuevo y luego el .exe nuevo: tampoco.
#   doble-actualiza  Arma el estado doble (.exe viejo + .msi «doble») y comprueba que la app se
#                    sigue actualizando: el programa de la carpeta es el del .msi, así que el
#                    actualizador usa el .msi. (El .exe con /UPDATE no aplica aquí: Tauri intenta
#                    migrar desinstalando el .msi con `msiexec /x` sin modo silencioso, que pide
#                    confirmación.)
#   limpieza         En el estado doble: qué pasa al desinstalar solo la entrada vieja y cómo
#                    dejar una sola instalación sin perder los ajustes.
#
# Deja capturas, registros y un resumen en Markdown en $OutDir. Sale con 1 si algo falló.

param(
    [Parameter(Mandatory)]
    [ValidateSet('actualizador', 'app-colgada', 'exe-a-mano', 'msi-sobre-exe', 'exe-sobre-msi', 'doble-actualiza', 'limpieza')]
    [string] $Case,
    [Parameter(Mandatory)] [string] $OldSetup,
    [Parameter(Mandatory)] [string] $DoubleMsi,
    [Parameter(Mandatory)] [string] $NewSetup,
    [Parameter(Mandatory)] [string] $NewMsi,
    [Parameter(Mandatory)] [string] $OutDir,
    [int] $TimeoutSec = 300
)

$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

$problems = New-Object System.Collections.Generic.List[string]
$notes = New-Object System.Collections.Generic.List[string]
$newVersion = (Split-Path $NewSetup -Leaf) -replace '^Tlaku_', '' -replace '_x64-setup\.exe$', ''

function Save-Screen([string] $name) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $bmp.Save((Join-Path $OutDir "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
}

# Entradas de «Aplicaciones instaladas» que se llaman Tlaku, por usuario (.exe) y por equipo (.msi).
function Get-Installs {
    $roots = @(
        'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
    )
    foreach ($r in $roots) {
        Get-ItemProperty $r -ErrorAction SilentlyContinue |
            Where-Object { $_.DisplayName -like 'Tlaku*' } |
            ForEach-Object {
                [pscustomobject]@{
                    Scope    = if ($r -like 'HKCU*') { 'usuario' } else { 'equipo' }
                    Name     = $_.DisplayName
                    Version  = $_.DisplayVersion
                    Location = $_.InstallLocation
                    Icon     = $_.DisplayIcon
                    Key      = $_.PSChildName
                    Uninst   = $_.UninstallString
                }
            }
    }
}

function Describe([object[]] $list) {
    if (-not $list) { return 'ninguna' }
    ($list | ForEach-Object { "$($_.Scope) $($_.Version)" }) -join ', '
}

function Get-TlakuProcesses {
    Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -like 'tlaku*' }
}

# Ventanas visibles de un proceso y de sus hijos (título de la ventana principal).
function Get-WindowTitles([int] $procId) {
    $ids = @($procId) + @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$procId" | ForEach-Object ProcessId)
    $ids | ForEach-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue } |
        Where-Object { $_.MainWindowTitle } |
        ForEach-Object { "$($_.ProcessName): «$($_.MainWindowTitle)»" }
}

# Corre un instalador y espera; devuelve si terminó, el código y los segundos.
function Invoke-Installer([string] $file, [string[]] $arguments, [int] $sec = $TimeoutSec) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $p = if ($arguments) { Start-Process -FilePath $file -ArgumentList $arguments -PassThru } else { Start-Process -FilePath $file -PassThru }
    $done = $p.WaitForExit($sec * 1000)
    $r = [pscustomobject]@{ Done = $done; Code = $(if ($done) { $p.ExitCode } else { $null }); Seconds = [math]::Round($sw.Elapsed.TotalSeconds, 1); Id = $p.Id }
    if (-not $done) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
    return $r
}

function Invoke-Msi([string] $msi, [string] $logName, [string[]] $extra = @('/qn', '/norestart')) {
    $log = Join-Path $OutDir "$logName.log"
    Invoke-Installer 'msiexec.exe' (@('/i', "`"$msi`"") + $extra + @('/l*v', "`"$log`""))
}

# Programa de una entrada: el .exe lo anota en DisplayIcon; el .msi no, se busca en su carpeta.
function Get-Exe($entry) {
    if ($entry.Icon) { return ($entry.Icon -replace '"', '' -split ',')[0] }
    Get-ChildItem ($entry.Location -replace '"', '') -Filter '*.exe' -ErrorAction SilentlyContinue |
        Where-Object Name -notlike 'uninstall*' | Select-Object -First 1 -ExpandProperty FullName
}

function Install-Old {
    $r = Invoke-Installer $OldSetup @('/S')
    if (-not $r.Done) { Save-Screen 'vieja-instalando'; throw 'la versión vieja no terminó de instalarse' }
    $old = @(Get-Installs)
    if ($old.Count -ne 1) { throw "tras instalar la vieja hay $($old.Count) entradas de Tlaku" }
    $script:oldExe = Get-Exe $old[0]
    $notes.Add("Vieja instalada con el .exe: $($old[0].Version) ($($old[0].Scope)) en $($r.Seconds) s")
    $script:app = Start-Process -FilePath $script:oldExe -PassThru
    Start-Sleep -Seconds 20
    if ($script:app.HasExited) { $problems.Add("la app vieja se cerró sola al abrirla (código $($script:app.ExitCode))") }
    Save-Screen '1-vieja-abierta'
}

# Arma el estado de quien instaló el .msi encima del .exe con una versión que aún lo permitía.
function Install-Double {
    $r = Invoke-Msi $DoubleMsi 'msi-doble'
    $two = @(Get-Installs)
    $notes.Add("Estado doble con el .msi $(Split-Path $DoubleMsi -Leaf): código $($r.Code); entradas: $(Describe $two)")
    if ($two.Count -ne 2) { throw "no se pudo armar el estado doble (hay $($two.Count) entradas)" }
}

$expectOne = $false

switch ($Case) {
    { $_ -in 'actualizador', 'app-colgada' } {
        Install-Old
        $inst = Start-Process -FilePath $NewSetup -ArgumentList '/P', '/UPDATE' -PassThru
        if ($Case -eq 'actualizador') {
            # El plugin hace `std::process::exit(0)` justo después de lanzar el instalador.
            Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
        }
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $done = $inst.WaitForExit($TimeoutSec * 1000)
        Save-Screen '2-despues-del-instalador'
        if (-not $done) {
            $problems.Add("el .exe nuevo (/P /UPDATE) no terminó en $TimeoutSec s; ventanas: $((Get-WindowTitles $inst.Id) -join '; ')")
            Stop-Process -Id $inst.Id -Force -ErrorAction SilentlyContinue
        } else {
            $notes.Add(".exe nuevo (/P /UPDATE): terminó en $([math]::Round($sw.Elapsed.TotalSeconds, 1)) s con código $($inst.ExitCode)")
            if ($inst.ExitCode -ne 0) { $problems.Add("el .exe nuevo salió con código $($inst.ExitCode)") }
        }
        $expectOne = $true
    }
    'exe-a-mano' {
        Install-Old
        $inst = Start-Process -FilePath $NewSetup -PassThru
        Start-Sleep -Seconds 45
        Save-Screen '2-exe-a-mano-45s'
        $titles = @(Get-WindowTitles $inst.Id)
        if ($inst.HasExited) { $notes.Add("El .exe sin argumentos terminó solo en 45 s con código $($inst.ExitCode)") }
        else { $notes.Add("A los 45 s el .exe sigue abierto; ventanas: $(if ($titles) { $titles -join '; ' } else { '(ninguna con título)' })") }
        Stop-Process -Id $inst.Id -Force -ErrorAction SilentlyContinue
    }
    'msi-sobre-exe' {
        Install-Old
        $r = Invoke-Msi $NewMsi 'msi-nuevo'
        Save-Screen '2-despues-del-msi'
        $notes.Add(".msi nuevo sobre el .exe: código $($r.Code) en $($r.Seconds) s (1603 = se negó)")
        if (-not $r.Done) { $problems.Add("el .msi no terminó en $TimeoutSec s") }
        $after = @(Get-Installs)
        if ($after.Count -ne 1) { $problems.Add("quedaron $($after.Count) instalaciones ($(Describe $after)): el .msi se instaló encima del .exe") }
    }
    'exe-sobre-msi' {
        $r = Invoke-Msi $NewMsi 'msi-nuevo'
        $first = @(Get-Installs)
        $notes.Add(".msi nuevo en equipo limpio: código $($r.Code); entradas: $(Describe $first)")
        if ($first.Count -ne 1) { throw "el .msi solo dejó $($first.Count) entradas" }
        $r = Invoke-Installer $NewSetup @('/S')
        $notes.Add(".exe nuevo (/S) encima: código $($r.Code) en $($r.Seconds) s (distinto de 0 = se negó)")
        if (-not $r.Done) { $problems.Add("el .exe no terminó en $TimeoutSec s") }
        $after = @(Get-Installs)
        if ($after.Count -ne 1) { $problems.Add("quedaron $($after.Count) instalaciones ($(Describe $after)): el .exe se instaló encima del .msi") }
        $exe = Get-Exe $after[0]
        $app2 = Start-Process -FilePath $exe -PassThru
        Start-Sleep -Seconds 20
        Save-Screen '2-msi-sigue-abriendo'
        if ($app2.HasExited) { $problems.Add('la instalación del .msi ya no abre') }
    }
    'doble-actualiza' {
        Install-Old
        Install-Double
        # La app instalada con el .msi se actualiza con el .msi nuevo, como lo lanza el actualizador.
        $r = Invoke-Msi $NewMsi 'msi-actualiza' @('/passive', '/norestart')
        $mid = @(Get-Installs)
        $notes.Add("Actualizar con el .msi nuevo: código $($r.Code) en $($r.Seconds) s; entradas: $(Describe $mid)")
        if ($r.Code -notin 0, 3010) { $problems.Add("el .msi nuevo no actualizó el estado doble (código $($r.Code))") }
        $machine = $mid | Where-Object Scope -eq 'equipo' | Select-Object -First 1
        if (-not $machine -or $machine.Version -ne $newVersion) { $problems.Add("la entrada del .msi no quedó en $newVersion") }
        Save-Screen '2-doble-actualizado'
    }
    'limpieza' {
        # Un ajuste de prueba en la carpeta de datos, para ver si sobrevive.
        $data = Join-Path $env:APPDATA 'io.github.jahziel1.tlaku'
        New-Item -ItemType Directory -Force -Path $data | Out-Null
        Set-Content -Path (Join-Path $data 'marca-de-prueba.txt') -Value 'sigue aquí'
        Install-Old
        Install-Double
        $two = @(Get-Installs)
        # a) Desinstalar solo la entrada vieja (la del .exe), en silencio.
        $nsis = $two | Where-Object Scope -eq 'usuario' | Select-Object -First 1
        $null = Invoke-Installer ($nsis.Uninst -replace '"', '') @('/S')
        Start-Sleep -Seconds 5
        $left = @(Get-Installs)
        $exeOk = Test-Path $oldExe
        $notes.Add("a) Desinstalar solo la entrada del .exe: quedan $(Describe $left); el programa $(if ($exeOk) { 'sigue en su carpeta' } else { '**ya no está en su carpeta** (la entrada del .msi quedó rota)' })")
        # b) Quitar lo que quede y reinstalar solo con el .exe nuevo.
        foreach ($e in $left) {
            if ($e.Key -match '^\{') { $null = Invoke-Installer 'msiexec.exe' @('/x', $e.Key, '/qn', '/norestart') }
            else { $null = Invoke-Installer ($e.Uninst -replace '"', '') @('/S') }
        }
        Start-Sleep -Seconds 5
        $none = @(Get-Installs)
        $null = Invoke-Installer $NewSetup @('/S')
        $final = @(Get-Installs)
        $marker = Test-Path (Join-Path $data 'marca-de-prueba.txt')
        $notes.Add("b) Desinstalar todo ($(Describe $none) tras hacerlo) y reinstalar con el .exe: quedan $(Describe $final); ajustes $(if ($marker) { 'conservados' } else { '**perdidos**' })")
        if (-not $marker) { $problems.Add('la limpieza borró la carpeta de ajustes') }
        if ($final.Count -eq 1) {
            $app2 = Start-Process -FilePath (Get-Exe $final[0]) -PassThru
            Start-Sleep -Seconds 20
            Save-Screen '2-tras-la-limpieza'
            if ($app2.HasExited) { $problems.Add('la app reinstalada no abre') }
        }
        $expectOne = $true
    }
}

# --- Cómo quedó el equipo ---
Start-Sleep -Seconds 5
$after = @(Get-Installs)
$procs = @(Get-TlakuProcesses)
if ($expectOne) {
    if ($after.Count -ne 1) { $problems.Add("quedaron $($after.Count) instalaciones de Tlaku") }
    elseif ($after[0].Version -ne $newVersion) { $problems.Add("la versión instalada es $($after[0].Version), no $newVersion") }
}
$table = ($after | ForEach-Object { "| $($_.Scope) | $($_.Name) | $($_.Version) | ``$($_.Location)`` |" }) -join "`n"

$status = if ($problems.Count) { 'falló' } else { 'pasó' }
$md = @"
### Caso ``$Case``: $status

$(($notes | ForEach-Object { "- $_" }) -join "`n")
$(if ($problems.Count) { "`n**Problemas:**`n" + (($problems | ForEach-Object { "- $_" }) -join "`n") })

| Ámbito | Nombre | Versión | Carpeta |
|---|---|---|---|
$table

Procesos de Tlaku que siguen abiertos: $(if ($procs) { ($procs | ForEach-Object { "$($_.ProcessName) ($($_.Id))" }) -join ', ' } else { 'ninguno' })
"@
$md | Out-File -FilePath (Join-Path $OutDir 'resumen.md') -Encoding utf8
$md
$procs | Stop-Process -Force -ErrorAction SilentlyContinue
if ($problems.Count) { exit 1 }
