#!/usr/bin/env python3
"""Open N Stratum connections (subscribe + authorize, no shares) and keep them open.
HOLD_SECONDS counts from the start: allow N/80 seconds for the connections to be opened.
usage: stratum_load.py HOST PORT ADDRESS N HOLD_SECONDS [PASSWORD]
Prints how many were authorized, how many received jobs, and how long the last job
broadcast took to reach all of them (spread between first and last client)."""
import asyncio, json, resource, sys, time
host, port, addr, n, hold = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4]), float(sys.argv[5])
password = sys.argv[6] if len(sys.argv) > 6 else 'x'
_soft, _hard = resource.getrlimit(resource.RLIMIT_NOFILE); resource.setrlimit(resource.RLIMIT_NOFILE, (_hard, _hard))
stats = {'connected': 0, 'authorized': 0, 'refused': 0, 'closed': 0, 'errors': 0}
last_notify = {}; notifies = [0]; end_at = time.time() + hold

async def client(i):
    try:
        # One loopback source address per client: the fork limits connections per client address.
        src = '127.%d.%d.%d' % (1 + i // 65536, (i // 256) % 256, i % 256)
        r, w = await asyncio.wait_for(asyncio.open_connection(host, port, local_addr=(src, 0)), 20)
    except Exception:
        stats['errors'] += 1; return
    stats['connected'] += 1
    try:
        w.write((json.dumps({'id': 1, 'method': 'mining.subscribe', 'params': ['loadtest/1.0']}) + '\n').encode())
        w.write((json.dumps({'id': 2, 'method': 'mining.authorize', 'params': ['%s.w%05d' % (addr, i), password]}) + '\n').encode())
        await w.drain()
        while time.time() < end_at:
            try:
                line = await asyncio.wait_for(r.readline(), max(0.1, end_at - time.time()))
            except asyncio.TimeoutError:
                break
            if not line:
                stats['closed'] += 1; break
            try:
                m = json.loads(line)
            except ValueError:
                continue
            if m.get('id') == 2:
                stats['authorized' if m.get('result') else 'refused'] += 1
            elif m.get('method') == 'mining.notify':
                last_notify[i] = time.time(); notifies[0] += 1
    except Exception:
        stats['errors'] += 1
    finally:
        w.close()

async def main():
    tasks = []
    for i in range(n):
        tasks.append(asyncio.create_task(client(i)))
        if i % 20 == 19:
            await asyncio.sleep(0.25)   # 80 per second: under the fork's pool-wide admission rate
    await asyncio.gather(*tasks)
    out = dict(stats); out['notify_total'] = notifies[0]
    if last_notify:
        newest = max(last_notify.values())
        wave = [t for t in last_notify.values() if newest - t < 5]
        out['last_job_reached'] = len(wave); out['last_job_spread_s'] = round(max(wave) - min(wave), 3)
    print(json.dumps(out))

asyncio.run(main())
