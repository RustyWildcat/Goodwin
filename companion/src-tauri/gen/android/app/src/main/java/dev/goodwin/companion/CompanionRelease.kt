package dev.goodwin.companion

import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import javax.net.ssl.HttpsURLConnection

private const val REPOSITORY = "RustyWildcat/Goodwin"
private const val APK = "goodwin-companion-android-arm64.apk"
private const val METADATA_LIMIT = 256L * 1024
private const val APK_LIMIT = 128L * 1024 * 1024
private val stableVersion = Regex("(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)")
private val sha256 = Regex("sha256:([a-f0-9]{64})")
private val downloadHosts = setOf("github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com")

internal data class CompanionRelease(val version: String, val size: Long, val digest: String) {
  fun download(output: OutputStream) {
    val url = URL("https://github.com/$REPOSITORY/releases/download/v$version/$APK")
    withResponse(url, downloadHosts) { input -> verifyCompanionApk(input, output, size, digest) }
  }
}

internal fun latestCompanionRelease(installed: String): CompanionRelease? {
  val url = URL("https://api.github.com/repos/$REPOSITORY/releases/latest")
  return withResponse(url, setOf("api.github.com")) { input ->
    val bytes = ByteArrayOutputStream()
    copyBounded(input, bytes, METADATA_LIMIT)
    parseCompanionRelease(bytes.toString("UTF-8"), installed)
  }
}

internal fun parseCompanionRelease(metadata: String, installed: String): CompanionRelease? {
  val release = JSONObject(metadata)
  if (release.getBoolean("draft") || release.getBoolean("prerelease")) return null
  val tag = release.getString("tag_name")
  if (!tag.startsWith("v")) return null
  val version = tag.drop(1)
  if (!isNewer(version, installed)) return null

  val assets = release.getJSONArray("assets")
  for (index in 0 until assets.length()) {
    val asset = assets.getJSONObject(index)
    if (asset.optString("name") != APK || asset.optString("state") != "uploaded") continue
    val digest = sha256.matchEntire(asset.optString("digest"))?.groupValues?.get(1)
      ?: throw IOException("Missing Companion APK checksum")
    val size = asset.getLong("size")
    if (size !in 1..APK_LIMIT) throw IOException("Invalid Companion APK size")
    return CompanionRelease(version, size, digest)
  }
  return null
}

private fun isNewer(candidate: String, installed: String): Boolean {
  val latest = stableVersion.matchEntire(candidate) ?: return false
  val current = stableVersion.matchEntire(installed) ?: return false
  val a = latest.groupValues.drop(1).map { it.toIntOrNull() ?: return false }
  val b = current.groupValues.drop(1).map { it.toIntOrNull() ?: return false }
  return compareValuesBy(a, b, { it[0] }, { it[1] }, { it[2] }) > 0
}

internal fun verifyCompanionApk(input: InputStream, output: OutputStream, size: Long, digest: String) {
  val hash = MessageDigest.getInstance("SHA-256")
  val written = copyBounded(input, output, size, hash)
  val actual = hash.digest().joinToString("") { "%02x".format(it) }
  if (written != size || actual != digest) throw IOException("Companion APK checksum mismatch")
}

private fun copyBounded(input: InputStream, output: OutputStream, limit: Long, hash: MessageDigest? = null): Long {
  val deadline = System.nanoTime() + TimeUnit.MINUTES.toNanos(3)
  val buffer = ByteArray(64 * 1024)
  var total = 0L
  while (true) {
    if (Thread.currentThread().isInterrupted || System.nanoTime() - deadline >= 0) {
      throw IOException("Companion update transfer interrupted")
    }
    val count = input.read(buffer)
    if (count < 0) return total
    total += count
    if (total > limit) throw IOException("Companion update response is too large")
    output.write(buffer, 0, count)
    hash?.update(buffer, 0, count)
  }
}

private fun <T> withResponse(url: URL, hosts: Set<String>, read: (InputStream) -> T): T {
  var target = url
  repeat(5) {
    if (target.protocol != "https" || target.host !in hosts || target.userInfo != null) {
      throw IOException("Unexpected Companion update host")
    }
    val connection = target.openConnection() as HttpsURLConnection
    try {
      connection.instanceFollowRedirects = false
      connection.connectTimeout = 10_000
      connection.readTimeout = 15_000
      connection.setRequestProperty("User-Agent", "Goodwin-Companion")
      when (val status = connection.responseCode) {
        200 -> return connection.inputStream.use(read)
        301, 302, 303, 307, 308 -> {
          val location = connection.getHeaderField("Location") ?: throw IOException("Missing redirect location")
          target = URL(target, location)
        }
        else -> throw IOException("Companion update returned HTTP $status")
      }
    } finally {
      connection.disconnect()
    }
  }
  throw IOException("Too many Companion update redirects")
}
