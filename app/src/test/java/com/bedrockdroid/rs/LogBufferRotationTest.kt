package com.bedrockdroid.rs

import com.bedrockdroid.rs.model.LogBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.io.path.createTempDirectory

class LogBufferRotationTest {

    @Test
    fun rotateStreamFileIfNeededRotatesAtThresholdAndReplacesBackup() {
        val tempDir = createTempDirectory("bd_logbuf_rot").toFile()
        try {
            val streamFile = File(tempDir, LogBuffer.LOGCAT_STREAM_FILE_NAME)
            val backupFile = File(tempDir, LogBuffer.LOGCAT_STREAM_BACKUP_FILE_NAME)

            streamFile.writeText("small")
            assertFalse(LogBuffer.rotateStreamFileIfNeeded(streamFile, maxBytes = 1024L))
            assertFalse(backupFile.exists())

            val firstPayload = "A".repeat(1500)
            streamFile.writeText(firstPayload)
            assertTrue(LogBuffer.rotateStreamFileIfNeeded(streamFile, maxBytes = 1024L))
            assertTrue(backupFile.exists())
            assertEquals(firstPayload, backupFile.readText())
            assertFalse(streamFile.exists() && streamFile.length() > 0L)

            val secondPayload = "B".repeat(1200)
            streamFile.writeText(secondPayload)
            assertTrue(LogBuffer.rotateStreamFileIfNeeded(streamFile, maxBytes = 1024L))
            assertTrue(backupFile.exists())
            assertEquals(secondPayload, backupFile.readText())
            assertFalse(streamFile.exists() && streamFile.length() > 0L)
        } finally {
            tempDir.deleteRecursively()
        }
    }
}
