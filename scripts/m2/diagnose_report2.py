import json, sys, os
sys.path.insert(0, r"F:\sdu-ticket-system\.wt\server\integration")
os.environ.setdefault("TEMP", os.environ.get("TEMP", "."))
from ticket.services import net_tool_report, net_tool_signing, net_tool_analyzer
raw = open(r"F:\sdu-ticket-system\.wt\scanner\integration\evidence\step1\m2\e2e\report-dump.json", "rb").read()
print("bytes:", len(raw))
def find_floats(v, path="report"):
    if isinstance(v, float): print("FLOAT:", path, v); return
    if isinstance(v, list): [find_floats(x, path+"[]") for x in v]
    if isinstance(v, dict): [find_floats(x, path+"."+k) for k, x in v.items()]
p = json.loads(raw.decode("utf-8"))
find_floats(p)
for fn in ("parse_report",):
    try:
        out = getattr(net_tool_report, fn)(raw)
        print(fn, "OK, keys:", len(out))
    except Exception as e:
        print(fn, "FAIL:", type(e).__name__, "->", getattr(e, "error_code", ""), getattr(e, "status", ""), str(e)[:300])