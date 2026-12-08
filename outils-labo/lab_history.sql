-- LAB ONLY. Synthetic statistics history, to look at the charts of the public site over
-- 1 hour, 24 hours and 30 days without waiting 30 days. Never run it on a real pool:
-- it deletes the recorded statistics of the pool it is given.
--
-- Usage: psql -d DATABASE -v pool=btc-pplns -v miner=ADDRESS -f lab_history.sql
-- Can be run again: it replaces what it wrote.

DELETE FROM poolstats WHERE poolid = :'pool' AND created < now() - interval '3 hours';
DELETE FROM minerstats WHERE poolid = :'pool' AND miner = :'miner'
  AND (created < now() - interval '3 hours' OR worker IN ('atelier-1', 'atelier-2', 'garage'));

-- pool: one row per hour for 30 days, nothing recorded from 290 to 240 hours ago (pool stopped)
INSERT INTO poolstats (poolid, connectedminers, poolhashrate, sharespersecond, networkhashrate, networkdifficulty, blockheight, connectedpeers, created)
SELECT :'pool', 5 + (random()*3)::int, 400 + 60*sin(g/9.0) + 30*random(), 0.5, 7.8e5 + 4e4*sin(g/40.0), 6.8e4 + 6000*floor((720-g)/330.0), 979000, 12, now() - (g || ' hours')::interval
FROM generate_series(3, 720) g WHERE g NOT BETWEEN 240 AND 290;

-- miner: three machines; "garage" stopped 13 to 9 hours ago and 520 to 480 hours ago
INSERT INTO minerstats (poolid, miner, worker, hashrate, sharespersecond, created)
SELECT :'pool', :'miner', w.name, w.base + w.base*0.08*sin(g/5.0 + w.k) + w.base*0.04*random(), 0.3, now() - (g || ' hours')::interval
FROM generate_series(3, 720) g, (VALUES ('atelier-1', 98.0, 1), ('atelier-2', 95.0, 3), ('garage', 42.0, 6)) AS w(name, base, k)
WHERE NOT (w.name = 'garage' AND (g BETWEEN 9 AND 13 OR g BETWEEN 480 AND 520));

-- last three hours: one row every 3 minutes; "garage" stopped 30 to 15 minutes ago
INSERT INTO minerstats (poolid, miner, worker, hashrate, sharespersecond, created)
SELECT :'pool', :'miner', w.name, w.base + w.base*0.06*random(), 0.3, now() - (m || ' minutes')::interval
FROM generate_series(2, 170, 3) m, (VALUES ('atelier-1', 98.0), ('atelier-2', 95.0), ('garage', 42.0)) AS w(name, base)
WHERE NOT (w.name = 'garage' AND m BETWEEN 15 AND 30);
