package com.example.spanner

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat

class CloverConnectionService : Service() {
    companion object {
        const val CHANNEL_CONNECTION = "clover_connection_silent"
        const val CHANNEL_ALERTS = "clover_mesh_alerts"
        const val NOTIFICATION_ID_PERSISTENT = 1001
        const val EXTRA_INSTANCE_ID = "instance_id"
        const val ACTION_STOP = "com.example.spanner.ACTION_STOP"

        fun ensureChannels(context: Context) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
                val silentChannel = NotificationChannel(
                    CHANNEL_CONNECTION,
                    "CloverHub Connection",
                    NotificationManager.IMPORTANCE_LOW
                ).apply {
                    description = "Keeps the Zenoh mesh connection active in the background"
                    setSound(null, null)
                    enableVibration(false)
                    setShowBadge(false)
                }
                val alertChannel = NotificationChannel(
                    CHANNEL_ALERTS,
                    "CloverHub Mesh Alerts",
                    NotificationManager.IMPORTANCE_DEFAULT
                ).apply {
                    description = "Confirmation prompts, unhandled URLs, and component alerts"
                }
                mgr.createNotificationChannel(silentChannel)
                mgr.createNotificationChannel(alertChannel)
            }
        }

        fun showMeshAlert(context: Context, title: String, body: String) {
            ensureChannels(context)
            val launchIntent = context.packageManager.getLaunchIntentForPackage(context.packageName)
            val pendingIntent = if (launchIntent != null) {
                PendingIntent.getActivity(
                    context,
                    0,
                    launchIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                )
            } else {
                null
            }
            val notification = NotificationCompat.Builder(context, CHANNEL_ALERTS)
                .setSmallIcon(R.mipmap.ic_launcher)
                .setContentTitle(title)
                .setContentText(body)
                .setAutoCancel(true)
                .apply {
                    if (pendingIntent != null) setContentIntent(pendingIntent)
                }
                .build()
            val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            mgr.notify((System.currentTimeMillis() % Int.MAX_VALUE).toInt(), notification)
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        ensureChannels(this)
        val instanceId = intent?.getStringExtra(EXTRA_INSTANCE_ID) ?: "CloverHub"
        val launchIntent = packageManager.getLaunchIntentForPackage(packageName)
        val openPending = if (launchIntent != null) {
            PendingIntent.getActivity(
                this,
                0,
                launchIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
        } else {
            null
        }

        val notification: Notification = NotificationCompat.Builder(this, CHANNEL_CONNECTION)
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle("Spanner Connected")
            .setContentText("Active mesh session: $instanceId")
            .setOngoing(true)
            .setSilent(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .apply {
                if (openPending != null) setContentIntent(openPending)
            }
            .build()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                NOTIFICATION_ID_PERSISTENT,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
            )
        } else {
            startForeground(NOTIFICATION_ID_PERSISTENT, notification)
        }
        return START_STICKY
    }
}
