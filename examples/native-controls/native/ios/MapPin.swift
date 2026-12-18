import MapKit
import SwiftUI

struct MapPin: View {
    let input: PerkMapPin
    var body: some View {
        let coordinate = CLLocationCoordinate2D(latitude: input.prop_latitude, longitude: input.prop_longitude)
        if CLLocationCoordinate2DIsValid(coordinate) {
            Map { Marker(input.prop_label, coordinate: coordinate) }
                .frame(height: 200)
                .accessibilityLabel(input.prop_label)
        }
    }
}
