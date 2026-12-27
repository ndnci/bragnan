# Coding agents

You already have Claude Code, Codex or another coding agent on your computer? Your assistant can give it work: “have the search of my site
repaired and tested”. And Bragnan can answer you in your code editor.

## Give work to your coding agent

You ask your assistant, from anywhere, also from your phone. It writes the work, you approve it, and the coding agent does it on your
computer, in the folder of the project. Your assistant then tells you what it did.

**It is your own agent, on your own account.** You installed it and signed in to it. Bragnan does neither, and what it uses is counted by its
maker, as when you use it yourself.

### Turn it on

1. An administrator turns on **Administration → Features → Coding agents on people's computers**. It is off at first.
2. [Connect your computer](computers.md#connect-a-computer), if it is not done.
3. On that computer, add the folder of your project with **Read and change**.
4. Under **This computer → Coding agents**, choose who asks you before a work is given to yours. Without a window:

```sh
bragnan computer allow ~/projects/site --write
bragnan computer agent                       # those that are on this computer
bragnan computer agent claude --ask app      # allow this one, with your approval in Bragnan
bragnan computer agent claude --remove       # take it back
```

The choices are [those of folders and programs](computers.md#who-asks-you-and-when).

### Which ones

Bragnan starts them by the Agent Client Protocol. It looks for the program below, where people usually install programs; with
`--path`, you say where it is.

| Agent | Program |
|---|---|
| Antigravity | `agy` |
| Claude Code | `claude-agent-acp`, from the npm package `@agentclientprotocol/claude-agent-acp` |
| Codex | `codex-acp`, from the npm package `@agentclientprotocol/codex-acp` |
| Copilot CLI | `copilot` |
| Cursor CLI | `cursor-agent` |
| Gemini CLI | `gemini`; Google keeps it for companies and paid keys, and offers Antigravity to others |
| Goose | `goose` |
| Grok | `grok` |
| Mistral Vibe | `vibe-acp` |
| OpenCode | `opencode` |

Start it once by yourself in a terminal first, to sign in.

### What it may do

- **It works in the folder of the work**, and reads and changes files there without asking you again.
- **Before a command, an address, or a file elsewhere**, it asks, and the question comes on your computer with the whole command. No answer in
  5 minutes is no, and nobody is asked again for that work. You can let an agent start commands by itself; Bragnan
  asks all the same once the request has read something from outside.
- **A project can have settings of its own** for coding agents, and they can start commands by themselves. The computer asks whether you trust
  them, and asks again when they change. Look at them before you say yes to a project that somebody else wrote.
- **It works 40 minutes at most**, one work at a time on a computer. What it changed stays when it is stopped.
- **It remembers nothing** of the work before, and does not see your conversation: your assistant writes all that it needs.

**A coding agent is not held inside the folder.** It runs as you do. Bragnan passes on the questions it asks, and cannot hold back an agent that does
not ask. Keep your project in Git, so that you see what changed and can go back.

What it did is in the request, in **My Bragnan → My computers**, and in the journal of the computer.

## Bragnan in your code editor

Editors that speak the same protocol can talk to Bragnan too: Zed, those of JetBrains, and others such as Neovim, Emacs or VS Code with an
extension. What you ask there is a topic of your Bragnan: you find it again on the web and on your phone.

1. [Install the terminal program](terminal.md#install-it) and [pair the computer](terminal.md#pair-this-computer).
2. Tell your editor to start `bragnan acp`.

In **Zed**, **Agent Settings → External Agents → Add Agent → Add Custom Agent**, or in its settings file:

```json
{
  "agent_servers": {
    "Bragnan": { "type": "custom", "command": "bragnan", "args": ["acp"], "env": {} }
  }
}
```

In an editor of **JetBrains**, **AI Chat → ⋯ → Add Custom Agent** opens `~/.jetbrains/acp.json`:

```json
{
  "agent_servers": {
    "Bragnan": { "command": "/home/you/.local/bin/bragnan", "args": ["acp"], "env": {} }
  }
}
```

Write the whole path of the program when the editor does not find it.

What is particular there:

- Files and selections that you put in a message are sent with it, and cut when they are too long for one message.
- Bragnan does not use what the editor offers to change your files. For work in the project, allow the folder in
  [Bragnan on your computer](computers.md).
- An approval is asked in the editor, for this time only. **One that cannot be undone is answered in Bragnan**: an editor can be set to say yes to everything
  by itself.
- When you close the editor, a request goes on alone. You find it in Bragnan.

Design: [ADR-0213](../architecture/adr/0213-coding-agents.md).
