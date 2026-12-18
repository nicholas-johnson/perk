package dev.perk.core

import com.sun.net.httpserver.HttpServer
import java.net.InetSocketAddress
import kotlin.test.*
import kotlinx.coroutines.runBlocking

class DownloadsTest {
    @Test fun resumeAndAccountChange() = runBlocking {
        val folder = kotlin.io.path.createTempDirectory().toFile()
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        val requests = mutableListOf<String>()
        var version = "\"v1\""
        var fallback = false
        server.createContext("/notes") { exchange ->
            exchange.use {
                val headers = it.requestHeaders
                requests += listOf("Range","If-Range","Authorization").joinToString("|") { k -> headers.getFirst(k).orEmpty() }
                val resume = headers.getFirst("If-Range") != null
                it.responseHeaders.add("ETag",version)
                it.responseHeaders.add("Content-Type","text/plain; charset=UTF-8")
                if (!fallback) it.responseHeaders.add("Content-Range",if (resume) "bytes 3-5/6" else "bytes 0-2/6")
                it.sendResponseHeaders(if (fallback) 200 else 206,3)
                it.responseBody.write((if (fallback) "new" else if (resume) "def" else "abc").toByteArray())
            }
        }
        server.start()
        try {
            val tokens = MemoryTokenStore("account-one")
            val client = Client("http://127.0.0.1:${server.address.port}", "1", tokens)
            fun downloads() = Downloads(folder,client)
            fun file() = downloads().file("/notes",1024)!!
            assertNull(downloads().file("//other.com",1024))
            assertFails { file().fetch { error("paused") } }
            assertEquals(Transfer.State("paused",0.5),file().state())
            version = "\"v2\""
            assertFails { file().fetch {} }
            assertEquals("idle",file().state().status)
            assertFails { file().fetch { error("paused") } }
            fallback = true
            file().fetch {}
            assertEquals("new",file().preview())
            file().delete()
            fallback = false
            file().fetch {}
            assertEquals("abcdef",file().preview())
            assertEquals("bytes=3-5|\"v2\"|Bearer account-one",requests.last())
            assertFalse(folder.walk().any { it.name.contains("account-one") })
            val old = file()
            tokens.token = "account-two"
            assertFails { old.preview() }
            assertEquals("idle",file().state().status)
            downloads().revoke("account-one")
            tokens.token = null
            assertNull(downloads().file("/notes",1024))
            assertTrue(folder.listFiles().orEmpty().isEmpty())
        } finally {
            server.stop(0)
            folder.deleteRecursively()
        }
    }
}
