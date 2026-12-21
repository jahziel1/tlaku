# Reproduce en un runner de Windows cómo pasa Tlaku de una versión vieja a una nueva.
# Lo usa `.github/workflows/actualizar-windows.yml`; un caso por llamada.
#
#   actualizador    Instala la vieja con el .exe, la abre y lanza el .exe nuevo con los argumentos
#                   que usa el actualizador (`/P /UPDATE`); la app vieja se cierra en el acto, como
#                   hace el plugin después de lanzar el instalador.
#   app-colgada     Igual, pero la app vieja sigue abierta (lo que pasa si se quedó colgada).
#   exe-a-mano      Con la app vieja abierta, abre el .exe nuevo sin argumentos (doble clic).
#   msi-sobre-exe   Con la app vieja (instalada con el .exe) abierta, instala el .msi nuevo.
#   limpieza        Tras el .msi sobre el .exe: qué pasa al desinstalar solo la entrada vieja y
#                   cómo dejar una sola instalación sin perder los ajustes.
#
# Deja capturas, el registro del msi y un resumen en Markdown en $OutDir.

param(
    [Parameter(Mandatory)] [ValidateSet('actualizador', 'app-colgada', 'exe-a-mano', 'msi-sobre-exe', 'limpieza')] [string] $Case,
    [Parameter(Mandatory)] [string] $OldSetup,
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

function Save-Screen([string] $name) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $bmp.Save((Join-Path $OutDir "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
}

# Entradas de «Aplicaciones instaladas» que se llaman Tlaku, por usuario y por equipo.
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

function Wait-Exit([System.Diagnostics.Process] $p, [int] $sec) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $done = $p.WaitForExit($sec * 1000)
    return [pscustomobject]@{ Done = $done; Seconds = [math]::Round($sw.Elapsed.TotalSeconds, 1) }
}

# --- 1. Instalar la versión vieja con su .exe, en silencio (como base de todos los casos) ---
$p = Start-Process -FilePath $OldSetup -ArgumentList '/S' -PassThru
$r = Wait-Exit $p 300
if (-not $r.Done) { Save-Screen 'vieja-instalando'; throw "la versión vieja no terminó de instalarse en 300 s" }
$old = @(Get-Installs)
if ($old.Count -ne 1) { throw "tras instalar la vieja hay $($old.Count) entradas de Tlaku" }
$oldExe = ($old[0].Icon -replace '"', '' -split ',')[0]
if (-not (Test-Path $oldExe)) { $oldExe = Get-ChildItem $old[0].Location -Filter '*.exe' | Where-Object Name -notlike 'uninstall*' | Select-Object -First 1 -ExpandProperty FullName }
$notes.Add("Vieja instalada: $($old[0].Version) ($($old[0].Scope)) en ``$oldExe``, en $($r.Seconds) s")

# --- 2. Abrir la app vieja ---
$app = Start-Process -FilePath $oldExe -PassThru
Start-Sleep -Seconds 20
if ($app.HasExited) { $problems.Add("la app vieja se cerró sola al abrirla (código $($app.ExitCode))") }
Save-Screen '1-vieja-abierta'

# --- 3. El caso ---
switch ($Case) {
    { $_ -in 'actualizador', 'app-colgada' } {
        $inst = Start-Process -FilePath $NewSetup -ArgumentList '/P', '/UPDATE' -PassThru
        if ($Case -eq 'actualizador') {
            # El plugin hace `std::process::exit(0)` justo después de lanzar el instalador.
            Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
        }
        $r = Wait-Exit $inst ($TimeoutSec)
        Save-Screen '2-despues-del-instalador'
        if (-not $r.Done) {
            $problems.Add("el instalador nuevo (/P /UPDATE) no terminó en $TimeoutSec s; ventanas: $((Get-WindowTitles $inst.Id) -join '; ')")
            Stop-Process -Id $inst.Id -Force -ErrorAction SilentlyContinue
        } else {
            $notes.Add("Instalador nuevo (/P /UPDATE): terminó en $($r.Seconds) s con código $($inst.ExitCode)")
            if ($inst.ExitCode -ne 0) { $problems.Add("el instalador nuevo salió con código $($inst.ExitCode)") }
        }
    }
    'exe-a-mano' {
        $inst = Start-Process -FilePath $NewSetup -PassThru
        Start-Sleep -Seconds 45
        Save-Screen '2-exe-a-mano-45s'
        $titles = @(Get-WindowTitles $inst.Id)
        if ($inst.HasExited) {
            $notes.Add("El .exe sin argumentos terminó solo en 45 s con código $($inst.ExitCode)")
        } else {
            $notes.Add("A los 45 s el .exe sigue abierto; ventanas: $(if ($titles) { $titles -join '; ' } else { '(ninguna con título)' })")
        }
        $notes.Add('Ver la captura `2-exe-a-mano-45s.png` para saber qué está esperando.')
        Stop-Process -Id $inst.Id -Force -ErrorAction SilentlyContinue
        Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $NewSetup } | Stop-Process -Force -ErrorAction SilentlyContinue
    }
    'limpieza' {
        # Un ajuste de prueba en la carpeta de datos, para ver si sobrevive.
        $data = Join-Path $env:APPDATA 'io.github.jahziel1.tlaku'
        New-Item -ItemType Directory -Force -Path $data | Out-Null
        Set-Content -Path (Join-Path $data 'marca-de-prueba.txt') -Value 'sigue aquí'
        $p = Start-Process msiexec.exe -ArgumentList '/i', "`"$NewMsi`"", '/qn', '/norestart' -PassThru; $p.WaitForExit()
        $exe = ($oldExe)
        $two = @(Get-Installs)
        $notes.Add("Tras el .msi: $($two.Count) entradas ($(($two | ForEach-Object { "$($_.Scope) $($_.Version)" }) -join ', '))")
        # a) Desinstalar solo la entrada vieja (la del .exe), en silencio.
        $nsis = $two | Where-Object Scope -eq 'usuario' | Select-Object -First 1
        $un = ($nsis.Uninst -replace '"', '')
        $p = Start-Process -FilePath $un -ArgumentList '/S' -PassThru; $p.WaitForExit(); Start-Sleep -Seconds 5
        $left = @(Get-Installs)
        $exeOk = Test-Path $exe
        $notes.Add("a) Tras desinstalar solo la entrada del .exe: quedan $($left.Count) entradas ($(($left | ForEach-Object { "$($_.Scope) $($_.Version)" }) -join ', ')); el programa $(if ($exeOk) { 'sigue en su carpeta' } else { '**ya no está en su carpeta** (la entrada del .msi quedó rota)' })")
        # b) Quitar lo que quede y reinstalar solo con el .exe nuevo.
        foreach ($e in $left) {
            if ($e.Key -match '^\{') { $p = Start-Process msiexec.exe -ArgumentList '/x', $e.Key, '/qn', '/norestart' -PassThru }
            else { $p = Start-Process -FilePath ($e.Uninst -replace '"', '') -ArgumentList '/S' -PassThru }
            $p.WaitForExit()
        }
        Start-Sleep -Seconds 5
        $none = @(Get-Installs)
        $p = Start-Process -FilePath $NewSetup -ArgumentList '/S' -PassThru; $p.WaitForExit()
        $final = @(Get-Installs)
        $marker = Test-Path (Join-Path $data 'marca-de-prueba.txt')
        $notes.Add("b) Desinstalar todo y reinstalar con el .exe: antes de reinstalar quedaban $($none.Count) entradas; al final $($final.Count) ($(($final | ForEach-Object { "$($_.Scope) $($_.Version)" }) -join ', ')); ajustes $(if ($marker) { 'conservados' } else { '**perdidos**' })")
        if ($final.Count -ne 1) { $problems.Add("tras la limpieza quedaron $($final.Count) entradas") }
        if (-not $marker) { $problems.Add('la limpieza borró la carpeta de ajustes') }
        $finalExe = ($final[0].Icon -replace '"', '' -split ',')[0]
        $app2 = Start-Process -FilePath $finalExe -PassThru
        Start-Sleep -Seconds 20
        Save-Screen '2-tras-la-limpieza'
        if ($app2.HasExited) { $problems.Add('la app reinstalada no abre') }
    }
    'msi-sobre-exe' {
        $log = Join-Path $OutDir 'msi.log'
        $inst = Start-Process -FilePath 'msiexec.exe' -ArgumentList '/i', "`"$NewMsi`"", '/qn', '/norestart', '/l*v', "`"$log`"" -PassThru
        $r = Wait-Exit $inst ($TimeoutSec)
        Save-Screen '2-despues-del-msi'
        if (-not $r.Done) {
            $problems.Add("el .msi no terminó en $TimeoutSec s")
            Stop-Process -Id $inst.Id -Force -ErrorAction SilentlyContinue
        } else {
            $code = $inst.ExitCode
            $meaning = switch ($code) { 0 { 'listo' } 3010 { 'listo, pide reiniciar' } 1641 { 'reinició' } 1618 { 'otra instalación en curso' } default { 'error' } }
            $notes.Add("msiexec terminó en $($r.Seconds) s con código $code ($meaning)")
            if ($code -notin 0, 3010) { $problems.Add("el .msi salió con código $code") }
            if (Test-Path $log) {
                $inUse = Select-String -Path $log -Pattern 'RestartManager|in use|en uso|FilesInUse' -SimpleMatch:$false | Select-Object -First 5
                if ($inUse) { $notes.Add("Del registro del msi: $(($inUse | ForEach-Object { $_.Line.Trim() }) -join ' | ')") }
            }
        }
    }
}

# --- 4. Cómo quedó el equipo ---
Start-Sleep -Seconds 5
$after = @(Get-Installs)
$procs = @(Get-TlakuProcesses)
$table = ($after | ForEach-Object { "| $($_.Scope) | $($_.Name) | $($_.Version) | ``$($_.Location)`` |" }) -join "`n"
if ($Case -in 'actualizador', 'app-colgada') {
    $newVersion = (Get-Item $NewSetup).Name -replace '^Tlaku_', '' -replace '_x64-setup\.exe$', ''
    if ($after.Count -ne 1) { $problems.Add("quedaron $($after.Count) instalaciones de Tlaku") }
    elseif ($after[0].Version -ne $newVersion) { $problems.Add("la versión instalada es $($after[0].Version), no $newVersion") }
}
if ($Case -eq 'msi-sobre-exe' -and $after.Count -gt 1) {
    $notes.Add("Quedaron $($after.Count) instalaciones: el .msi no reemplaza la instalación hecha con el .exe.")
}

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
