#!/usr/bin/env node
/**
 * 极简 Chrome DevTools Protocol 客户端（M3 Android AVD 验收自动化用，**仅测试脚本**）。
 *
 * 用途：debug 构建的 Tauri WebView 暴露 DevTools socket，验收脚本通过 CDP 在页面内
 * 执行 JS（点击按钮/读取文案），避免依赖屏幕坐标点击。不参与产品代码、不随包发布。
 *
 * 用法（先在宿主 adb forward）：
 *   adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>
 *   node scripts/m3/cdp.mjs --port 9222 "document.title"
 */
import net from "node:net";
import http from "node:http";
import crypto from "node:crypto";

function httpJson(port, path) {
  return new Promise((resolve, reject) => {
    const request = http.get({ host: "127.0.0.1", port, path, timeout: 5000 }, (response) => {
      let body = "";
      response.setEncoding("utf8");
      response.on("data", (chunk) => (body += chunk));
      response.on("end", () => {
        try {
          resolve(JSON.parse(body));
        } catch {
          reject(new Error("JSON 解析失败: " + body.slice(0, 200)));
        }
      });
    });
    request.on("error", reject);
    request.on("timeout", () => request.destroy(new Error("HTTP 超时")));
  });
}

function connectWebSocket(url) {
  return new Promise((resolve, reject) => {
    const parsed = new URL(url);
    const key = crypto.randomBytes(16).toString("base64");
    const socket = net.connect(Number(parsed.port), parsed.hostname, () => {
      socket.write(
        `GET ${parsed.pathname}${parsed.search} HTTP/1.1\r\n` +
          `Host: ${parsed.host}\r\n` +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          `Sec-WebSocket-Key: ${key}\r\n` +
          "Sec-WebSocket-Version: 13\r\n\r\n",
      );
    });
    let handshake = Buffer.alloc(0);
    const onData = (chunk) => {
      handshake = Buffer.concat([handshake, chunk]);
      const index = handshake.indexOf("\r\n\r\n");
      if (index < 0) return;
      const head = handshake.subarray(0, index).toString();
      if (!head.includes("101")) {
        reject(new Error("WebSocket 握手失败: " + head.split("\r\n")[0]));
        socket.destroy();
        return;
      }
      socket.off("data", onData);
      resolve({ socket, rest: handshake.subarray(index + 4) });
    };
    socket.on("data", onData);
    socket.on("error", reject);
  });
}

function encodeTextFrame(text) {
  const payload = Buffer.from(text, "utf8");
  const mask = crypto.randomBytes(4);
  let header;
  if (payload.length < 126) {
    header = Buffer.from([0x81, 0x80 | payload.length]);
  } else if (payload.length < 65536) {
    header = Buffer.alloc(4);
    header[0] = 0x81;
    header[1] = 0x80 | 126;
    header.writeUInt16BE(payload.length, 2);
  } else {
    header = Buffer.alloc(10);
    header[0] = 0x81;
    header[1] = 0x80 | 127;
    header.writeBigUInt64BE(BigInt(payload.length), 2);
  }
  const masked = Buffer.alloc(payload.length);
  for (let i = 0; i < payload.length; i += 1) masked[i] = payload[i] ^ mask[i % 4];
  return Buffer.concat([header, mask, masked]);
}

