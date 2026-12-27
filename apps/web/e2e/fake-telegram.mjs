// Test-only stand-in for the Telegram Bot API for the end-to-end run (scripts/e2e.sh starts it on
// 127.0.0.1:$PORT and points the worker at it with BRAGNAN_TELEGRAM_API_URL). It implements the
// few methods Bragnan calls, with long polling, and a control API for the tests:
//   POST /control/message {chat_id, text}        a person writes to the bot
//   POST /control/message {chat_id, text, title, from}  a person (`from`) writes in a group, whose id is below zero
//   POST /control/press {chat_id, data, message_id}  a person presses an inline button
//   GET  /control/sent?chat_id=…                  what the bot sent to that chat (oldest first)
// Never use it outside tests.
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18091);
const token = process.env.TOKEN ?? "4242:e2e-bot-token";
const updates = [];
const sent = [];
let nextUpdate = 1;
let nextMessage = 100;
let waiting = [];

async function readJson(req) {
  let data = "";
  for await (const chunk of req) data += chunk;
  return data ? JSON.parse(data) : {};
}

function json(res, status, value) {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(value));
}

const ok = (res, result) => json(res, 200, { ok: true, result });

function push(update) {
  updates.push({ update_id: nextUpdate++, ...update });
  for (const wake of waiting) wake();
  waiting = [];
}

const chat = (id, title) =>
  Number(id) < 0
    ? { id: Number(id), type: "supergroup", title: title ?? "A group" }
    : { id: Number(id), type: "private" };
const person = (id) => ({ id: Number(id), is_bot: false, first_name: "Ada", username: "ada_e2e" });

createServer(async (req, res) => {
  const url = new URL(req.url ?? "/", `http://127.0.0.1:${port}`);
  const body = req.method === "POST" ? await readJson(req) : {};

  if (url.pathname === "/control/message") {
    push({
      message: {
        message_id: nextMessage++,
        chat: chat(body.chat_id, body.title),
        from: person(body.from ?? body.chat_id),
        text: body.text,
      },
    });
    return ok(res, true);
  }
  if (url.pathname === "/control/press") {
    push({
      callback_query: {
        id: `cb-${nextUpdate}`,
        from: person(body.chat_id),
        data: body.data,
        message: { message_id: Number(body.message_id), chat: chat(body.chat_id) },
      },
    });
    return ok(res, true);
  }
  if (url.pathname === "/control/sent") {
    return json(
      res,
      200,
      sent.filter((m) => String(m.body.chat_id ?? "") === url.searchParams.get("chat_id")),
    );
  }

  const prefix = `/bot${token}/`;
  if (!url.pathname.startsWith(prefix))
    return json(res, 401, { ok: false, error_code: 401, description: "Unauthorized" });
  const method = url.pathname.slice(prefix.length);
  switch (method) {
    case "getMe":
      return ok(res, { id: 4242, is_bot: true, first_name: "Bragnan", username: "bragnan_e2e_bot" });
    case "getChatMemberCount":
      return ok(res, 4);
    case "getChatMember":
      return ok(res, { status: "administrator" });
    case "deleteWebhook":
    case "setWebhook":
    case "sendChatAction":
    case "answerCallbackQuery":
      return ok(res, true);
    case "getUpdates": {
      const offset = Number(body.offset ?? 0);
      const pending = () => updates.filter((u) => u.update_id >= offset);
      if (pending().length === 0) {
        // Long polling, shortened: answers as soon as something happens, or after two seconds.
        await new Promise((resolve) => {
          const timer = setTimeout(resolve, 2000);
          waiting.push(() => {
            clearTimeout(timer);
            resolve();
          });
        });
      }
      return ok(res, pending());
    }
    case "sendMessage": {
      const message_id = nextMessage++;
      sent.push({ method, message_id, body });
      return ok(res, { message_id, chat: chat(body.chat_id), text: body.text });
    }
    case "editMessageText":
      sent.push({ method, body });
      return ok(res, true);
    default:
      return json(res, 404, { ok: false, error_code: 404, description: "Not Found" });
  }
}).listen(port, "127.0.0.1");
