#if canImport(UIKit)
  import MapKit
  import SwiftUI
  import PerkCore

  /// Raster XYZ source and app markers. Showing the map never asks for location.
  struct MapWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session

    var body: some View {
      VStack(alignment: .trailing, spacing: 4) {
        TileMap(w: w) { session.send(id: w.id, event: "select", value: $0) }
          .frame(height: 260)
        Text(w.attr("attribution") ?? "").font(.caption)
      }
    }
  }

  private struct TileMap: UIViewRepresentable {
    let w: ResolvedWidget
    let select: (String) -> Void

    final class Pin: MKPointAnnotation { var identifier = "" }
    final class Delegate: NSObject, MKMapViewDelegate {
      var selected: ((String) -> Void)?
      var position = ""
      var pins: JSON?
      func mapView(_ map: MKMapView, rendererFor overlay: MKOverlay) -> MKOverlayRenderer {
        if let tile = overlay as? MKTileOverlay { return MKTileOverlayRenderer(tileOverlay: tile) }
        return MKOverlayRenderer(overlay: overlay)
      }
      func mapView(_ map: MKMapView, didSelect view: MKAnnotationView) {
        if let pin = view.annotation as? Pin { selected?(pin.identifier) }
      }
    }
    func makeCoordinator() -> Delegate { Delegate() }
    func makeUIView(context: Context) -> MKMapView {
      let map = MKMapView()
      map.delegate = context.coordinator
      if let source = w.attr("tiles"), source.hasPrefix("https://") {
        let overlay = MKTileOverlay(
          urlTemplate: source.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            + "/{z}/{x}/{y}.png")
        overlay.maximumZ = 19
        overlay.canReplaceMapContent = true
        map.addOverlay(overlay)
      }
      return map
    }
    func updateUIView(_ map: MKMapView, context: Context) {
      let coordinator = context.coordinator
      coordinator.selected = select
      guard let lat = Double(w.attr("latitude") ?? ""), let lon = Double(w.attr("longitude") ?? ""),
        abs(lat) <= 85, abs(lon) <= 180
      else { return }
      let zoom = min(19, max(1, Double(w.attr("zoom") ?? "12") ?? 12))
      let pos = "\(lat)/\(lon)/\(zoom)"
      let center = CLLocationCoordinate2D(latitude: lat, longitude: lon)
      let moved = coordinator.position != pos
      if moved {
        coordinator.position = pos
        let span = 360 / pow(2, zoom)
        map.setRegion(
          MKCoordinateRegion(
            center: center, span: MKCoordinateSpan(latitudeDelta: span, longitudeDelta: span)),
          animated: false)
      }
      guard moved || coordinator.pins != w.attrs["markers"] else { return }
      coordinator.pins = w.attrs["markers"]
      map.removeAnnotations(map.annotations)
      for item in coordinator.pins?.array ?? [
        .object(["latitude": .number(lat), "longitude": .number(lon)])
      ] {
        guard let x = item["latitude"]?.number, let y = item["longitude"]?.number, abs(x) <= 85,
          abs(y) <= 180
        else { continue }
        let pin = Pin()
        pin.coordinate = CLLocationCoordinate2D(latitude: x, longitude: y)
        pin.title = item["label"]?.string ?? w.attr("label")
        pin.identifier = item["id"]?.string ?? pin.title ?? ""
        map.addAnnotation(pin)
      }
    }
  }
#endif
