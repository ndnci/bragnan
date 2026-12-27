import SwiftUI
import WidgetKit

/// Ask something: by writing, with a picture, or by talking. It holds nothing of the person.
struct AskWidget: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: "ask", provider: AskProvider()) { _ in AskView() }
      .configurationDisplayName("ask")
      .description("askAbout")
      .supportedFamilies([.systemSmall, .systemMedium, .accessoryCircular])
  }
}

struct AskEntry: TimelineEntry {
  let date: Date
}

struct AskProvider: TimelineProvider {
  func placeholder(in context: Context) -> AskEntry { AskEntry(date: .now) }

  func getSnapshot(in context: Context, completion: @escaping (AskEntry) -> Void) {
    completion(AskEntry(date: .now))
  }

  func getTimeline(in context: Context, completion: @escaping (Timeline<AskEntry>) -> Void) {
    completion(Timeline(entries: [AskEntry(date: .now)], policy: .never))
  }
}

struct AskView: View {
  @Environment(\.widgetFamily) private var family

  var body: some View {
    switch family {
    case .accessoryCircular:
      ZStack {
        AccessoryWidgetBackground()
        Image(systemName: "mic.fill").font(.title2)
      }
      .accessibilityLabel(Text("talk"))
      .behind(.clear, padding: false)
      .widgetURL(Kept.link("chat?start=talk"))
    case .systemMedium:
      VStack(alignment: .leading, spacing: 12) {
        Link(destination: Kept.link("chat?start=write")) {
          Text("ask")
            .font(.headline)
            .foregroundStyle(Color("muted"))
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        }
        HStack(spacing: 12) {
          Link(destination: Kept.link("chat?start=picture")) { way("camera.fill", "picture", full: false) }
          Link(destination: Kept.link("chat?start=talk")) { way("mic.fill", "talk", full: true) }
        }
      }
      .behind(Color("surface"))
    default:
      // A small widget has one place to touch.
      VStack(alignment: .leading) {
        Image(systemName: "sparkles").font(.title).foregroundStyle(Color("accent"))
        Spacer()
        Text("ask").font(.headline)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .behind(Color("surface"))
      .widgetURL(Kept.link("chat?start=write"))
    }
  }

  private func way(_ icon: String, _ name: LocalizedStringKey, full: Bool) -> some View {
    Label(name, systemImage: icon)
      .font(.subheadline.weight(.semibold))
      .lineLimit(1)
      .minimumScaleFactor(0.7)
      .padding(.vertical, 10)
      .padding(.horizontal, 8)
      .frame(maxWidth: .infinity)
      .foregroundStyle(full ? Color("onAccent") : Color("accent"))
      .background(Capsule().fill(Color("accent").opacity(full ? 1 : 0.14)))
  }
}
