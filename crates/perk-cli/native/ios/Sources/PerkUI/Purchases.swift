#if canImport(UIKit) && PERK_STORE
import PerkCore
import StoreKit
import SwiftUI

/// A user-initiated non-consumable transaction. Restore is also the recovery
/// path for interrupted verification and purchases approved after a delay.
struct PurchaseWidget: View {
    let w: ResolvedWidget
    @Environment(AppModel.self) private var app
    @Environment(ScreenSession.self) private var session
    @State private var work: Task<Void, Never>?

    var body: some View {
        Button(w.attr("label") ?? "") {
            guard work == nil else { return }
            let restore = w.widget == "RestorePurchases"
            let product = w.attr("product") ?? ""
            guard let verify = app.client.purchaseVerifier(action: w.attr("action") ?? "",
                                                           product: product, restore: restore)
            else { report("failed"); return }
            work = Task { @MainActor in
                report(restore ? "restoring" : "buying")
                let result = await process(product: product, restore: restore, verify: verify)
                guard !Task.isCancelled else { return }
                work = nil
                report(result)
            }
        }
        .disabled(work != nil)
        .onDisappear { work?.cancel(); work = nil }
    }

    private func report(_ status: String) {
        session.send(id: w.id, event: "status", value: status)
    }

    private func process(product: String, restore: Bool, verify: (String) async -> Bool) async -> String {
        do {
            let receipt: VerificationResult<StoreKit.Transaction>
            if restore {
                try await AppStore.sync()
                guard let owned = await StoreKit.Transaction.currentEntitlement(for: product)
                else { return "empty" }
                receipt = owned
            } else {
                guard let item = try await Product.products(for: [product]).first,
                      item.id == product, item.type == .nonConsumable else { return "failed" }
                try Task.checkCancellation()
                switch try await item.purchase() {
                case .success(let result): receipt = result
                case .pending: return "pending"
                case .userCancelled: return "cancelled"
                @unknown default: return "failed"
                }
            }
            guard case .verified(let transaction) = receipt,
                  transaction.productID == product, transaction.productType == .nonConsumable,
                  transaction.revocationDate == nil, await verify(receipt.jwsRepresentation)
            else { return "failed" }
            await transaction.finish()
            return restore ? "restored" : "purchased"
        } catch StoreKitError.userCancelled {
            return "cancelled"
        } catch {
            return "failed"
        }
    }
}
#endif
