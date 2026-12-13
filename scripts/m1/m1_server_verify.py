"""M1 端到端冒烟 · 服务端校验（T15）：确认客户端上传的 probe 报告已入库并绑定工单。

用法：python scripts/m1/m1_server_verify.py --server-root <worktree> --state evidence/step1/m1/state.json
"""
from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--server-root", required=True)
    parser.add_argument("--state", required=True)
    args = parser.parse_args()
    server_root = Path(args.server_root).resolve()
    state = json.loads(Path(args.state).read_text(encoding="utf-8"))

    for key, value in (("INSTANCE_DIR", "instance_dir"), ("DATABASE_URL", "database_url"),
                       ("UPLOAD_DIR", "upload_dir"), ("AUDIT_LOG", "audit_log"),
                       ("SECRET_KEY", "secret_key")):
        if state.get(value):
            os.environ[key] = str(state[value])
    os.environ["COOKIE_SECURE"] = "0"
    os.environ["NET_TOOL_DEFAULT_BASE_URL"] = str(state.get("base_url") or "")

    sys.path.insert(0, str(server_root))
    from ticket import create_app
    from ticket.extensions import db
    from ticket.models import DiagnosticReport, NetToolUpload

    app = create_app()
    with app.app_context():
        ticket_id = int(state["ticket_id"])
        reports = (DiagnosticReport.query
                   .filter_by(ticket_id=ticket_id, source="probe")
                   .order_by(DiagnosticReport.id.desc()).all())
        uploads = (NetToolUpload.query
                   .filter_by(ticket_id=ticket_id)
                   .order_by(NetToolUpload.id.desc()).all())
        result = {
            "ok": bool(reports),
            "ticket_id": ticket_id,
            "ticket_no": state.get("ticket_no"),
            "probe_report_count": len(reports),
            "reports": [{"id": r.id, "code": r.code, "verdict_level": r.verdict_level,
                         "summary": (r.summary or "")[:120], "bytes": len(r.payload_json or ""),
                         "tool_version": r.tool_version, "schema_version": r.schema_version}
                        for r in reports[:3]],
            "uploads": [{"id": u.id, "status": u.status, "report_id": u.report_id,
                         "bytes": u.bytes, "platform": u.platform} for u in uploads[:3]],
        }
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result["ok"] else 2


if __name__ == "__main__":
    raise SystemExit(main())