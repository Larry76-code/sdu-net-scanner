"""M5 验收截图（A12/A21/A28）：Playwright 打开本地服务端页面并保存截图。

用法：python scripts/m5/capture_acceptance.py --base-url http://127.0.0.1:5099 --out evidence/step1/acceptance [--ticket-id 1]
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

from playwright.sync_api import sync_playwright


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base-url", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--ticket-id", default="1")
    parser.add_argument("--username", default="U001")
    parser.add_argument("--token", default="test-dev-login-token")
    args = parser.parse_args()
    out = Path(args.out); out.mkdir(parents=True, exist_ok=True)
    base = args.base_url.rstrip("/")
    results = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True, channel="msedge")
        ctx = browser.new_context(viewport={"width": 1280, "height": 1800}, locale="zh-CN")
        page = ctx.new_page()
        # A21 公开下载页（未登录）
        page.goto(base + "/net-tool", wait_until="networkidle")
        page.screenshot(path=str(out / "A21-download-page.png"), full_page=True)
        results.append({"case": "A21", "url": page.url, "title": page.title(), "shot": "A21-download-page.png"})
        # dev-login：/auth/dev-login 是表单式入口，用 context.request POST 建立会话（共享 cookie）
        resp = ctx.request.post(
            f"{base}/auth/dev-login",
            form={"u": args.username, "token": args.token},
            max_redirects=5,
        )
        logged_in = resp.status < 400
        # A28 网页兜底上传入口（dev-login 后）
        page.goto(base + "/net-tool/upload", wait_until="networkidle")
        page.screenshot(path=str(out / "A28-web-upload.png"), full_page=True)
        results.append({"case": "A28", "logged_in": logged_in, "login_status": resp.status, "url": page.url, "title": page.title(), "shot": "A28-web-upload.png"})
        # A12 工单详情展示 probe 报告（若已有上传的报告）
        page.goto(f"{base}/tickets/{args.ticket_id}", wait_until="networkidle")
        page.wait_for_timeout(1200)
        body = page.inner_text("body")[:4000]
        has_probe = ("网络诊断" in body) or ("DIAG-" in body) or ("探针" in body)
        page.screenshot(path=str(out / "A12-ticket-probe.png"), full_page=True)
        results.append({"case": "A12", "url": page.url, "has_probe_marker": has_probe, "shot": "A12-ticket-probe.png"})
        browser.close()
    (out / "screenshots.json").write_text(json.dumps(results, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(results, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())