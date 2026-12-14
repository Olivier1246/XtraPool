#!/usr/bin/env python3
"""Lab: log in to a Zecnero pool port like XMRig, submit nothing, count the works received."""
import json, socket, sys, time
port, addr, secs = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
s = socket.create_connection(('127.0.0.1', port)); s.settimeout(1)
s.sendall((json.dumps({"id": 1, "jsonrpc": "2.0", "method": "login", "params": {"login": addr + ".watch", "pass": "x", "agent": "jobwatch/1"}}) + "\n").encode())
buf, jobs, t0 = b"", [], time.time()
while time.time() - t0 < secs:
    try: d = s.recv(65536)
    except socket.timeout: continue
    if not d: break
    buf += d
    while b"\n" in buf:
        line, buf = buf.split(b"\n", 1)
        m = json.loads(line)
        j = m.get("result", {}).get("job") if isinstance(m.get("result"), dict) else (m.get("params") if m.get("method") == "job" else None)
        if j: jobs.append((round(time.time() - t0, 1), j.get("height"), j.get("blob", "")[72:84]))
print("works received in %d s: %d" % (secs, len(jobs)))
print("heights:", sorted({h for _, h, _ in jobs}), "at seconds:", [t for t, _, _ in jobs][:30])
