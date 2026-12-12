"""M3/T22 验收证据：导出服务端已入库的 probe 报告 JSON（供逐字段核对契约）。

用法：
  python scripts/m3/dump-report.py --server-root <server worktree> --state <state.json> \
      --platform android --out evidence/step1/m3/android-report.json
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
    parser.add_argument("--platform", default="android")
    parser.add_argument("--out", required=True)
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
    from ticket.models import DiagnosticReport, NetToolUpload

    app = create_app()
    with app.app_context():
        upload = (NetToolUpload.query
                  .filter_by(platform=args.platform)
                  .order_by(NetToolUpload.id.desc()).first())
        if upload is None:
            print(json.dumps({"ok": False, "error": "no upload for platform"}, ensure_ascii=False))
            return 2
        report = DiagnosticReport.query.get(upload.report_id)
        if report is None:
            print(json.dumps({"ok": False, "error": "report missing"}, ensure_ascii=False))
            return 2
        summary = {
            "ok": True,
            "upload_id": upload.id,
            "report_id": report.id,
            "platform": upload.platform,
            "code": report.code,
            "verdict_level": report.verdict_level,
            "schema_version": report.schema_version,
            "tool_version": report.tool_version,
            "bytes": len(report.payload_json or ""),
        }
        Path(args.out).write_text(report.payload_json or "{}", encoding="utf-8")
        print(json.dumps(summary, ensure_ascii=False, indent=2))
        return 0


if __name__ == "__main__":
    raise SystemExit(main())
