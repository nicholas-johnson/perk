package dev.perk.ui

import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContract
import dev.perk.core.*
import java.util.UUID
import kotlinx.coroutines.*
import kotlin.coroutines.resume

internal val AppModel.activity: ComponentActivity?
    get() = (platformHost?.get() as? ComponentActivity)?.takeUnless { it.isFinishing || it.isDestroyed }

/** Each request owns a unique registry key. Cancellation unregisters late results. */
internal suspend fun <I, O> AppModel.launchResult(contract: ActivityResultContract<I, O>, input: I): O {
    val host = activity ?: throw CancellationException("No active host")
    return suspendCancellableCoroutine { waiting ->
        val key = "perk-" + UUID.randomUUID()
        lateinit var launcher: androidx.activity.result.ActivityResultLauncher<I>
        launcher = host.activityResultRegistry.register(key, contract) { value ->
            launcher.unregister()
            if (waiting.isActive) waiting.resume(value)
        }
        waiting.invokeOnCancellation { host.runOnUiThread { launcher.unregister() } }
        try {
            launcher.launch(input)
        } catch (error: Exception) {
            launcher.unregister()
            throw error
        }
    }
}

internal abstract class NativeService<Input : Any> : ServiceBinding {
    protected lateinit var app: AppModel
        private set
    protected lateinit var session: ScreenSession
        private set
    protected lateinit var input: Input
        private set
    protected val context get() = requireNotNull(app.activity).applicationContext
    protected var foreground = false
        private set
    protected val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val tasks = mutableMapOf<String, Job>()
    private lateinit var decode: (ResolvedNode.Widget, (String, String) -> Unit) -> Input?

    fun bind(app: AppModel, session: ScreenSession, decode: (ResolvedNode.Widget, (String, String) -> Unit) -> Input?): ServiceBinding {
        this.app = app
        this.session = session
        this.decode = decode
        return this
    }

    final override fun refresh(request: ResolvedNode.Widget, active: Boolean, emit: (String, String) -> Unit) {
        val next = decode(request, emit) ?: return
        val old = if (::input.isInitialized) input else null
        val wasActive = foreground
        foreground = active
        input = next
        update(old, wasActive)
    }

    protected abstract fun update(old: Input?, wasActive: Boolean)
    override suspend fun dispatch(command: Json): Json = outcome("unavailable")
    protected open fun dispose() {}
    protected fun task(name: String = "main", block: suspend CoroutineScope.() -> Unit) {
        tasks[name]?.cancel()
        tasks[name] = scope.launch(start = CoroutineStart.DEFAULT) {
            yield()
            block()
        }
    }

    final override fun close() {
        scope.cancel()
        dispose()
    }
}
