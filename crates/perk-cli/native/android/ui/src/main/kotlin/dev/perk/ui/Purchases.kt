package dev.perk.ui

import android.app.Activity
import androidx.activity.compose.LocalActivity
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import com.android.billingclient.api.*
import com.android.billingclient.api.BillingClient.BillingResponseCode
import dev.perk.core.ResolvedNode.Widget
import kotlinx.coroutines.*
import org.json.JSONObject

/** Non-consumables only. Restore retries interrupted verification or acknowledgement. */
@Composable
internal fun PurchaseWidget(w: Widget) {
    val session = LocalSession.current
    val client = LocalApp.current.client
    val activity = LocalActivity.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    fun report(status: String) = session.send(w.id, "status", status)
    Button(enabled = !busy, onClick = {
        if (busy) return@Button
        val restore = w.widget == "RestorePurchases"
        val product = w.attr("product").orEmpty()
        val verify = client.purchaseVerifier(w.attr("action").orEmpty())
        if (activity == null || verify == null || product.isEmpty()) {
            report("failed")
            return@Button
        }
        busy = true
        scope.launch {
            try {
                report(if (restore) "restoring" else "buying")
                val result = withTimeoutOrNull(300_000L) { processPurchase(activity, product, restore, verify) }
                ensureActive()
                report(result ?: "failed")
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                report("failed")
            } finally {
                busy = false
            }
        }
    }) { Text(w.attr("label").orEmpty()) }
}

private suspend fun processPurchase(
    activity: Activity, product: String, restore: Boolean, verify: suspend (ByteArray) -> Boolean
): String {
    val connected = CompletableDeferred<Boolean>()
    val purchases = CompletableDeferred<Pair<Int, List<Purchase>>>()
    val billing = BillingClient.newBuilder(activity.applicationContext)
        .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().build())
        .setListener { result, list ->
            if (!restore) purchases.complete(result.responseCode to list.orEmpty())
        }.build()
    try {
        billing.startConnection(object : BillingClientStateListener {
            override fun onBillingSetupFinished(result: BillingResult) {
                connected.complete(result.responseCode == BillingResponseCode.OK)
            }
            override fun onBillingServiceDisconnected() {
                connected.complete(false)
                purchases.complete(BillingResponseCode.SERVICE_DISCONNECTED to emptyList())
            }
        })
        if (!connected.await()) return "failed"
        if (restore) {
            val params = QueryPurchasesParams.newBuilder().setProductType(BillingClient.ProductType.INAPP).build()
            billing.queryPurchasesAsync(params) { result, list ->
                purchases.complete(result.responseCode to list)
            }
        } else {
            val item = QueryProductDetailsParams.Product.newBuilder().setProductId(product)
                .setProductType(BillingClient.ProductType.INAPP).build()
            val params = QueryProductDetailsParams.newBuilder().setProductList(listOf(item)).build()
            val details = CompletableDeferred<ProductDetails?>()
            billing.queryProductDetailsAsync(params) { result, data ->
                details.complete(data.productDetailsList.firstOrNull {
                    result.responseCode == BillingResponseCode.OK && it.productId == product
                })
            }
            val detail = details.await() ?: return "failed"
            val offer = BillingFlowParams.ProductDetailsParams.newBuilder().setProductDetails(detail)
            detail.oneTimePurchaseOfferDetails?.offerToken?.takeIf { it.isNotEmpty() }?.let { offer.setOfferToken(it) }
            val flow = BillingFlowParams.newBuilder().setProductDetailsParamsList(listOf(offer.build())).build()
            currentCoroutineContext().ensureActive()
            val code = billing.launchBillingFlow(activity, flow).responseCode
            if (code != BillingResponseCode.OK) purchases.complete(code to emptyList())
        }
        val (code, list) = purchases.await()
        if (code == BillingResponseCode.USER_CANCELED) return "cancelled"
        if (code != BillingResponseCode.OK) return "failed"
        val purchase = list.firstOrNull { product in it.products }
            ?: return if (restore) "empty" else "failed"
        if (purchase.purchaseState == Purchase.PurchaseState.PENDING) return "pending"
        if (purchase.purchaseState != Purchase.PurchaseState.PURCHASED || purchase.purchaseToken.isEmpty()) return "failed"
        val body = JSONObject().put("store", "google").put("product", product)
            .put("operation", if (restore) "restore" else "purchase")
            .put("evidence", purchase.purchaseToken).toString().toByteArray()
        // Only the app server can validate the token and durably grant the item.
        if (!verify(body)) return "failed"
        if (!purchase.isAcknowledged) {
            val ack = AcknowledgePurchaseParams.newBuilder().setPurchaseToken(purchase.purchaseToken).build()
            val done = CompletableDeferred<Boolean>()
            billing.acknowledgePurchase(ack) { done.complete(it.responseCode == BillingResponseCode.OK) }
            if (!done.await()) return "failed"
        }
        return if (restore) "restored" else "purchased"
    } finally {
        billing.endConnection()
    }
}
