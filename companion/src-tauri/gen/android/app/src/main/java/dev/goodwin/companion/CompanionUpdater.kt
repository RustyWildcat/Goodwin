package dev.goodwin.companion

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.core.content.FileProvider
import androidx.core.content.pm.PackageInfoCompat
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.withResumed
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible

internal class CompanionUpdater(private val activity: MainActivity) {
  private var nextCheck = 0L
  private var permissionRelease: CompanionRelease? = null
  private val installPermission = activity.registerForActivityResult(
    ActivityResultContracts.StartActivityForResult()
  ) {
    val release = permissionRelease ?: return@registerForActivityResult
    permissionRelease = null
    activity.lifecycleScope.launch {
      activity.lifecycle.withResumed {
        if (canInstall()) download(release)
        else showRetry(release, R.string.companion_update_permission_needed)
      }
    }
  }

  fun check() {
    val now = SystemClock.elapsedRealtime()
    if (now < nextCheck || permissionRelease != null) return
    nextCheck = now + TimeUnit.MINUTES.toMillis(15)
    activity.lifecycleScope.launch {
      try {
        val release = runInterruptible(Dispatchers.IO) {
          latestCompanionRelease(BuildConfig.VERSION_NAME)
        }
        nextCheck = SystemClock.elapsedRealtime() + TimeUnit.HOURS.toMillis(6)
        if (release != null) activity.lifecycle.withResumed { showOffer(release) }
      } catch (error: CancellationException) {
        throw error
      } catch (error: Exception) {
        Log.w("CompanionUpdater", "Could not check for a Companion update", error)
      }
    }
  }

  private fun showOffer(release: CompanionRelease) {
    AlertDialog.Builder(activity)
      .setTitle(R.string.companion_update_title)
      .setMessage(activity.getString(R.string.companion_update_offer, release.version))
      .setNegativeButton(R.string.companion_update_later, null)
      .setPositiveButton(R.string.companion_update_install) { _, _ -> requestInstall(release) }
      .show()
  }

  private fun canInstall(): Boolean =
    Build.VERSION.SDK_INT < Build.VERSION_CODES.O || activity.packageManager.canRequestPackageInstalls()

  private fun requestInstall(release: CompanionRelease) {
    if (canInstall()) {
      download(release)
      return
    }
    val settings = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.fromParts("package", activity.packageName, null))
    try {
      permissionRelease = release
      installPermission.launch(settings)
    } catch (error: RuntimeException) {
      permissionRelease = null
      Log.w("CompanionUpdater", "Could not open Android install settings", error)
      showRetry(release, R.string.companion_update_permission_needed)
    }
  }

  private fun download(release: CompanionRelease) {
    val progress = AlertDialog.Builder(activity)
      .setTitle(R.string.companion_update_title)
      .setMessage(R.string.companion_update_downloading)
      .setCancelable(false)
      .create()
    val job = activity.lifecycleScope.launch(start = CoroutineStart.LAZY) {
      var file: File? = null
      var handedOff = false
      try {
        val directory = File(activity.cacheDir, "companion-updates")
        if (!directory.isDirectory && !directory.mkdirs()) throw IOException("Could not create update cache")
        val cutoff = System.currentTimeMillis() - TimeUnit.DAYS.toMillis(1)
        directory.listFiles()?.filter { it.lastModified() < cutoff }?.forEach { it.delete() }
        val apk = File.createTempFile("companion-", ".apk", directory)
        file = apk
        runInterruptible(Dispatchers.IO) {
          apk.outputStream().use(release::download)
          val archive = activity.packageManager.getPackageArchiveInfo(apk.path, 0)
          if (archive == null || archive.packageName != activity.packageName ||
            archive.versionName != release.version || PackageInfoCompat.getLongVersionCode(archive) <= BuildConfig.VERSION_CODE
          ) throw IOException("APK is not an update for this Companion installation")
        }
        activity.lifecycle.withResumed {
          openInstaller(apk)
          handedOff = true
        }
      } catch (error: CancellationException) {
        throw error
      } catch (error: Exception) {
        Log.w("CompanionUpdater", "Could not prepare the Companion update", error)
        activity.lifecycle.withResumed {
          progress.dismiss()
          showRetry(release, R.string.companion_update_failed)
        }
      } finally {
        progress.dismiss()
        if (!handedOff) file?.delete()
      }
    }
    progress.setButton(AlertDialog.BUTTON_NEGATIVE, activity.getString(android.R.string.cancel)) { _, _ -> job.cancel() }
    progress.show()
    job.start()
  }

  private fun openInstaller(apk: File) {
    val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", apk)
    val install = Intent(Intent.ACTION_VIEW)
      .setDataAndType(uri, "application/vnd.android.package-archive")
      .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    activity.startActivity(install)
  }

  private fun showRetry(release: CompanionRelease, message: Int) {
    AlertDialog.Builder(activity)
      .setTitle(R.string.companion_update_title)
      .setMessage(message)
      .setNegativeButton(R.string.companion_update_later, null)
      .setPositiveButton(R.string.companion_update_retry) { _, _ -> requestInstall(release) }
      .show()
  }
}
