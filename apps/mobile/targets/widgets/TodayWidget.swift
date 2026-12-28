import SwiftUI
import WidgetKit

/// What waits for the person and the tasks of the day, as the app last saw them.
struct TodayWidget: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: "today", provider: TodayProvider()) { TodayView(entry: $0) }
      .configurationDisplayName("today")
      .description("todayAbout")
      .supportedFamilies([.systemSmall, .systemMedium, .accessoryRectangular])
  }
}

struct TodayEntry: TimelineEntry {
  let date: Date
  let look: Look?
}

struct TodayProvider: TimelineProvider {
  func placeholder(in context: Context) -> TodayEntry { TodayEntry(date: .now, look: nil) }

  func getSnapshot(in context: Context, completion: @escaping (TodayEntry) -> Void) {
    completion(TodayEntry(date: .now, look: Kept.look()))
  }

  /// One picture now and one at the start of each of the coming days: nothing is read in between. The app asks for others when
  /// it has seen something new.
  func getTimeline(in context: Context, completion: @escaping (Timeline<TodayEntry>) -> Void) {
    let look = Kept.look()
    let calendar = Calendar.current
    let start = calendar.startOfDay(for: .now)
    let days = (1...7).compactMap { calendar.date(byAdding: .day, value: $0, to: start) }
    let entries = ([Date.now] + days).map { TodayEntry(date: $0, look: look) }
    completion(Timeline(entries: entries, policy: .atEnd))
  }
}

struct TodayView: View {
  @Environment(\.widgetFamily) private var family
  let entry: TodayEntry

  var body: some View {
    if family == .accessoryRectangular {
      // Seen by anyone who holds the phone: numbers, never a title.
      onLockScreen.behind(.clear, padding: false).widgetURL(Kept.link("inbox"))
    } else {
      onHomeScreen.behind(Color("surface")).widgetURL(Kept.link("chat"))
    }
  }

  @ViewBuilder
  private var onLockScreen: some View {
    if let look = entry.look {
      VStack(alignment: .leading, spacing: 2) {
        line(look.waiting, "waiting")
        line(look.due(on: entry.date).count, "tasks")
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    } else {
      Text("empty").font(.caption)
    }
  }

  private func line(_ count: Int, _ name: LocalizedStringKey) -> some View {
    HStack(spacing: 6) {
      Text(count, format: .number).font(.headline)
      Text(name).font(.caption).lineLimit(1).minimumScaleFactor(0.7)
    }
  }

  @ViewBuilder
  private var onHomeScreen: some View {
    if let look = entry.look {
      let tasks = look.due(on: entry.date)
      let titles = tasks.compactMap(\.title)
      VStack(alignment: .leading, spacing: 6) {
        if family == .systemMedium {
          HStack(alignment: .top, spacing: 16) {
            Link(destination: Kept.link("inbox")) { number(look.waiting, "waiting", Color("accent")) }
            Link(destination: Kept.link("tasks")) { number(tasks.count, "tasks", .primary) }
          }
          ForEach(Array(titles.prefix(2).enumerated()), id: \.offset) { Text($0.element).font(.footnote).lineLimit(1) }
        } else {
          number(look.waiting, "waiting", Color("accent"))
          number(tasks.count, "tasks", .primary)
        }
        Spacer(minLength: 0)
        Text("seen \(seen(look))").font(.caption2).foregroundStyle(Color("muted")).lineLimit(1)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .privacySensitive()
    } else {
      Text("empty").font(.footnote).foregroundStyle(Color("muted")).multilineTextAlignment(.center)
    }
  }

  private func number(_ count: Int, _ name: LocalizedStringKey, _ color: Color) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      Text(count, format: .number).font(.title2.bold()).foregroundStyle(color)
      Text(name).font(.caption).foregroundStyle(Color("muted")).lineLimit(2).minimumScaleFactor(0.8)
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  /// The hour, or the day when it is not this one.
  private func seen(_ look: Look) -> String {
    Calendar.current.isDate(look.seen, inSameDayAs: entry.date)
      ? look.seen.formatted(date: .omitted, time: .shortened)
      : look.seen.formatted(date: .abbreviated, time: .omitted)
  }
}
