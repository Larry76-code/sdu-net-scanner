import json, sys, os
sys.path.insert(0, r"F:\sdu-ticket-system\.wt\server\integration")
from ticket.services import net_tool_analyzer
p = json.load(open(r"F:\sdu-ticket-system\.wt\scanner\integration\evidence\step1\m2\e2e\report-dump.json", encoding="utf-8"))
result = net_tool_analyzer.analyze_probe_payload(p)
print("verdict:", result.get("verdict_level"))
print("summary:", (result.get("summary") or "")[:200])
print("issues:", [(i.get("code"), i.get("level")) for i in (result.get("issues") or [])][:10])
sec = result.get("sections") or {}
print("sections keys:", sorted(sec.keys()))
ins = result.get("insights") or {}
print("insights headline:", (ins.get("headline") or "")[:160])