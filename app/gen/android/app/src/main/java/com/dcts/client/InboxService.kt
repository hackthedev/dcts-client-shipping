package com.dcts.client

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat

class InboxService : Service() {

  companion object {
    private const val TAG = "DctsInboxService"
    private const val CHANNEL_ID = "dcts_background"
    private const val NOTIFICATION_ID = 9999

    private const val MESSAGES_CHANNEL_ID = "dcts_messages"

    @JvmStatic
    fun notifyMessage(context: Context, title: String, text: String) {
      val app = context.applicationContext
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        val channel = NotificationChannel(MESSAGES_CHANNEL_ID, "Messages", NotificationManager.IMPORTANCE_HIGH)
          .apply { description = "New direct messages and mentions" }
        app.getSystemService(NotificationManager::class.java)?.createNotificationChannel(channel)
      }
      val openApp = PendingIntent.getActivity(
        app,
        1,
        Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
      )
      val notification = NotificationCompat.Builder(app, MESSAGES_CHANNEL_ID)
        .setSmallIcon(android.R.drawable.sym_action_chat)
        .setContentTitle(title)
        .setContentText(text)
        .setStyle(NotificationCompat.BigTextStyle().bigText(text))
        .setPriority(NotificationCompat.PRIORITY_HIGH)
        .setCategory(NotificationCompat.CATEGORY_MESSAGE)
        .setContentIntent(openApp)
        .setAutoCancel(true)
        .build()
      try {
        NotificationManagerCompat.from(app).notify((System.nanoTime() and 0x7fffffff).toInt(), notification)
      } catch (e: SecurityException) {
        Log.w(TAG, "notification permission missing", e)
      }
    }

    fun start(context: Context) {
      try {
        ContextCompat.startForegroundService(context, Intent(context, InboxService::class.java))
      } catch (e: Exception) {
        Log.w(TAG, "could not start background service", e)
      }
    }
  }

  override fun onCreate() {
    super.onCreate()
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val channel = NotificationChannel(
        CHANNEL_ID,
        "Background connection",
        NotificationManager.IMPORTANCE_MIN
      ).apply {
        description = "Keeps DCTS connected so new messages can be shown while the app is closed"
        setShowBadge(false)
      }
      getSystemService(NotificationManager::class.java)?.createNotificationChannel(channel)
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val openApp = PendingIntent.getActivity(
      this,
      0,
      Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    )
    val notification = NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(android.R.drawable.stat_notify_sync_noanim)
      .setContentTitle("DCTS")
      .setContentText("Receiving messages in the background")
      .setPriority(NotificationCompat.PRIORITY_MIN)
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .setContentIntent(openApp)
      .setSilent(true)
      .setOngoing(true)
      .build()

    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
        startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING)
      } else {
        startForeground(NOTIFICATION_ID, notification)
      }
    } catch (e: Exception) {
      Log.w(TAG, "startForeground failed", e)
      stopSelf()
      return START_NOT_STICKY
    }
    return START_NOT_STICKY
  }

  override fun onBind(intent: Intent?): IBinder? = null
}
