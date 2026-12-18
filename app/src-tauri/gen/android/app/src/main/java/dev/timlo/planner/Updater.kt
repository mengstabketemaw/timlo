package dev.timlo.planner

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.Log
import androidx.core.content.FileProvider
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/**
 * Self-update from GitHub Releases: download the APK the UI picked, then
 * hand it to the system installer. Android asks once to allow installs
 * from timlo; the user confirms every install.
 */
object Updater {
  /** idle | downloading | permission | installing | failed */
  @Volatile var phase = "idle"
    private set
  @Volatile var percent = 0
    private set
  @Volatile var error = ""
    private set

  private var downloadedFrom: String? = null

  private fun apk(ctx: Context) = File(File(ctx.cacheDir, "updates").apply { mkdirs() }, "timlo-update.apk")

  fun start(ctx: Context, url: String) {
    if (phase == "downloading") return
    val file = apk(ctx)
    // Came back from the "allow installs" screen: no need to download again.
    if (downloadedFrom == url && file.exists()) {
      install(ctx, file)
      return
    }
    phase = "downloading"
    percent = 0
    error = ""
    thread(name = "timlo-update") {
      try {
        download(url, file)
        downloadedFrom = url
        install(ctx, file)
      } catch (e: Exception) {
        Log.e(Planner.TAG, "update failed", e)
        error = e.message ?: e.toString()
        phase = "failed"
      }
    }
  }

  private fun download(url: String, out: File) {
    var conn = URL(url).openConnection() as HttpURLConnection
    // GitHub answers with a redirect to its file host.
    var hops = 0
    while (conn.responseCode in 300..399 && hops++ < 5) {
      val next = conn.getHeaderField("Location") ?: break
      conn.disconnect()
      conn = URL(URL(url), next).openConnection() as HttpURLConnection
    }
    if (conn.responseCode != 200) throw IllegalStateException("download failed: HTTP ${conn.responseCode}")
    val total = conn.contentLengthLong
    val tmp = File(out.path + ".part")
    conn.inputStream.use { input ->
      tmp.outputStream().use { output ->
        val buf = ByteArray(64 * 1024)
        var done = 0L
        while (true) {
          val n = input.read(buf)
          if (n < 0) break
          output.write(buf, 0, n)
          done += n
          if (total > 0) percent = (done * 100 / total).toInt()
        }
      }
    }
    conn.disconnect()
    if (!tmp.renameTo(out)) throw IllegalStateException("couldn't save the update")
    percent = 100
  }

  private fun install(ctx: Context, file: File) {
    if (Build.VERSION.SDK_INT >= 26 && !ctx.packageManager.canRequestPackageInstalls()) {
      phase = "permission"
      ctx.startActivity(
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${ctx.packageName}"))
          .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      )
      return
    }
    val uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.fileprovider", file)
    ctx.startActivity(
      Intent(Intent.ACTION_VIEW)
        .setDataAndType(uri, "application/vnd.android.package-archive")
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    )
    phase = "installing"
  }

  /** `phase|percent|error` for the UI. */
  fun state(): String = "$phase|$percent|$error"
}