function createFrameReader(initial, waitMs) {
  let buffer = initial;
  const frames = [];
  const waiters = [];
  const flush = () => {
    while (true) {
      if (buffer.length < 2) return;
      const first = buffer[0];
      const second = buffer[1];
      const opcode = first & 0x0f;
      const masked = (second & 0x80) !== 0;
      let length = second & 0x7f;
      let offset = 2;
      if (length === 126) {
        if (buffer.length < 4) return;
        length = buffer.readUInt16BE(2);
        offset = 4;
      } else if (length === 127) {
        if (buffer.length < 10) return;
        length = Number(buffer.readBigUInt64BE(2));
        offset = 10;
      }
      let maskKey = null;
      if (masked) {
        if (buffer.length < offset + 4) return;
        maskKey = buffer.subarray(offset, offset + 4);
        offset += 4;
      }
      if (buffer.length < offset + length) return;
      let payload = buffer.subarray(offset, offset + length);
      if (maskKey) {
        const copy = Buffer.alloc(length);
        for (let i = 0; i < length; i += 1) copy[i] = payload[i] ^ maskKey[i % 4];
        payload = copy;
      }
      buffer = buffer.subarray(offset + length);
      if (opcode === 0x9) {
        // ping -> 回 pong（不掩码的简化实现见下）
        continue;
      }
      if (opcode === 0x8) {
        frames.push({ close: true });
        continue;
      }
      if (opcode === 0x1 || opcode === 0x0) {
        frames.push({ text: payload.toString("utf8") });
      }
    }
  };
  const next = () => {
    flush();
    if (frames.length > 0) return Promise.resolve(frames.shift());
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("等待 CDP 响应超时")), waitMs);
      waiters.push((value) => {
        clearTimeout(timer);
        resolve(value);
      });
    });
  };
  const push = (chunk) => {
    buffer = Buffer.concat([buffer, chunk]);
    flush();
    while (frames.length > 0 && waiters.length > 0) {
      waiters.shift()(frames.shift());
    }
  };
  return { next, push };
}

async function evaluate(port, expression, timeoutMs, waitMs) {
  const targets = await httpJson(port, "/json/list");
  const page = targets.find((item) => item.type === "page" && item.webSocketDebuggerUrl);
  if (!page) throw new Error("未找到 WebView 调试页面（/json/list）");
  const { socket, rest } = await connectWebSocket(page.webSocketDebuggerUrl);
  const reader = createFrameReader(rest, waitMs);
  socket.on("data", (chunk) => reader.push(chunk));
  const result = { socket, reader };
  const send = (message) => socket.write(encodeTextFrame(JSON.stringify(message)));
  const next = () => reader.next();
  send({ id: 1, method: "Runtime.enable" });
  // 忽略事件，等待 id=1 的响应。
  for (;;) {
    const frame = await next();
    if (frame.close) throw new Error("CDP 连接被关闭");
    if (!frame.text) continue;
    const message = JSON.parse(frame.text);
    if (message.id === 1) break;
    if (message.id === undefined) continue;
  }
  send({
    id: 2,
    method: "Runtime.evaluate",
    params: {
      expression,
      returnByValue: true,
      awaitPromise: true,
      timeout: timeoutMs ?? waitMs,
      userGesture,
    },
  });
  for (;;) {
    const frame = await next();
    if (frame.close) throw new Error("CDP 连接被关闭");
    if (!frame.text) continue;
    const message = JSON.parse(frame.text);
    if (message.id !== 2) continue;
    result.close = () => socket.destroy();
    if (message.error) throw new Error("CDP 错误: " + JSON.stringify(message.error));
    const evaluation = message.result;
    if (evaluation.exceptionDetails) {
      throw new Error(
        "页面 JS 异常: " +
          (evaluation.exceptionDetails.exception?.description ??
            evaluation.exceptionDetails.text),
      );
    }
    return evaluation.result?.value;
  }
}

const args = process.argv.slice(2);
let port = 9222;
let waitMs = 120000;
let userGesture = false;
const positional = [];
for (let i = 0; i < args.length; i += 1) {
  if (args[i] === "--port") {
    port = Number(args[i + 1]);
    i += 1;
  } else if (args[i] === "--wait-ms") {
    waitMs = Number(args[i + 1]);
    i += 1;
  } else if (args[i] === "--user-gesture") {
    userGesture = true;
  } else {
    positional.push(args[i]);
  }
}
const expression = positional.join(" ");
if (!expression) {
  console.error("用法: node scripts/m3/cdp.mjs --port 9222 \"<JS expression>\"");
  process.exit(2);
}
evaluate(port, expression, waitMs, waitMs)
  .then((value) => {
    if (value === undefined) {
      console.log("undefined");
    } else if (typeof value === "string") {
      console.log(value);
    } else {
      console.log(JSON.stringify(value));
    }
    process.exit(0);
  })
  .catch((error) => {
    console.error(String(error && error.stack ? error.stack : error));
    process.exit(1);
  });
