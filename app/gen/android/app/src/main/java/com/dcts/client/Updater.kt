package com.dcts.client

import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.core.content.FileProvider
import java.io.File

object Updater {
  @JvmStatic
  fun installApk(context: Context, path: String) {
    try {
      val app = context.applicationContext
      val uri = FileProvider.getUriForFile(app, "${app.packageName}.fileprovider", File(path))
      val intent = Intent(Intent.ACTION_VIEW)
        .setDataAndType(uri, "application/vnd.android.package-archive")
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
      app.startActivity(intent)
    } catch (e: Exception) {
      Log.w("DctsUpdater", "could not start the installer", e)
    }
  }
}
