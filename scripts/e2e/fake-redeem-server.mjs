#!/usr/bin/env node
/**
 * T20 UI E2E 辅助：假「导入码兑换」服务（API-06 替身）。
 *
 * 只用于本地 E2E：让 App 通过深链（sdunetscanner://import?code=..&srv=..）发起的
 * POST /api/net-tool/import 换取请求返回一份**离线签名信封**（默认取
 * contract/vectors/config-envelope.test.json 的 envelope，kid=test-2026-12，
 * 内置测试公钥可验签），从而在真实 App 中走到「导入确认」页。
 *
 * 不引入任何第三方依赖（Node 内置 http）。
 *
 * 用法：
 *   node scripts/e2e/fake-redeem-server.mjs --port 5099 --envelope <envelope.json> --log <requests.log>
 * 记录：每收到一个请求追加一行 JSON（method/url/body 摘要），供 E2E 断言深链确实到达兑换步骤。
 */
import { createServer } from "node:http";
import { appendFileSync, readFileSync } from "node:fs";

function parseArgs(argv) {
  const args = { port: 5099, envelope: "", log: "" };
  for (let index = 0; index < argv.length; index += 1) {
    const key = argv[index];
    if (key === "--port") args.port = Number.parseInt(argv[++index], 10);
    else if (key === "--envelope") args.envelope = argv[++index];
    else if (key === "--log") args.log = argv[++index];
  }
  return args;
}

const args = parseArgs(process.argv.slice(2));
if (!args.envelope || !args.log) {
  console.error(
    "usage: fake-redeem-server.mjs --port <port> --envelope <envelope.json> --log <requests.log>",
  );
  process.exit(2);
}

const raw = JSON.parse(readFileSync(args.envelope, "utf8"));
// 兼容 {envelope:{...}} 包装与裸信封两种输入。
const envelope = raw.envelope ?? raw;

function record(line) {
  appendFileSync(args.log, JSON.stringify(line) + "\n", "utf8");
  console.log(JSON.stringify(line));
}

const server = createServer((req, res) => {
  let body = "";
  req.on("data", (chunk) => {
    body += chunk;
  });
  req.on("end", () => {
    record({
      at: new Date().toISOString(),
      method: req.method ?? "",
      url: req.url ?? "",
      contentType: req.headers["content-type"] ?? "",
      body: body.slice(0, 800),
    });
    res.writeHead(200, { "Content-Type": "application/json; charset=utf-8" });
    res.end(JSON.stringify({ config: envelope }));
  });
});

server.on("error", (error) => {
  console.error("fake-redeem-server error:", error.message);
  process.exit(1);
});

server.listen(args.port, "127.0.0.1", () => {
  console.log("listening on 127.0.0.1:" + args.port);
});
