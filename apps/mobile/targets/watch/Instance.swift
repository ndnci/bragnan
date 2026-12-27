import Foundation

enum Trouble: Error {
  /// The instance does not know this watch any more.
  case signedOut
  /// No network, or the instance does not answer.
  case unreachable
  /// It answered that it cannot: its own words, in the person's language when it has them.
  case refused(String?)
}

/// The person's instance, asked directly. One request at a time renews the session: a renewal works once, and using
/// one twice would sign the watch out (packages/client/src/session.ts does the same).
actor Instance {
  private var account: Account
  private var renewing: Task<Account, Error>?
  private let net: URLSession = {
    let how = URLSessionConfiguration.ephemeral
    how.timeoutIntervalForRequest = 20
    how.waitsForConnectivity = false
    return URLSession(configuration: how)
  }()

  init(_ account: Account) { self.account = account }

  struct Run: Decodable {
    let id: String
    let conversation_id: String
    let status: String
    let error_message: String?
  }

  private struct Created: Decodable { let run: Run }
  private struct Answer: Decodable { let markdown: String }
  private struct Problem: Decodable { let detail: String? }

  private struct Renewed: Decodable {
    let token: String
    let refresh_token: String
    let expires_at: String
  }

  struct Paired: Decodable {
    let token: String
    let refresh_token: String
    let expires_at: String
    let fingerprint: String
    let instance_id: String
  }

  func ask(_ text: String, in conversation: String?) async throws -> Run {
    var body = ["text": text]
    if let conversation { body["conversation_id"] = conversation }
    let made: Created = try await send("POST", "runs", body)
    return made.run
  }

  func run(_ id: String) async throws -> Run { try await send("GET", "runs/\(id)") }

  func answer(_ id: String) async throws -> String {
    let said: Answer = try await send("GET", "runs/\(id)/answer")
    return said.markdown
  }

  /// Ends the session of this watch on the instance, whatever it answers.
  func leave() async {
    _ = try? await reach("POST", "auth/logout", nil, account.token)
  }

  /// Trades the code that the phone was given for a session of this watch.
  static func pair(_ url: URL, code: String, name: String) async throws -> Paired {
    var request = URLRequest(url: url.appending(path: "api/v1/auth/pair"))
    request.httpMethod = "POST"
    request.setValue("application/json", forHTTPHeaderField: "content-type")
    request.httpBody = try JSONEncoder().encode(["code": code, "device_name": name])
    guard let (data, response) = try? await URLSession.shared.data(for: request) else { throw Trouble.unreachable }
    guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw Trouble.refused(nil) }
    return try JSONDecoder().decode(Paired.self, from: data)
  }

  static func date(_ said: String) -> Date? {
    let exact = ISO8601DateFormatter()
    exact.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return exact.date(from: said) ?? ISO8601DateFormatter().date(from: said)
  }

  private func send<T: Decodable>(_ method: String, _ path: String, _ body: [String: String]? = nil) async throws -> T {
    var used = try await current()
    var (data, code) = try await reach(method, path, body, used.token)
    if code == 401 {
      used = try await renew(used)
      (data, code) = try await reach(method, path, body, used.token)
    }
    guard (200..<300).contains(code) else {
      if code == 401 { throw Trouble.signedOut }
      throw Trouble.refused((try? JSONDecoder().decode(Problem.self, from: data))?.detail)
    }
    guard let said = try? JSONDecoder().decode(T.self, from: data) else { throw Trouble.refused(nil) }
    return said
  }

  private func reach(_ method: String, _ path: String, _ body: [String: String]?, _ token: String) async throws -> (Data, Int) {
    var request = URLRequest(url: account.url.appending(path: "api/v1/\(path)"))
    request.httpMethod = method
    request.setValue("Bearer \(token)", forHTTPHeaderField: "authorization")
    request.setValue("application/json", forHTTPHeaderField: "accept")
    if let body {
      request.setValue("application/json", forHTTPHeaderField: "content-type")
      request.httpBody = try JSONEncoder().encode(body)
    }
    do {
      let (data, response) = try await net.data(for: request)
      return (data, (response as? HTTPURLResponse)?.statusCode ?? 0)
    } catch is CancellationError {
      throw CancellationError()
    } catch {
      if (error as? URLError)?.code == .cancelled { throw CancellationError() }
      throw Trouble.unreachable
    }
  }

  private func current() async throws -> Account {
    if account.expiresAt.timeIntervalSinceNow > 60 { return account }
    return try await renew(account)
  }

  private func renew(_ stale: Account) async throws -> Account {
    if account.token != stale.token { return account }
    if let renewing { return try await renewing.value }
    // Not stopped with the screen that asked: a renewal that is cut in the middle would lose the session.
    let job = Task { try await self.renewed() }
    renewing = job
    defer { renewing = nil }
    return try await job.value
  }

  private func renewed() async throws -> Account {
    var request = URLRequest(url: account.url.appending(path: "api/v1/auth/refresh"))
    request.httpMethod = "POST"
    request.setValue("application/json", forHTTPHeaderField: "content-type")
    request.httpBody = try JSONEncoder().encode(["refresh_token": account.refreshToken])
    guard let (data, response) = try? await net.data(for: request) else { throw Trouble.unreachable }
    let code = (response as? HTTPURLResponse)?.statusCode ?? 0
    if code == 401 || code == 403 { throw Trouble.signedOut }
    guard code == 200, let next = try? JSONDecoder().decode(Renewed.self, from: data) else { throw Trouble.unreachable }
    account.token = next.token
    account.refreshToken = next.refresh_token
    account.expiresAt = Self.date(next.expires_at) ?? .now
    Keychain.write(account)
    return account
  }
}
