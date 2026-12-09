// Preloaded in sandbox runs that have network (NODE_OPTIONS, ADR-0026): Node.js 20's fetch ignores
// HTTP(S)_PROXY, so route it through the run's egress proxy, the only way out.
"use strict";
const proxy = process.env.HTTPS_PROXY || process.env.HTTP_PROXY;
if (proxy) {
  try {
    const { setGlobalDispatcher, ProxyAgent } = require("undici");
    setGlobalDispatcher(new ProxyAgent(proxy));
  } catch {
    // Without undici, fetch has no way out: the run fails to connect, as without network.
  }
}
