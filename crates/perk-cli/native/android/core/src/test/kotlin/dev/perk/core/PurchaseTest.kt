package dev.perk.core

import kotlinx.coroutines.runBlocking
import kotlin.test.*

class PurchaseTest {
    @Test fun onlyExplicitGrantForOriginalAccountAllowsAcknowledgement() = runBlocking {
        val ok = """{"granted":true}"""
        for (reply in listOf(ok, """{"granted":"true"}""", """{"granted":false}""", """{"granted":true,"token":"x"}""")) {
            val tokens = MemoryTokenStore()
            val client = Client("https://app.test", "1", tokens, Transport { request ->
                assertEquals("https://app.test/verify", request.url)
                assertEquals("Bearer user", request.headers["Authorization"])
                assertEquals("application/json", request.headers["Content-Type"])
                HttpResponse(200, reply.toByteArray())
            })
            assertNull(client.purchaseVerifier("/verify"))
            tokens.token = "user"
            assertNull(client.purchaseVerifier("//other.test"))
            val verify = assertNotNull(client.purchaseVerifier("/verify"))
            assertEquals(reply == ok, verify("{}".toByteArray()))
            tokens.token = "other"
            assertFalse(verify("{}".toByteArray()))
        }
    }
}
