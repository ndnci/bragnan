import Foundation

/// A task of the coming days. Its title is there only when the person wants it on their widgets.
struct DueTask: Decodable, Hashable {
  let due: Int
  let title: String?
}

/// What the app saw the last time it was open (src/glance/look.ts).
struct Look: Decodable {
  let at: Int
  let waiting: Int
  let tasks: [DueTask]

  var seen: Date { Date(timeIntervalSince1970: TimeInterval(at)) }

  /// Those due before the end of the day of `now`, the late ones with them, the oldest first.
  func due(on now: Date) -> [DueTask] {
    let calendar = Calendar.current
    guard let end = calendar.date(byAdding: .day, value: 1, to: calendar.startOfDay(for: now)) else { return [] }
    return tasks.filter { TimeInterval($0.due) < end.timeIntervalSince1970 }.sorted { $0.due < $1.due }
  }
}

/// What the app and its widgets share. The app writes it: modules/glance/ios/GlanceModule.swift.
enum Kept {
  private static let store: UserDefaults? = {
    // The widgets' identifier is the app's, and ".widgets".
    let app = (Bundle.main.bundleIdentifier ?? "").replacingOccurrences(of: ".widgets", with: "")
    return UserDefaults(suiteName: "group.\(app)")
  }()

  static func look() -> Look? {
    guard let said = store?.string(forKey: "glance.look") else { return nil }
    return try? JSONDecoder().decode(Look.self, from: Data(said.utf8))
  }

  /// Goes with the links of the widgets, to tell them from those of a web page. None before the app opened once.
  static func link(_ path: String) -> URL {
    let key = store?.string(forKey: "glance.key") ?? ""
    let mark = path.contains("?") ? "&" : "?"
    return URL(string: "bragnan://\(path)\(mark)key=\(key)") ?? URL(string: "bragnan://chat")!
  }
}
