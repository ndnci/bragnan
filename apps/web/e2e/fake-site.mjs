// Test-only web site for the browser story of the end-to-end run (scripts/e2e.sh starts it on
// 127.0.0.1:$PORT and lets the code sandbox's browser reach it through the egress proxy). One page
// with a large button that "signs in", for the person to click in the live view.
// Never use it outside tests.
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18094);

const page = `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Test bank</title>
<style>
  body { font: 18px system-ui, sans-serif; margin: 0; padding: 24px; background: #f4f4f4; }
  #sign-in { position: fixed; left: 0; top: 400px; width: 400px; height: 120px; font-size: 24px; }
</style></head>
<body>
  <h1>Sign in to continue</h1>
  <p>Only you can sign in here.</p>
  <button id="sign-in" onclick="document.title = 'Signed in'; document.querySelector('h1').textContent = 'Welcome back'">Sign in</button>
</body>
</html>`;

createServer((req, res) => {
  if (req.method === "GET" && (req.url === "/" || req.url?.startsWith("/?"))) {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" });
    res.end(page);
    return;
  }
  res.writeHead(404, { "content-type": "text/plain" });
  res.end("not found");
}).listen(port, "127.0.0.1", () => console.log(`fake site on 127.0.0.1:${port}`));
