#!/usr/bin/env python
"""Generate Step 1 test keys (outside repo) and cross-language contract vectors.

- Private seed / HMAC key -> external secrets file (default F:\\sdu-ticket-system\\.test-secrets\\test-keys.json)
- Vectors committed: canonical JSON cases (secret-free) + signed config envelope (public key + signature only)
- NEVER print or commit private material.
"""
import argparse, base64, hashlib, hmac, json, os, secrets, sys
from datetime import datetime, timezone, timedelta

def b64u(b: bytes) -> str:
    return base64.urlsafe_b64encode(b).decode("ascii").rstrip("=")

def canon(obj) -> bytes:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")

CANON_CASES = [
    ("simple_key_order", {"b": 2, "a": 1}),
    ("nested_sort", {"z": {"y": 1, "x": "中文"}, "a": [], "m": {"q": True, "p": None}}),
    ("unicode_raw_utf8", {"s": "中文✓😀", "k": "值"}),
    ("escaping", {"s": 'quote" backslash\\ newline\n tab\t'}),
    ("control_chars", {"s": "\u0001\u001f"}),
    ("integers", {"max": 9223372036854775807, "min": -9223372036854775808, "zero": 0}),
    ("bool_null", {"t": True, "f": False, "n": None}),
    ("empty_containers", {"arr": [], "obj": {}}),
    ("key_case_order", {"Z": 1, "a": 2, "_x": 3, "0": 4}),
    ("array_order_kept", {"arr": [3, 1, 2]}),
]

TICKET = {"id": 123, "no": "ZX-20260308-0001", "campus_code": "ZX", "status": "new"}
CFG_PAYLOAD = {
    "schema_version": 1,
    "config_id": "CFG-TEST-0001",
    "iat": "2026-12-13T00:00:00Z",
    "exp": "2026-12-20T00:00:00Z",
    "ticket": TICKET,
    "server": {"base_url": "https://net-tool.test.invalid", "upload_path": "/api/net-tool/report"},
    "token": {"value": "TOKEN_PLACEHOLDER", "expires_at": "2026-12-20T00:00:00Z", "jti": "11111111-2222-3333-4444-555555555555"},
    "network": {
        "ssids": ["sdu_net"],
        "campus_cidrs": ["10.0.0.0/8", "202.194.0.0/16"],
        "gateway_cidrs": ["10.0.0.0/8"],
        "campus_dns": ["10.2.12.153"],
    },
    "targets": {"ping": [{"key": "campus_dns", "host": "10.2.12.153"}], "trace": [{"key": "gateway", "host": "10.0.0.1"}]},
    "dns_presets": [{"label": "校内 DNS", "servers": ["10.2.12.153"]}],
    "campuses": [{"code": "ZX", "name": "中心校区"}],
    "collect": {"latency_samples": 10, "traceroute_hops": 30, "traceroute_probes": 5, "speed_down_seconds": 5, "speed_up_seconds": 5},
    "upload": {"max_bytes": 2097152},
    "features": {"location": True, "speed": True, "logs": True},
}
TOKEN_PAYLOAD = {"tid": 123, "jti": "11111111-2222-3333-4444-555555555555", "kid": "test-2026-12", "exp": "2026-12-20T00:00:00Z"}

