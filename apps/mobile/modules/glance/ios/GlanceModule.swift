import ExpoModulesCore
import WatchConnectivity
import WidgetKit

/// What the app gives its widgets and the watch (ADR-0220).
public final class GlanceModule: Module {
  private let watch = WatchLink()

  /// The folder shared with the widgets: targets/widgets/Kept.swift reads it.
  private let store: UserDefaults? = {
    guard let app = Bundle.main.bundleIdentifier else { return nil }
    return UserDefaults(suiteName: "group.\(app)")
  }()

  public func definition() -> ModuleDefinition {
    Name("BragnanGlance")

    OnCreate {
      self.watch.start()
      // The widgets put it in their links: they have it before the first of them is made.
      _ = self.key()
    }

    AsyncFunction("show") { (look: String?) in
      if let look {
        self.store?.set(look, forKey: "glance.look")
      } else {
        self.store?.removeObject(forKey: "glance.look")
      }
      WidgetCenter.shared.reloadAllTimelines()
    }

    Function("key") { () -> String in self.key() }

    /// `none`: no watch is paired with this phone; `no_app`: Bragnan is not on it; `ready`.
    AsyncFunction("watch") { () async -> String in await self.watch.state() }

    /// Replaces what was given before: the watch reads the last, as soon as its app opens.
    AsyncFunction("tellWatch") { (said: [String: String]) in try self.watch.tell(said) }
  }

  /// Tells the links of the widgets from those of a web page: only a touch on a widget opens the microphone or the camera.
  private func key() -> String {
    if let key = store?.string(forKey: "glance.key") { return key }
    let made = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
    store?.set(made, forKey: "glance.key")
    return made
  }
}

/// The way to the watch. Apple carries it, encrypted, from one to the other.
private final class WatchLink: NSObject, WCSessionDelegate {
  func start() {
    guard WCSession.isSupported() else { return }
    WCSession.default.delegate = self
    WCSession.default.activate()
  }

  func state() async -> String {
    guard WCSession.isSupported() else { return "none" }
    // It is ready a moment after the app opens.
    for _ in 0..<20 where WCSession.default.activationState != .activated {
      try? await Task.sleep(nanoseconds: 100_000_000)
    }
    let session = WCSession.default
    guard session.activationState == .activated, session.isPaired else { return "none" }
    return session.isWatchAppInstalled ? "ready" : "no_app"
  }

  func tell(_ said: [String: String]) throws {
    guard WCSession.isSupported() else { return }
    try WCSession.default.updateApplicationContext(said)
  }

  func session(_: WCSession, activationDidCompleteWith _: WCSessionActivationState, error _: Error?) {}
  func sessionDidBecomeInactive(_: WCSession) {}
  /// Another watch takes the place of the first.
  func sessionDidDeactivate(_ session: WCSession) { session.activate() }
}
