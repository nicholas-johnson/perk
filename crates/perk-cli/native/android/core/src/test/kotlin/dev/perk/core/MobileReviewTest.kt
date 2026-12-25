package dev.perk.core
import kotlin.test.*
import kotlinx.coroutines.*

class MobileReviewTest {
    @Test fun screenScope() = runBlocking {
        val manifest = Manifest(Json.parse("""{"v":1,"screens":[{"path":"/","params":[],"optional":[],"document":{"v":1,"functions":{"save":{"async":true,"params":[],"result":"void","steps":[{"let":"text","value":{"path":["draft"]}},{"expr":{"bool":true},"op":"=","set":"saving"},{"args":[{"lit":"save"},{"obj":[{"key":"text","value":{"path":["text"]}}]}],"effect":"native","let":"ack"},{"expr":{"bool":false},"op":"=","set":"saving"},{"else":[],"if":{"left":{"path":["ack","status"]},"op":"===","right":{"lit":"success"}},"then":[{"expr":{"path":["text"]},"op":"=","set":"resultText"},{"expr":{"bool":false},"op":"=","set":"open"}]}]}},"state":{"open":{"bool":true},"draft":{"lit":"A"},"resultText":{"lit":"idle"},"saving":{"bool":false}},"style":[],"tree":[{"widget":"Screen","attrs":{"title":{"lit":"Editor"},"confirmLeave":{"op":"!==","left":{"path":["draft"]},"right":{"lit":""}}},"on":{},"children":[{"widget":"Text","attrs":{},"on":{},"children":[{"text":"Saved "},{"expr":{"path":["resultText"]}}]},{"widget":"Text","attrs":{},"on":{},"children":[{"expr":{"test":{"path":["saving"]},"yes":{"lit":"Busy"},"no":{"lit":"Ready"}}}]},{"widget":"Button","attrs":{},"on":{"click":{"steps":[{"set":"draft","op":"=","expr":{"lit":"B"}},{"set":"open","op":"=","expr":{"bool":true}}]}},"children":[{"text":"Open B"}]},{"widget":"Button","attrs":{"action":{"lit":"/toggle"}},"on":{},"children":[{"text":"Other action"}]},{"widget":"Sheet","attrs":{"title":{"lit":"Editor"},"open":{"path":["open"]}},"on":{"input":{"set":"open","op":"=","expr":{"path":["__perkInput"]},"param":"__perkInput","inputType":"boolean"}},"children":[{"widget":"TextField","attrs":{"label":{"lit":"Text"},"value":{"path":["draft"]}},"on":{"input":{"set":"draft","op":"=","expr":{"path":["__perkInput"]},"param":"__perkInput"}},"children":[]},{"widget":"Button","attrs":{},"on":{"click":{"args":[],"eventInput":false,"run":"save"}},"children":[{"text":"Save"}]},{"widget":"Button","attrs":{},"on":{"click":{"set":"open","op":"=","expr":{"bool":false}}},"children":[{"text":"Cancel"}]}]}]}]}}],"not_found":null}"""))
        val config = AppConfig("https://app.test", "1.0")
        fun app() = AppModel(config,manifest,MemoryTokenStore(),Transport {
            HttpResponse(200,"""{"redirect":"/"}""".toByteArray())
        },coroutineContext.minusKey(Job))
        fun page(m: AppModel) = m.view.value.stack.last()
        fun nodes(tree:List<ResolvedNode>):List<ResolvedNode.Widget> = tree.flatMap {
            if (it is ResolvedNode.Widget) listOf(it) + nodes(it.children) else emptyList()
        }
        fun widgets(m:AppModel) = nodes(page(m).view.value.resolved.tree)
        fun text(node:ResolvedNode.Widget) = node.children.filterIsInstance<ResolvedNode.Text>().joinToString("") { it.text }
        fun snap(m:AppModel) = widgets(m).map(::text).filter{it.isNotEmpty()}
        fun tap(m:AppModel,label:String) {
            val w = widgets(m).first { it.widget=="Button" && text(it)==label }
            page(m).send(w.id,"click")
        }
        suspend fun ready(m:AppModel){repeat(40) { if(snap(m).isNotEmpty())return; delay(10) };error("timeout") }
        for (scenario in listOf("sheet","background","post")){
            val m=app()
            val gate=CompletableDeferred<Json>()
            m.nativeActions["save"] = { gate.await() }
            try {
                ready(m)
                if(scenario=="post"){
                    m.post("/toggle",emptyList(),page(m))
                    assertFalse(m.view.value.confirmingLeave)
                    m.open("/",page(m))
                    assertEquals(2,m.view.value.stack.size)
                    assertFalse(m.view.value.confirmingLeave)
                    ready(m)
                    m.pop(1)
                    assertTrue(m.view.value.confirmingLeave)
                    continue
                }
                tap(m,"Save")
                if(scenario=="sheet"){
                    tap(m,"Cancel");tap(m,"Open B")
                } else {
                    m.suspendPolling();m.resume()
                }
                delay(50)

                gate.complete(outcome("success"));delay(70)
                if (scenario == "sheet") assertEquals("B",widgets(m).first { it.widget == "TextField" }.attr("value"))
                else assertTrue("Ready" in snap(m))
            } finally { m.close() }
        }
    }
}