def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--keys", default=r"F:\sdu-ticket-system\.test-secrets\test-keys.json")
    ap.add_argument("--out", default=None, help="vectors output dir (default <repo>/contract/vectors)")
    ap.add_argument("--force", action="store_true")
    args = ap.parse_args()
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    outdir = args.out or os.path.join(here, "contract", "vectors")
    os.makedirs(outdir, exist_ok=True)
    os.makedirs(os.path.dirname(args.keys), exist_ok=True)

    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
    from cryptography.hazmat.primitives import serialization

    if os.path.exists(args.keys) and not args.force:
        with open(args.keys, "r", encoding="utf-8") as f:
            keys = json.load(f)
        print("[keys] reuse existing:", args.keys)
    else:
        seed = secrets.token_bytes(32)
        sk = Ed25519PrivateKey.from_private_bytes(seed)
        pub = sk.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
        keys = {
            "kid": "test-2026-12",
            "alg": "Ed25519",
            "ed25519_seed_b64": base64.b64encode(seed).decode(),
            "ed25519_public_b64": base64.b64encode(pub).decode(),
            "token_key_b64": base64.b64encode(secrets.token_bytes(32)).decode(),
            "created_at": datetime.now(timezone.utc).isoformat(),
            "warning": "LOCAL TEST ONLY - never commit, never use in production",
        }
        with open(args.keys, "w", encoding="utf-8") as f:
            json.dump(keys, f, indent=2)
        print("[keys] generated:", args.keys)

    seed = base64.b64decode(keys["ed25519_seed_b64"])
    sk = Ed25519PrivateKey.from_private_bytes(seed)
    pub_b64 = keys["ed25519_public_b64"]
    kid = keys["kid"]

    # 1) canonical json vectors (secret-free)
    cases = []
    for name, payload in CANON_CASES:
        cb = canon(payload)
        cases.append({"name": name, "payload": payload, "canonical_utf8": cb.decode("utf-8"),
                      "canonical_sha256": hashlib.sha256(cb).hexdigest()})
    with open(os.path.join(outdir, "canonical-json.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump({"canonical_rule": "json.dumps(obj, sort_keys=True, separators=(",",":"), ensure_ascii=False).encode('utf-8'); no floats in payload",
                   "cases": cases}, f, ensure_ascii=False, indent=2)

    # 2) signed config envelope (public key + signature only)
    payload = dict(CFG_PAYLOAD)
    payload["token"] = {"value": b64u(hmac.new(base64.b64decode(keys["token_key_b64"]), canon(TOKEN_PAYLOAD), hashlib.sha256).digest()), "expires_at": "2026-12-20T00:00:00Z", "jti": TOKEN_PAYLOAD["jti"]}
    cb = canon(payload)
    sig = sk.sign(cb)
    envelope = {"envelope_version": 1, "alg": "Ed25519", "kid": kid, "payload": payload, "sig": b64u(sig)}
    with open(os.path.join(outdir, "config-envelope.test.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump({"note": "Test vector. Verify with public_key_b64 + canonical rule. Private key is NOT committed.",
                   "public_key_b64": pub_b64, "canonical_sha256": hashlib.sha256(cb).hexdigest(),
                   "envelope": envelope}, f, ensure_ascii=False, indent=2)

    # 3) token format example (verification requires external test HMAC key)
    token_key = base64.b64decode(keys["token_key_b64"])
    b64u_payload = b64u(canon(TOKEN_PAYLOAD))
    mac = hmac.new(token_key, ("v1." + b64u_payload + ":" + str(TOKEN_PAYLOAD["tid"])).encode("utf-8"), hashlib.sha256).hexdigest()
    token = "v1." + b64u_payload + "." + mac
    with open(os.path.join(outdir, "token-format.test.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump({"format": "v1.<base64url_nopad(canonical payload_json)>.<hex(hmac_sha256(token_key, 'v1.'+b64u_payload+':'+str(tid)))>",
                   "payload": TOKEN_PAYLOAD, "payload_b64url": b64u_payload, "token": token,
                   "note": "HMAC key is not committed; regenerate with scripts/gen-test-keys.ps1 --force"}, f, ensure_ascii=False, indent=2)

    # 4) fingerprints evidence
    fp = hashlib.sha256(base64.b64decode(pub_b64)).hexdigest()
    evdir = os.path.join(here, "evidence", "step1")
    os.makedirs(evdir, exist_ok=True)
    with open(os.path.join(evdir, "keys-fingerprint.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("# Step 1 test keys fingerprint (public info only; private material is NOT in repo)\n")
        f.write("kid: %s\nalg: Ed25519 (test only)\n" % kid)
        f.write("public_key_b64: %s\n" % pub_b64)
        f.write("public_key_sha256: %s\n" % fp)
        f.write("secrets_path: %s (outside repo, gitignored by location)\n" % args.keys)
        f.write("generated_at: %s\n" % datetime.now(timezone.utc).isoformat())
    print("[ok] vectors:", outdir)
    print("[ok] kid=%s public_sha256=%s" % (kid, fp))
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
