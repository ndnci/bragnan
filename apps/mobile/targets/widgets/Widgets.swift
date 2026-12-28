import SwiftUI
import WidgetKit

@main
struct BragnanWidgets: WidgetBundle {
  var body: some Widget {
    AskWidget()
    TodayWidget()
  }
}

extension View {
  /// From iOS 17, the system draws what is behind a widget; before, the widget does.
  @ViewBuilder
  func behind(_ color: Color, padding: Bool = true) -> some View {
    if #available(iOS 17.0, *) {
      containerBackground(color, for: .widget)
    } else if padding {
      self.padding().frame(maxWidth: .infinity, maxHeight: .infinity).background(color)
    } else {
      self
    }
  }
}
