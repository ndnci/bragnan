import AVFoundation
import Foundation

/// One request and its answer; what is asked next goes on from it.
@MainActor
final class Talk: ObservableObject {
  enum Phase: Equatable {
    case ready
    case working
    /// It needs the person: a watch is too small to say yes on.
    case waiting
    /// It takes longer than somebody looks at a wrist.
    case long
    case answered(String)
    case failed(String?)
    case offline
  }

  @Published private(set) var phase = Phase.ready
  @Published private(set) var question = ""
  @Published private(set) var speaking = false
  @Published private(set) var isSignedOut = false

  private var instance: Instance?
  private var of: Account?
  private var run: String?
  private var conversation: String?
  private var following: Task<Void, Never>?
  private let voice = AVSpeechSynthesizer()
  private lazy var ear = Ear { [weak self] in self?.speaking = false }

  /// Looked at this often, and this long: then the phone says when it is done.
  private static let often: Duration = .seconds(2)
  private static let slowly: Duration = .seconds(6)
  private static let quick = 30
  private static let looks = 90

  func use(_ account: Account) {
    guard of != account else { return }
    of = account
    isSignedOut = false
    instance = Instance(account)
    again()
  }

  /// A new subject.
  func again() {
    following?.cancel()
    hush()
    (run, conversation, question, phase) = (nil, nil, "", .ready)
  }

  func ask(_ said: String) {
    let text = said.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !text.isEmpty, let instance else { return }
    following?.cancel()
    hush()
    question = text
    phase = .working
    run = nil
    following = Task {
      do {
        let made = try await instance.ask(text, in: conversation)
        run = made.id
        conversation = made.conversation_id
        try await follow(made.id, instance)
      } catch {
        tell(error)
      }
    }
  }

  /// The screen lights up again: what was asked may be over. Nothing is asked a second time.
  func look() {
    guard let run, let instance else { return }
    switch phase {
    case .working, .waiting, .long, .offline: break
    default: return
    }
    following?.cancel()
    phase = .working
    following = Task {
      do {
        try await follow(run, instance)
      } catch {
        tell(error)
      }
    }
  }

  func rest() { following?.cancel() }

  private func follow(_ id: String, _ instance: Instance) async throws {
    for n in 0..<Self.looks {
      try await Task.sleep(for: n < Self.quick ? Self.often : Self.slowly)
      let now = try await instance.run(id)
      switch now.status {
      case "succeeded":
        let said = try await instance.answer(id)
        phase = .answered(said)
        return
      case "failed", "cancelled":
        phase = .failed(now.error_message)
        return
      case "waiting_user", "paused":
        phase = .waiting
      default:
        phase = .working
      }
    }
    phase = .long
  }

  private func tell(_ error: Error) {
    switch error {
    case is CancellationError: break
    case Trouble.signedOut: isSignedOut = true
    case Trouble.unreachable: phase = .offline
    case Trouble.refused(let why): phase = .failed(why)
    default: phase = .failed(nil)
    }
  }

  func say(_ text: String) {
    if speaking { return hush() }
    voice.delegate = ear
    try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio)
    speaking = true
    voice.speak(AVSpeechUtterance(string: text))
  }

  func hush() {
    voice.stopSpeaking(at: .immediate)
    speaking = false
  }
}

/// Hears the end of what is read aloud.
private final class Ear: NSObject, AVSpeechSynthesizerDelegate {
  private let ended: @MainActor () -> Void

  init(_ ended: @escaping @MainActor () -> Void) { self.ended = ended }

  func speechSynthesizer(_: AVSpeechSynthesizer, didFinish _: AVSpeechUtterance) {
    Task { await ended() }
  }
}
