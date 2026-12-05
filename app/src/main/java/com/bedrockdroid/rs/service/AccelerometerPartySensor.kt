package com.bedrockdroid.rs.service

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Handler
import android.os.HandlerThread
import com.bedrockdroid.rs.model.LogStream
import com.bedrockdroid.rs.model.ServerRuntimeState
import com.bedrockdroid.rs.nativebridge.RustCoreBridge
import org.json.JSONObject

class AccelerometerPartySensor(context: Context) : SensorEventListener {
    private val sensorManager = context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
    private val accelerometer: Sensor? = sensorManager?.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
    private var sensorThread: HandlerThread? = null
    private var sensorHandler: Handler? = null
    @Volatile
    private var lastPushMs: Long = 0L
    @Volatile
    private var started: Boolean = false

    fun start(): Boolean {
        val mgr = sensorManager ?: return false
        val sensor = accelerometer ?: return false
        if (started) return true
        val thread = HandlerThread("BedrockDroidAccel").apply { start() }
        val handler = Handler(thread.looper)
        sensorThread = thread
        sensorHandler = handler
        val registered = runCatching {
            mgr.registerListener(this, sensor, SensorManager.SENSOR_DELAY_GAME, handler)
        }.getOrDefault(false)
        started = registered
        if (!registered) {
            thread.quitSafely()
            sensorThread = null
            sensorHandler = null
        }
        return registered
    }

    fun stop() {
        if (started) {
            runCatching { sensorManager?.unregisterListener(this) }
            started = false
        }
        runCatching { sensorThread?.quitSafely() }
        sensorThread = null
        sensorHandler = null
    }

    override fun onSensorChanged(event: SensorEvent?) {
        if (event == null || event.sensor.type != Sensor.TYPE_ACCELEROMETER || event.values.size < 3) {
            return
        }
        val nowMs = System.currentTimeMillis()
        if (nowMs - lastPushMs < 100L) {
            return
        }
        lastPushMs = nowMs
        val ax = event.values[0]
        val ay = event.values[1]
        val az = event.values[2]
        val raw = RustCoreBridge.pushSensorTelemetrySafe(ax, ay, az, nowMs)
        val obj = runCatching { JSONObject(raw) }.getOrNull()
        if (obj?.optBoolean("triggered", false) == true) {
            val beat = obj.optInt("beat_level", 1)
            val msg = obj.optString("announcement", "Party Mode beat=$beat")
            ServerRuntimeState.appendLog(LogStream.STDOUT, "[PartyMode] $msg", "PartySensor")
        }
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {
        // Sin acción requerida para telemetría de acelerómetro
    }
}
