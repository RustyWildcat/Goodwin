package dev.goodwin.companion

import java.io.ByteArrayOutputStream
import java.io.IOException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CompanionReleaseTest {
  private val digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
  private val apk = """{"name":"goodwin-companion-android-arm64.apk","state":"uploaded","size":3,"digest":"sha256:$digest"}"""
  private val station = """{"name":"goodwin-mini3-aarch64.tar.gz","state":"uploaded","size":3,"digest":"sha256:$digest"}"""

  private fun release(tag: String, assets: String = "$station,$apk", prerelease: Boolean = false) =
    """{"tag_name":"$tag","draft":false,"prerelease":$prerelease,"assets":[$assets]}"""

  @Test
  fun offersNewerStableCompanionRelease() {
    val candidate = parseCompanionRelease(release("v0.10.0"), "0.9.9")
    assertEquals(CompanionRelease("0.10.0", 3, digest), candidate)
  }

  @Test
  fun ignoresAlreadyInstalledPrereleaseAndStationOnlyReleases() {
    assertNull(parseCompanionRelease(release("v0.10.0"), "0.10.0"))
    assertNull(parseCompanionRelease(release("v0.10.0"), "0.11.0"))
    assertNull(parseCompanionRelease(release("v0.10.0-rc.1", prerelease = true), "0.9.9"))
    assertNull(parseCompanionRelease(release("v0.10.0", station), "0.9.9"))
  }

  @Test(expected = IOException::class)
  fun rejectsApkWithoutPublishedChecksum() {
    parseCompanionRelease(release("v0.10.0", apk.replace("sha256:$digest", "")), "0.9.9")
  }

  @Test
  fun copiesApkWithMatchingSizeAndChecksum() {
    val contents = "abc".toByteArray()
    val output = ByteArrayOutputStream()
    verifyCompanionApk(contents.inputStream(), output, 3, digest)
    assertArrayEquals(contents, output.toByteArray())
  }

  @Test(expected = IOException::class)
  fun rejectsCorruptedApk() {
    verifyCompanionApk("abd".byteInputStream(), ByteArrayOutputStream(), 3, digest)
  }

  @Test(expected = IOException::class)
  fun rejectsOversizedApk() {
    verifyCompanionApk("abcd".byteInputStream(), ByteArrayOutputStream(), 3, digest)
  }
}
