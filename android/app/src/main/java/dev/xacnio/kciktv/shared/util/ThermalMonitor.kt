package dev.xacnio.kciktv.shared.util

import android.content.Context
import android.os.Build
import android.os.PowerManager
import android.util.Log

object ThermalMonitor {
    private const val TAG = "ThermalMonitor"

    @Volatile
    var level: Int = 0
        private set

    private var listener: PowerManager.OnThermalStatusChangedListener? = null

    /** Idempotent: calling again replaces the previous listener. */
    fun start(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
        val pm = context.applicationContext.getSystemService(Context.POWER_SERVICE)
            as? PowerManager ?: return

        stop(context)

        val l = PowerManager.OnThermalStatusChangedListener { status ->
            val newLevel = when (status) {
                PowerManager.THERMAL_STATUS_MODERATE -> 1
                PowerManager.THERMAL_STATUS_SEVERE,
                PowerManager.THERMAL_STATUS_CRITICAL,
                PowerManager.THERMAL_STATUS_EMERGENCY,
                PowerManager.THERMAL_STATUS_SHUTDOWN -> 2
                else -> 0 // NONE or LIGHT — leave optional animations on
            }
            if (newLevel != level) {
                Log.d(TAG, "thermal status=$status level=$level -> $newLevel")
                level = newLevel
            }
        }
        try {
            pm.addThermalStatusListener(context.applicationContext.mainExecutor, l)
            listener = l
            // Seed the current state — listener only fires on change.
            level = when (pm.currentThermalStatus) {
                PowerManager.THERMAL_STATUS_MODERATE -> 1
                PowerManager.THERMAL_STATUS_SEVERE,
                PowerManager.THERMAL_STATUS_CRITICAL,
                PowerManager.THERMAL_STATUS_EMERGENCY,
                PowerManager.THERMAL_STATUS_SHUTDOWN -> 2
                else -> 0
            }
        } catch (e: Exception) {
            Log.w(TAG, "addThermalStatusListener failed: ${e.message}")
        }
    }

    fun stop(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
        val pm = context.applicationContext.getSystemService(Context.POWER_SERVICE)
            as? PowerManager ?: return
        listener?.let {
            try {
                pm.removeThermalStatusListener(it)
            } catch (_: Exception) { }
        }
        listener = null
        level = 0
    }
}
