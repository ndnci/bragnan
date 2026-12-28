import Foundation
import Security

/// What the instance gave this watch: a session of its own, that the person ends in Devices like any other.
struct Account: Codable, Equatable {
  let id: String
  let url: URL
  var token: String
  var refreshToken: String
  var expiresAt: Date
}

/// Kept in the keychain of the watch and not copied elsewhere. A session renewed as the wrist goes down is kept too.
enum Keychain {
  private static let place: [String: Any] = [
    kSecClass as String: kSecClassGenericPassword,
    kSecAttrService as String: "bragnan",
    kSecAttrAccount as String: "session",
  ]

  static func read() -> Account? {
    var query = place
    query[kSecReturnData as String] = true
    var found: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else { return nil }
    return try? JSONDecoder().decode(Account.self, from: data)
  }

  /// Whether it is kept: a session that is not would be lost with the next one.
  @discardableResult
  static func write(_ account: Account) -> Bool {
    guard let data = try? JSONEncoder().encode(account) else { return false }
    let change = [kSecValueData as String: data]
    let done = SecItemUpdate(place as CFDictionary, change as CFDictionary)
    guard done == errSecItemNotFound else { return done == errSecSuccess }
    var item = place
    item[kSecValueData as String] = data
    item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
    return SecItemAdd(item as CFDictionary, nil) == errSecSuccess
  }

  static func remove() {
    SecItemDelete(place as CFDictionary)
  }
}
