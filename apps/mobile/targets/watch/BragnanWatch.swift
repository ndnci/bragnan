import SwiftUI

@main
struct BragnanWatch: App {
  @StateObject private var link = PhoneLink()
  @StateObject private var talk = Talk()

  var body: some Scene {
    WindowGroup {
      Group {
        if let account = link.account {
          AskScreen(talk: talk, account: account)
        } else {
          ConnectScreen(link: link)
        }
      }
      .environmentObject(link)
      .tint(Color("accent"))
      .onAppear { link.start() }
    }
  }
}

/// Nothing yet: it is connected from the phone.
private struct ConnectScreen: View {
  @ObservedObject var link: PhoneLink

  var body: some View {
    ScrollView {
      VStack(spacing: 10) {
        if link.connecting {
          ProgressView()
          Text("connecting").font(.footnote)
        } else {
          Image(systemName: "iphone").font(.title2).foregroundStyle(.tint)
          Text("connect").font(.footnote).multilineTextAlignment(.center)
          if link.failed {
            Label("connectFailed", systemImage: "exclamationmark.triangle").font(.footnote).foregroundStyle(.orange)
          }
        }
      }
      .padding(.horizontal, 6)
    }
  }
}
