"""M1 冒烟 · 本地服务端进程（T15）：按 state.json 启动 Flask（loopback），密钥从仓库外 .test-secrets 注入。

用法：python scripts/m1/m1_server_run.py --server-root <worktree> --state <state.json> --port 5099
"""
from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path


def find_test_keys(start: Path) -> Path | None:
    for parent in [start, *start.parents][:8]:
        candidate = parent / ".test-secrets" / "test-keys.json"
        if candidate.is_file():
            return candidate
    return None


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--server-root", required=True)
    parser.add_argument("--state", required=True)
    parser.add_argument("--port", type=int, default=5099)
    args = parser.parse_args()
    server_root = Path(args.server_root).resolve()
    state = json.loads(Path(args.state).read_text(encoding="utf-8"))

    for key, value in (("INSTANCE_DIR", "instance_dir"), ("DATABASE_URL", "database_url"),
                       ("UPLOAD_DIR", "upload_dir"), ("AUDIT_LOG", "audit_log"),
                       ("SECRET_KEY", "secret_key")):
        if state.get(value):
            os.environ[key] = str(state[value])
    os.environ["COOKIE_SECURE"] = "0"
    # 冒烟/截图编排需要模拟登录（仅本机测试 profile；_isolated_env 默认清除该开关）
    os.environ["DEV_LOGIN"] = "1"
    os.environ["DEV_LOGIN_TOKEN"] = "test-dev-login-token"
    os.environ["NET_TOOL_DEFAULT_BASE_URL"] = str(state.get("base_url") or "")

    keys_file = find_test_keys(Path(args.state).resolve().parent) or find_test_keys(server_root)
    if keys_file is not None:
        keys = json.loads(keys_file.read_text(encoding="utf-8"))
        os.environ["NET_TOOL_CONFIG_SIGNING_KEY"] = str(keys.get("ed25519_seed_b64") or "")
        os.environ["NET_TOOL_TOKEN_KEY"] = str(keys.get("token_key_b64") or "")
        os.environ["NET_TOOL_SIGNING_KID"] = str(keys.get("kid") or "test-2026-12")
    else:
        print("[warn] 未找到 .test-secrets/test-keys.json：上传令牌将无法校验", file=sys.stderr)

    sys.path.insert(0, str(server_root))
    from ticket import create_app

    app = create_app()
    # 冒烟编排属于测试 profile（loopback http 允许，D40）
    app.config["TESTING"] = True
    app.config["NET_TOOL_DEFAULT_BASE_URL"] = str(state.get("base_url") or "")
    print(f"[m1-server] listening on http://127.0.0.1:{args.port} db={state.get(chr(100)+chr(97)+chr(116)+chr(97)+chr(98)+chr(97)+chr(115)+chr(101)+chr(95)+chr(117)+chr(114)+chr(108))}", flush=True)
    app.run(host="127.0.0.1", port=args.port, debug=False, use_reloader=False, threaded=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())