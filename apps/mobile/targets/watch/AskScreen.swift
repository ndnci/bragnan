import SwiftUI

struct AskScreen: View {
  @ObservedObject var talk: Talk
  @EnvironmentObject private var link: PhoneLink
  @Environment(\.scenePhase) private var scene
  let account: Account

  var body: some View {
    NavigationStack {
      ScrollView {
        VStack(alignment: .leading, spacing: 10) {
          if !talk.question.isEmpty {
            Text(talk.question).font(.footnote).foregroundStyle(.secondary).lineLimit(3)
          }
          state
          // The watch takes it by voice, by its keyboard, or with a finger.
          TextFieldLink(prompt: Text("ask")) {
            Label(talk.question.isEmpty ? "ask" : "askNext", systemImage: "mic.fill").frame(maxWidth: .infinity)
          } onSubmit: {
            talk.ask($0)
          }
          .buttonStyle(.borderedProminent)
          .foregroundStyle(.black)
          if !talk.question.isEmpty {
            Button("newSubject", systemImage: "plus") { talk.again() }
          }
        }
        .padding(.horizontal, 4)
      }
      .navigationTitle("Bragnan")
    }
    .onAppear { talk.use(account) }
    .onChange(of: account) { _, now in talk.use(now) }
    .onChange(of: scene) { _, now in
      if now == .active { talk.look() } else if now == .background { talk.rest() }
    }
    .onChange(of: talk.isSignedOut) { _, out in
      if out { link.signedOut() }
    }
  }

  @ViewBuilder
  private var state: some View {
    switch talk.phase {
    case .ready:
      EmptyView()
    case .working:
      HStack {
        ProgressView().frame(width: 24)
        Text("working").font(.footnote)
      }
    case .waiting:
      Label("onPhone", systemImage: "iphone").font(.footnote)
    case .long:
      Label("later", systemImage: "clock").font(.footnote)
    case .offline:
      trouble(Text("offline"))
    case .failed(let why):
      trouble(why.map(Text.init(verbatim:)) ?? Text("failed"))
    case .answered(let markdown):
      let said = Self.read(markdown)
      Text(said)
      Button(talk.speaking ? "stop" : "listen", systemImage: talk.speaking ? "stop.fill" : "speaker.wave.2.fill") {
        talk.say(String(said.characters))
      }
    }
  }

  private func trouble(_ text: Text) -> some View {
    Label { text } icon: { Image(systemName: "exclamationmark.triangle") }
      .font(.footnote)
      .foregroundStyle(.orange)
  }

  /// Bold and links stay; the marks of titles and lists would only be read aloud.
  private static func read(_ markdown: String) -> AttributedString {
    let plain = markdown
      .replacingOccurrences(of: "(?m)^#{1,6}\\s+", with: "", options: .regularExpression)
      .replacingOccurrences(of: "(?m)^(\\s*)[-*]\\s+", with: "$1• ", options: .regularExpression)
    let how = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
    return (try? AttributedString(markdown: plain, options: how)) ?? AttributedString(plain)
  }
}
