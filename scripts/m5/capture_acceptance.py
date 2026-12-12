"""M5 验收截图（A12/A21/A28）：Playwright 打开本地服务端页面并保存截图。

登录方式：读取 state.json 的 SECRET_KEY/数据库，直接伪造 Flask 会话 cookie（测试 profile 专用，避免依赖 dev-login 表单/CSRF）。
用法：python scripts/m5/capture_acceptance.py --base-url http://127.0.0.1:5099 --out <dir> --state <state.json> [--ticket-id 1] [--username U001]
"""
from __future__ import annotations

import argparse
import json
import sqlite3
from pathlib import Path

from playwright.sync_api import sync_playwright


def make_session_cookie(database_url: str, secret_key: str, username: str) -> str | None:
    path = database_url.replace("sqlite:///", "")
    conn = sqlite3.connect(path)
    try:
        row = conn.execute("select id from users where username = ?", (username,)).fetchone()
    finally:
        conn.close()
    if not row:
        return None
    from flask import Flask
    from flask.sessions import SecureCookieSessionInterface

    app = Flask(__name__)
    app.secret_key = secret_key
    serializer = SecureCookieSessionInterface().get_signing_serializer(app)
    return serializer.dumps({"user_id": int(row[0])})


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base-url", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--state", required=True)
    parser.add_argument("--ticket-id", default="1")
    parser.add_argument("--username", default="U001")
    args = parser.parse_args()
    out = Path(args.out); out.mkdir(parents=True, exist_ok=True)
    base = args.base_url.rstrip("/")
    state = json.loads(Path(args.state).read_text(encoding="utf-8"))
    cookie = make_session_cookie(str(state["database_url"]), str(state["secret_key"]), args.username)
    print("session cookie ready:", cookie is not None)
    results = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True, channel="msedge")
        ctx = browser.new_context(viewport={"width": 1280, "height": 1800}, locale="zh-CN")
        if cookie:
            ctx.add_cookies([{"name": "session", "value": cookie, "domain": "127.0.0.1", "path": "/"}])
        page = ctx.new_page()
        page.goto(base + "/net-tool", wait_until="networkidle")
        page.screenshot(path=str(out / "A21-download-page.png"), full_page=True)
        results.append({"case": "A21", "url": page.url, "title": page.title(), "shot": "A21-download-page.png"})
        page.goto(base + "/net-tool/upload", wait_until="networkidle")
        up_text = page.inner_text("body")[:1500]
        page.screenshot(path=str(out / "A28-web-upload.png"), full_page=True)
        results.append({"case": "A28", "url": page.url, "title": page.title(), "shot": "A28-web-upload.png",
                        "has_upload_form": ("上传" in up_text)})
        page.goto(f"{base}/tickets/{args.ticket_id}", wait_until="networkidle")
        page.wait_for_timeout(1200)
        body = page.inner_text("body")[:8000]
        has_probe = ("网络诊断" in body) or ("DIAG-" in body) or ("探针" in body) or ("诊断报告" in body)
        page.screenshot(path=str(out / "A12-ticket-probe.png"), full_page=True)
        results.append({"case": "A12", "url": page.url, "has_probe_marker": has_probe, "shot": "A12-ticket-probe.png"})
        browser.close()
    (out / "screenshots.json").write_text(json.dumps(results, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(results, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())