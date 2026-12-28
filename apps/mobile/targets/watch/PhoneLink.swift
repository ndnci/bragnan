import Foundation
import WatchConnectivity
import WatchKit

/// What the phone says to its watch: a code to connect with, or that the instance is forgotten there.
@MainActor
final class PhoneLink: NSObject, ObservableObject {
  @Published private(set) var account = Keychain.read()
  @Published private(set) var connecting = false
  @Published private(set) var failed = false

  func start() {
    guard WCSession.isSupported(), WCSession.default.delegate == nil else { return }
    WCSession.default.delegate = self
    WCSession.default.activate()
  }

  /// The instance does not know this watch any more: the phone connects it again.
  func signedOut() {
    Keychain.remove()
    account = nil
  }

  private func heard(_ said: [String: String]) async {
    // The phone says the last thing again each time the app opens: a code is tried once.
    let kept = UserDefaults.standard
    guard let mark = said["mark"], mark != kept.string(forKey: "heard") else { return }
    if let id = said["forget"] {
      kept.set(mark, forKey: "heard")
      guard let old = account, old.id == id else { return }
      signedOut()
      await Instance(old).leave()
      return
    }
    guard let code = said["code"], let id = said["instance"], let key = said["fingerprint"],
      let url = said["url"].flatMap(URL.init(string:)), !connecting
    else { return }
    kept.set(mark, forKey: "heard")
    connecting = true
    failed = false
    defer { connecting = false }
    do {
      let made = try await Instance.pair(url, code: code, name: WKInterfaceDevice.current().name)
      // The one the phone knows, and no other.
      guard made.fingerprint == key, made.instance_id == id else { throw Trouble.refused(nil) }
      let old = account
      let new = Account(
        id: id, url: url, token: made.token, refreshToken: made.refresh_token,
        expiresAt: Instance.date(made.expires_at) ?? .now)
      guard Keychain.write(new) else {
        await Instance(new).leave()
        throw Trouble.refused(nil)
      }
      account = new
      if let old { await Instance(old).leave() }
    } catch {
      failed = true
    }
  }
}

extension PhoneLink: WCSessionDelegate {
  nonisolated func session(_ session: WCSession, activationDidCompleteWith _: WCSessionActivationState, error _: Error?) {
    // What was said while this app was closed.
    let said = session.receivedApplicationContext.compactMapValues { $0 as? String }
    Task { await self.heard(said) }
  }

  nonisolated func session(_: WCSession, didReceiveApplicationContext context: [String: Any]) {
    let said = context.compactMapValues { $0 as? String }
    Task { await self.heard(said) }
  }
}
