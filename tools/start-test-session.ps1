<#
.SYNOPSIS
Arranca el emulador Android, inicia BedrockDroid RS, configura el puente UDP/TCP (19132/19133)
y abre Minecraft oficial en Windows para pruebas locales en 127.0.0.1:19132.
#>
param(
    [string]$Avd = "bedrock_mcp",
    [string]$Device = "emulator-5554",
    [string]$UdpBridge = "$env:TEMP\opencode\udpbridge\target\x86_64-linux-android\release\udpbridge",
    [switch]$SkipMinecraft,
    [switch]$NoRelay,
    [switch]$RunQaHarness
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$relayScript = Join-Path $PSScriptRoot "bedrock_lan_relay.py"
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } elseif ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { "$env:LOCALAPPDATA\Android\Sdk" }
$adb = Join-Path $sdk "platform-tools\adb.exe"
$emulator = Join-Path $sdk "emulator\emulator.exe"

if (-not (Test-Path $adb)) { throw "No se encontro adb.exe en $adb" }

if ($RunQaHarness) {
    $rustCore = Join-Path $repo "rust-core"
    Write-Host "[0/5] Ejecutando QA Harness NDJSON (Olas 36-38)..."
    Push-Location $rustCore
    try {
        cargo run --bin qa_harness
    } finally {
        Pop-Location
    }
}

# 1. Asegurar emulador encendido y booteado
$online = (& $adb devices 2>$null) | Select-String "^\s*$Device\s+device\b"
if (-not $online) {
    if (-not (Test-Path $emulator)) { throw "No se encontro emulator.exe en $emulator" }
    Write-Host "[1/5] Arrancando emulador '$Avd'..."
    Start-Process -FilePath $emulator -ArgumentList "-avd", $Avd, "-no-snapshot-load" -WindowStyle Normal | Out-Null
    & $adb wait-for-device | Out-Null
    for ($i = 0; $i -lt 60; $i++) {
        $boot = (& $adb -s $Device shell getprop sys.boot_completed 2>$null).Trim()
        if ($boot -eq "1") { break }
        Start-Sleep -Seconds 1
    }
    if ($boot -ne "1") { throw "El emulador $Device no termino de arrancar a tiempo." }
} else {
    Write-Host "[1/5] Emulador $Device ya esta en linea."
}

# 2. Abrir BedrockDroid RS y pulsar "Iniciar servidor" si esta detenido
Write-Host "[2/5] Abriendo BedrockDroid RS en $Device..."
& $adb -s $Device shell monkey -p com.bedrockdroid.rs -c android.intent.category.LAUNCHER 1 | Out-Null
Start-Sleep -Seconds 2

& $adb -s $Device shell uiautomator dump /sdcard/ui.xml | Out-Null
$xmlRaw = (& $adb -s $Device shell cat /sdcard/ui.xml) -join "`n"
if ($xmlRaw -match "DETENIDO") {
    $btnMatch = [regex]::Match($xmlRaw, 'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"[^>]*>\s*<node[^>]*content-desc="Iniciar servidor"')
    if ($btnMatch.Success) {
        $x = [int](([int]$btnMatch.Groups[1].Value + [int]$btnMatch.Groups[3].Value) / 2)
        $y = [int](([int]$btnMatch.Groups[2].Value + [int]$btnMatch.Groups[4].Value) / 2)
        Write-Host "      Pulsando 'Iniciar servidor' en ($x, $y)..."
        & $adb -s $Device shell input tap $x $y
        Start-Sleep -Seconds 2
    } else {
        Write-Warning "No se encontro el boton 'Iniciar servidor' en el XML; verifica la app manualmente."
    }
} else {
    Write-Host "      El servidor ya parece estar activo (o no muestra DETENIDO)."
}

# 3. Configurar adb forward
Write-Host "[3/5] Configurando adb forward (19132 y 19133)..."
& $adb -s $Device forward tcp:19132 tcp:19132 | Out-Null
& $adb -s $Device forward tcp:19133 tcp:19133 | Out-Null

# 4. Iniciar udpbridge dentro del emulador + relay Python en Windows
Write-Host "[4/5] Verificando puente UDP/TCP..."
$ubRunning = (& $adb -s $Device shell ps -A 2>$null) | Select-String "udpbridge"
if (-not $ubRunning) {
    if (-not (Test-Path $UdpBridge)) {
        throw "No se encontro udpbridge en $UdpBridge. Pasalo con -UdpBridge <ruta>."
    }
    & $adb -s $Device push $UdpBridge /data/local/tmp/udpbridge | Out-Null
    & $adb -s $Device shell chmod 755 /data/local/tmp/udpbridge
    & $adb -s $Device shell "nohup /data/local/tmp/udpbridge >/dev/null 2>&1 &"
    Start-Sleep -Milliseconds 500
    Write-Host "      udpbridge iniciado en el emulador."
} else {
    Write-Host "      udpbridge ya estaba corriendo en el emulador."
}

if (-not $NoRelay) {
    $relayRunning = Get-CimInstance Win32_Process -Filter "Name='python.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -like "*bedrock_lan_relay.py*" }
    if (-not $relayRunning) {
        $python = (Get-Command python -ErrorAction Stop).Source
        $relayLog = Join-Path $repo "relay_test.log"
        Start-Process -FilePath $python -ArgumentList "`"$relayScript`"", "be4" -WorkingDirectory $repo -WindowStyle Minimized -RedirectStandardOutput $relayLog -RedirectStandardError "$repo\relay_test.err.log" | Out-Null
        Start-Sleep -Seconds 1
        Write-Host "      bedrock_lan_relay.py iniciado (log: $relayLog)."
    } else {
        Write-Host "      bedrock_lan_relay.py ya estaba corriendo."
    }
}

# 5. Abrir Minecraft oficial en Windows
if (-not $SkipMinecraft) {
    Write-Host "[5/5] Abriendo Minecraft for Windows..."
    Start-Process "explorer.exe" "shell:AppsFolder\Microsoft.MinecraftUWP_8wekyb3d8bbwe!App"
} else {
    Write-Host "[5/5] Omitido inicio de Minecraft (-SkipMinecraft)."
}

Write-Host ""
Write-Host "Listo! En Minecraft: Servidores -> Agregar servidor -> 127.0.0.1 : 19132"
Write-Host "Para ver logs del servidor en vivo: adb -s $Device logcat -s BedrockDroidRS:I"
