"""M1 端到端冒烟 · 服务端准备（T15）。

在服务端 worktree 中运行：创建临时库 + 标准账号 + 一张工单，并签发一份**离线签名配置**，
写出 config-envelope.json 与 state.json（供客户端导入/上传、verify 脚本校验）。

用法（PowerShell）:
  $env:PYTHONPATH="…/step0/compat"; $env:TEMP="…\.test-artifacts\tmp"
  F:/SDU-Ticket-System/sdu-ticket-system/.venv/Scripts/python.exe scripts/m1/m1_server_bootstrap.py \
      --server-root F:/sdu-ticket-system/.wt/server/integration --base-url http://127.0.0.1:5099 --out evidence/step1/m1
"""
from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--server-root", required=True, help="服务端仓库/工作树根目录")
    parser.add_argument("--base-url", default="http://127.0.0.1:5099", help="客户端上报基地址（测试用 loopback http）")
    parser.add_argument("--out", default="evidence/step1/m1", help="输出目录")
    parser.add_argument("--title", default="M1 smoke ticket")
    args = parser.parse_args()

    server_root = Path(args.server_root).resolve()
    out_dir = Path(args.out).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    # 必须在导入 ticket 之前设置路径：_isolated_env 会写 DATABASE_URL 等
    sys.path.insert(0, str(server_root))
    sys.path.insert(0, str(server_root / "tests"))
    import _isolated_env  # noqa: F401  （隔离临时库/审计/密钥）
    os.environ["NET_TOOL_DEFAULT_BASE_URL"] = args.base_url

    from ticket import create_app
    from ticket.extensions import db
    from ticket.models import Ticket, User
    from ticket.services import net_tool_config
    import support

    app = create_app()
    # 冒烟编排属于测试 profile：允许 loopback http 作为 server.base_url（D40；生产强制 https）
    app.config["TESTING"] = True
    app.config["NET_TOOL_DEFAULT_BASE_URL"] = args.base_url
    with app.app_context():
        ids = support.reset_db()
        ticket_id = support.make_ticket(ids["U001"], title=args.title)
        ticket = db.session.get(Ticket, ticket_id)
        user = db.session.get(User, ids["U001"])
        assert ticket is not None and user is not None
        envelope = net_tool_config.issue_config(ticket, user=user, ip="127.0.0.1",
                                                mode="offline", base_url=args.base_url)
        db.session.commit()
        ticket_no = str(ticket.ticket_no)
        config = {
            "envelope": envelope,
            "public_key_b64": __import__("ticket.services.net_tool_signing", fromlist=["x"]).public_key_b64(),
            "base_url": args.base_url,
            "ticket_no": ticket_no,
        }
    config_path = out_dir / "config-envelope.json"
    config_path.write_text(json.dumps(config, ensure_ascii=False, indent=2), encoding="utf-8")

    state = {
        "instance_dir": os.environ.get("INSTANCE_DIR"),
        "database_url": os.environ.get("DATABASE_URL"),
        "upload_dir": os.environ.get("UPLOAD_DIR"),
        "audit_log": os.environ.get("AUDIT_LOG"),
        "secret_key": os.environ.get("SECRET_KEY"),
        "base_url": args.base_url,
        "ticket_id": ticket_id,
        "ticket_no": ticket_no,
        "config_path": str(config_path),
        "net_tool_signing_kid": os.environ.get("NET_TOOL_SIGNING_KID"),
    }
    state_path = out_dir / "state.json"
    state_path.write_text(json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"ok": True, "config": str(config_path), "state": str(state_path),
                      "ticket_no": ticket_no, "db": state["database_url"]}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())