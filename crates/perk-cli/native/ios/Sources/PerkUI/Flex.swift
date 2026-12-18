#if canImport(UIKit) || os(macOS)
import SwiftUI

/// How much of the leftover space a child takes: the `grow` style.
struct GrowKey: LayoutValueKey {
    static let defaultValue: CGFloat = 0
}

/// Lays children out in a line, the way `<Stack>` and `<Row>` describe it.
///
/// Children without `grow` are measured first, each offered the space the
/// ones before it left. What remains is shared between the children with
/// `grow`, in proportion. `VStack` and `HStack` cannot share space by
/// weight, which is why this is written out.
///
/// SwiftUI mirrors a custom layout in a right-to-left language, so a row
/// starts at the right there with nothing done here.
struct Flex: Layout {
    var vertical: Bool
    var gap: CGFloat = 0
    /// `start`, `center`, `end` or `stretch`, across the line.
    var align: String = "stretch"
    /// `start`, `center`, `end` or `between`, along the line.
    var justify: String = "start"
    /// Take all the width offered, whatever the children need.
    var fillWidth = false
    /// Take all the height offered.
    var fillHeight = false

    private func main(_ s: CGSize) -> CGFloat { vertical ? s.height : s.width }
    private func cross(_ s: CGSize) -> CGFloat { vertical ? s.width : s.height }

    private func finite(_ v: CGFloat?) -> CGFloat? {
        guard let v, v.isFinite else { return nil }
        return max(0, v)
    }

    private func offer(main: CGFloat?, cross: CGFloat?) -> ProposedViewSize {
        vertical ? ProposedViewSize(width: cross, height: main) : ProposedViewSize(width: main, height: cross)
    }

    private struct Arrangement {
        var sizes: [CGSize]
        /// The length of the children and the gaps between them.
        var used: CGFloat
        var cross: CGFloat
        var grows: Bool
    }

    private func arrange(_ proposal: ProposedViewSize, _ subviews: Subviews) -> Arrangement {
        let mainSpace = finite(vertical ? proposal.height : proposal.width)
        let crossSpace = finite(vertical ? proposal.width : proposal.height)
        let grow = subviews.map { max(0, $0[GrowKey.self]) }
        var sizes = [CGSize](repeating: .zero, count: subviews.count)
        var used = gap * CGFloat(max(0, subviews.count - 1))

        for i in subviews.indices where grow[i] == 0 {
            let left = mainSpace.map { max(0, $0 - used) }
            sizes[i] = subviews[i].sizeThatFits(offer(main: left, cross: crossSpace))
            used += main(sizes[i])
        }

        let total = grow.reduce(0, +)
        if total > 0 {
            if let mainSpace {
                let free = max(0, mainSpace - used)
                for i in subviews.indices where grow[i] > 0 {
                    let share = free * grow[i] / total
                    let fit = subviews[i].sizeThatFits(offer(main: share, cross: crossSpace))
                    sizes[i] = vertical ? CGSize(width: fit.width, height: share) : CGSize(width: share, height: fit.height)
                    used += share
                }
            } else {
                // Nothing to share: the line is as long as it needs to be.
                for i in subviews.indices where grow[i] > 0 {
                    sizes[i] = subviews[i].sizeThatFits(offer(main: nil, cross: crossSpace))
                    used += main(sizes[i])
                }
            }
        }
        let widest = sizes.map { cross($0) }.max() ?? 0
        return Arrangement(sizes: sizes, used: used, cross: widest, grows: total > 0)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let a = arrange(proposal, subviews)
        let mainSpace = finite(vertical ? proposal.height : proposal.width)
        let crossSpace = finite(vertical ? proposal.width : proposal.height)
        let fillMain = vertical ? fillHeight : fillWidth
        let fillCross = vertical ? fillWidth : fillHeight
        var length = a.used
        if let mainSpace, fillMain || a.grows || justify != "start" {
            length = max(mainSpace, 0)
        }
        var breadth = a.cross
        if let crossSpace, fillCross {
            breadth = crossSpace
        }
        return vertical ? CGSize(width: breadth, height: length) : CGSize(width: length, height: breadth)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let a = arrange(ProposedViewSize(bounds.size), subviews)
        let free = max(0, main(bounds.size) - a.used)
        var offset: CGFloat = 0
        var between = gap
        switch justify {
        case "center": offset = free / 2
        case "end": offset = free
        case "between" where subviews.count > 1: between += free / CGFloat(subviews.count - 1)
        default: break
        }
        let breadth = cross(bounds.size)
        for i in subviews.indices {
            let size = a.sizes[i]
            var across: CGFloat = 0
            switch align {
            case "center": across = (breadth - cross(size)) / 2
            case "end": across = breadth - cross(size)
            default: break
            }
            let point = vertical ? CGPoint(x: bounds.minX + across, y: bounds.minY + offset) : CGPoint(x: bounds.minX + offset, y: bounds.minY + across)
            // A child that stretches is offered the whole breadth.
            let room = align == "stretch" ? breadth : cross(size)
            subviews[i].place(at: point, anchor: .topLeading, proposal: offer(main: main(size), cross: room))
            offset += main(size) + between
        }
    }
}
#endif
