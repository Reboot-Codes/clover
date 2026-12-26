package com.example.spanner

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    companion object {
        private const val CHANNEL = "com.reboot_codes.clover.spanner/persistence"
        private const val REQ_POST_NOTIFICATIONS = 1001
    }

    private fun ensureNotificationPermission() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQ_POST_NOTIFICATIONS)
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        ensureNotificationPermission()
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CHANNEL).setMethodCallHandler { call, result ->
            when (call.method) {
                "startForegroundService" -> {
                    ensureNotificationPermission()
                    val instanceId = call.argument<String>("instanceId") ?: "CloverHub"
                    val intent = Intent(this, CloverConnectionService::class.java).apply {
                        putExtra(CloverConnectionService.EXTRA_INSTANCE_ID, instanceId)
                    }
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                        startForegroundService(intent)
                    } else {
                        startService(intent)
                    }
                    result.success(null)
                }
                "stopForegroundService" -> {
                    val intent = Intent(this, CloverConnectionService::class.java).apply {
                        action = CloverConnectionService.ACTION_STOP
                    }
                    startService(intent)
                    result.success(null)
                }
                "showNotification" -> {
                    ensureNotificationPermission()
                    val title = call.argument<String>("title") ?: "Spanner"
                    val body = call.argument<String>("body") ?: ""
                    CloverConnectionService.showMeshAlert(this, title, body)
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }
}
