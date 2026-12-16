package dev.perk.core

import java.io.File
import kotlin.test.*

class PageTest {
    @Test fun sharedVectors() {
        val file = File(System.getProperty("perk.vectors"), "pages.json")
        val cases = Json.parse(file.readText()).array!!
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val expected = case["expected"]!!
            val actual = mergePage(Val.of(case["previous"]!!), Val.of(case["page"]!!))
            if (expected == Json.Null) assertNull(actual) else assertEquals(Val.of(expected), actual)
        }
    }
}
