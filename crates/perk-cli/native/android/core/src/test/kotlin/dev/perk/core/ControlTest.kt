package dev.perk.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ControlTest {
    @Test
    fun choiceLabelsKeepCommasAndWhitespace() {
        val doc = Json.parse("""{"v":1,"tree":[
          {"widget":"Picker","attrs":{"options":{"list":[{"lit":"Tea, black"},{"lit":"  Tea"}]}}}
        ]}""")
        val picker = Screen(doc, emptyMap()).resolve(emptyList()).tree.single() as ResolvedNode.Widget
        assertEquals(listOf("Tea, black", "  Tea"), picker.attrs["options"]?.array?.map { it.string })
    }

    @Test
    fun invalidBooleanDoesNotBecomeTruthyText() {
        val doc = Json.parse("""{"v":1,"state":{"flag":{"bool":false}},"tree":[
          {"widget":"Checkbox","on":{"input":{"inputType":"boolean","param":"v","set":"flag","op":"=","expr":{"path":["v"]}}}}
        ]}""")
        val screen = Screen(doc, emptyMap())
        val resolved = screen.resolve(emptyList())
        val box = resolved.tree.single() as ResolvedNode.Widget
        assertFalse(screen.dispatch(resolved, box.id, "input", "invalid"))
        assertEquals(Val.Bool(false), screen.state["flag"])
        assertTrue(screen.dispatch(resolved, box.id, "input", "true"))
        assertEquals(Val.Bool(true), screen.state["flag"])
    }

    @Test
    fun chartKeepsNumericValuesAndLabels() {
        val doc = Json.parse("""{"v":1,"state":{"series":{"list":[{"num":0},{"num":4},{"num":2}]},"days":{"list":[{"lit":"Mon"},{"lit":"Tue"},{"lit":"Wed"}]}},
          "tree":[{"widget":"Chart","attrs":{"label":{"lit":"Opens"},"values":{"path":["series"]},"labels":{"path":["days"]},"kind":{"lit":"bars"}}}]}""")
        val chart = Screen(doc, emptyMap()).resolve(emptyList()).tree.single() as ResolvedNode.Widget
        assertEquals(listOf(0.0, 4.0, 2.0), chart.attrs["values"]?.array?.map { it.number })
        assertEquals(listOf("Mon", "Tue", "Wed"), chart.attrs["labels"]?.array?.map { it.string })
    }
}
