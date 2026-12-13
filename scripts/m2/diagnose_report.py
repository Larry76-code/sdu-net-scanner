import json, sys, os
sys.path.insert(0, r"F:\sdu-ticket-system\.wt\server\integration")
os.environ.setdefault("DATABASE_URL", "sqlite:///" + os.path.join(os.environ.get("TEMP", "."), "diag.db"))
from ticket.services import net_tool_analyzer
p = json.load(open(r"F:\sdu-ticket-system\.wt\scanner\integration\evidence\step1\m2\e2e\report-dump.json", encoding="utf-8"))
print("top keys:", sorted(p.keys()))
print("schema_version:", p.get("schema_version"), "type:", type(p.get("schema_version")))
try:
    net_tool_analyzer.validate_probe_report(p)
    print("VALIDATE OK")
except Exception as e:
    print("VALIDATE FAIL:", type(e).__name__, "->", e)
if isinstance(p.get("network"), dict): print("network keys:", sorted(p["network"].keys()))
if isinstance(p.get("wifi"), dict): print("wifi keys:", sorted(p["wifi"].keys()))
if isinstance(p.get("location"), dict): print("location keys:", sorted(p["location"].keys()))
if isinstance(p.get("speed"), dict): print("speed keys:", sorted(p["speed"].keys()))
if isinstance(p.get("perf"), dict): print("perf keys:", sorted(p["perf"].keys()))
if isinstance(p.get("system"), dict): print("system keys:", sorted(p["system"].keys()))