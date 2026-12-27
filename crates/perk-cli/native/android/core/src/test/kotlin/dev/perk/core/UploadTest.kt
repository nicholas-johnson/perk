package dev.perk.core

import java.io.File
import kotlin.test.*
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runTest

class UploadTest {
    @Test fun sharedVectors() {
        val file = File(System.getProperty("perk.vectors"), "uploads.json")
        val cases = Json.parse(file.readText()).array!!
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val state = UploadState(case["maxBytes"]!!.number!!.toInt())
            for (step in case["steps"]!!.array!!) {
                when (val op = step["op"]!!.string!!) {
                    "pick" -> state.pick(SelectedFile("photo.jpg", "image/jpeg", ByteArray(step["bytes"]!!.number!!.toInt())))
                    "cancel" -> state.cancel()
                    "retry" -> state.retry()
                    "success", "fail" -> state.finish(op == "success")
                    else -> fail(op)
                }
                assertEquals(step["status"]!!.string, state.status, case["name"]!!.string)
                assertEquals(step["retained"]!!.bool, state.file != null, case["name"]!!.string)
            }
        }
    }

    @Test fun boundReadsEvenWhenProviderDoesNotAdvertiseSize() {
        val input = ByteArray(12000).inputStream()
        assertNull(readSelection(input, 9000))
        assertEquals(2999, input.available())
        val file = byteArrayOf(0, 1, 2)
        assertContentEquals(file, readSelection(file.inputStream(), file.size))
    }

    @Test fun multipartPreservesBytesAndFormTextAndPreventsHeaderInjection() = runTest {
        val server = FakeServer()
        server.answer = { 200 to """{"redirect":"/next"}""" }
        val client = Client("https://app.test", "1", MemoryTokenStore("session"), server, StandardTestDispatcher(testScheduler))
        val file = SelectedFile("bad\"\r\nX: test.png", "image/png\r\nX: test", byteArrayOf(0, -1, 127))
        val fields = listOf(Field("caption", "first\nsecond"))
        assertIs<Answer.Failed>(client.upload("//elsewhere", fields, "image", file))
        val result = client.upload("/submit", fields, "image", file)
        assertEquals("/next", assertIs<Answer.Ok<PostResult>>(result).value.redirect)
        val request = server.requests.single()
        assertEquals("Bearer session", request.headers["Authorization"])
        assertEquals("https://app.test/submit", request.url)
        val boundary = request.headers["Content-Type"]!!.substringAfter("multipart/form-data; boundary=")
        val body = request.body!!.toString(Charsets.ISO_8859_1)
        assertTrue(body.startsWith("--$boundary\r\n"))
        assertTrue(body.contains("name=\"caption\"\r\n\r\nfirst\nsecond\r\n"))
        assertFalse(body.contains("\r\nX:"))
        assertTrue(body.contains("Content-Type: application/octet-stream"))
        assertTrue(body.endsWith("\r\n\r\n\u0000\u00ff\u007f\r\n--$boundary--\r\n"))
    }

    @Test fun uploadCommandPostsMultipartAndReadsJSON() = runTest {
        val server = FakeServer()
        server.answer = { 200 to """{"status":"success","data":{"bytes":5}}""" }
        val client = Client("https://app.test", "1", MemoryTokenStore("session"), server, StandardTestDispatcher(testScheduler))
        val file = SelectedFile("cover.jpg", "image/jpeg", "hello".toByteArray())
        assertIs<Answer.Ok<Json>>(client.uploadCommand("//elsewhere", "image", file, emptyList())).also {
            assertEquals("failed", it.value["status"]?.string)
        }
        val result = client.uploadCommand("/store", "image", file, listOf(Field("kind", "cover")))
        val reply = assertIs<Answer.Ok<Json>>(result).value
        assertEquals("success", reply["status"]?.string)
        assertEquals(5.0, reply["data"]?.get("bytes")?.number)
        val request = server.requests.single()
        assertEquals("native", request.headers["Perk-Client"])
        assertEquals("https://app.test/store", request.url)
        val body = request.body!!.toString(Charsets.ISO_8859_1)
        assertTrue(body.contains("name=\"kind\"\r\n\r\ncover\r\n"))
        assertTrue(body.contains("name=\"image\"; filename=\"cover.jpg\""))
    }
}
