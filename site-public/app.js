/* XtraPool public site.
 *
 * Reads two things, both served from the same origin:
 *   site.json   written by the administration service: pool name, which coins are
 *               listed, how each pool is mined right now, the operator's message for
 *               the news ticker and whether the payments are suspended;
 *   /api/...    Miningcore's public, read-only API;
 *   external.json   written by the installer: pools that run beside Miningcore (Lataris'
 *               and FIZZY's own pool programs), each with the address of its statistics
 *               on this site.
 *
 * No dependency, no external request. Every value coming from the API is put in
 * the page with textContent, never as HTML.
 */
(() => {
  'use strict';

  const DEMO = window.XTRAPOOL_DEMO || null;   // only defined in the demonstration build
  const REFRESH_MS = 30000;
  const PAGE_SIZE = 15;
  const HOME_BLOCKS = 100;   // the most blocks Miningcore gives in one answer

  const view = document.getElementById('view');
  const banner = document.getElementById('banner');
  const news = document.getElementById('news');
  const updated = document.getElementById('updated');
  const contact = document.getElementById('contact');

  /** site.json, pools by id, and the user's choices on the current page. */
  const S = {
    site: null, pools: new Map(), mode: {}, lookup: { pool: '', address: '' },
    range: { pool: 'day', miner: 'day' },                 // period shown by the charts
    calc: { pool: '', rate: '', unit: null, reward: '' }, // what was typed in the calculator
    loadedAt: 0, error: '', coreError: '',
    ext: [], extStats: new Map(), extPool: new Map(),     // pools beside Miningcore, their statistics, their miner service
    seen: null, apiDown: false,                           // the last site.json read, even when Miningcore's API did not answer
    lastBlocks: [],                                       // the latest block of each coin, kept by the home page for the ticker
  };

  // ------------------------------------------------------------ small helpers

  /** el('td', {class: 'r'}, 'text', node, ...) — children are text or nodes. */
  function el(tag, attrs, ...children) {
    const node = document.createElement(tag);
    for (const [key, value] of Object.entries(attrs || {})) {
      if (value === null || value === undefined || value === false) continue;
      if (key === 'class') node.className = value;
      else if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
      else node.setAttribute(key, value === true ? '' : value);
    }
    for (const child of children.flat()) {
      if (child === null || child === undefined || child === false) continue;
      node.append(child.nodeType ? child : document.createTextNode(String(child)));
    }
    return node;
  }

  function store(key, value) {
    try {
      if (value === undefined) return localStorage.getItem(key);
      localStorage.setItem(key, value);
    } catch (_) { /* storage unavailable: choices simply are not remembered */ }
    return null;
  }

  async function getJSON(path) {
    if (DEMO) {
      const key = path.split('?')[0];
      if (!(key in DEMO)) throw new Error('address unknown in the demonstration data');
      return JSON.parse(JSON.stringify(DEMO[key]));
    }
    const response = await fetch(path, { headers: { Accept: 'application/json' }, cache: 'no-store' });
    if (response.status === 404) throw new Error('not found');
    if (!response.ok) throw new Error('error ' + response.status);
    return response.json();
  }

  const nf = (digits) => new Intl.NumberFormat('en-US', { maximumFractionDigits: digits });

  function fmtNumber(value, digits = 2) {
    const n = Number(value);
    if (!Number.isFinite(n)) return '—';
    if (n !== 0 && Math.abs(n) < 0.001) return n.toExponential(2);
    return nf(digits).format(n);
  }

  // Equihash work is counted in solutions (Sol/s), which is what Miningcore and the node publish.
  function fmtHashrate(value, api) {
    const unit = api && api.coin && api.coin.family === 'equihash' ? 'Sol/s' : 'H/s';
    let n = Number(value);
    if (!Number.isFinite(n) || n <= 0) return '0 ' + unit;
    const units = ['', 'k', 'M', 'G', 'T', 'P', 'E', 'Z'];
    let i = 0;
    while (n >= 1000 && i < units.length - 1) { n /= 1000; i += 1; }
    return (n < 0.01 ? n.toExponential(2) : nf(2).format(n)) + ' ' + units[i] + unit;
  }

  function fmtAmount(value, symbol) {
    const n = Number(value);
    if (!Number.isFinite(n)) return '—';
    return nf(8).format(n) + (symbol ? ' ' + symbol : '');
  }

  function fmtDate(iso) {
    const date = new Date(iso);
    if (!iso || Number.isNaN(date.getTime())) return '—';
    return date.toLocaleString('en-US', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit', hour12: false });
  }

  function fmtAgo(iso) {
    const date = new Date(iso);
    if (!iso || Number.isNaN(date.getTime())) return '—';
    const seconds = Math.max(0, (Date.now() - date.getTime()) / 1000);
    if (seconds < 90) return Math.round(seconds) + ' s ago';
    if (seconds < 5400) return Math.round(seconds / 60) + ' min ago';
    if (seconds < 172800) return Math.round(seconds / 3600) + ' h ago';
    return Math.round(seconds / 86400) + ' d ago';
  }

  function fmtPercent(ratio) {
    const n = Number(ratio) * 100;
    if (!Number.isFinite(n)) return '—';
    if (n >= 10) return nf(0).format(n) + '%';
    return new Intl.NumberFormat('en-US', { maximumSignificantDigits: 2 }).format(n) + '%';
  }

  /** 146,500,000,000,000 -> "146.5 T": difficulties and best shares. */
  function fmtCompact(value) {
    let n = Number(value);
    if (!Number.isFinite(n)) return '—';
    if (n !== 0 && Math.abs(n) < 0.01) return n.toExponential(2);
    const units = ['', ' k', ' M', ' G', ' T', ' P', ' E'];
    let i = 0;
    while (Math.abs(n) >= 1000 && i < units.length - 1) { n /= 1000; i += 1; }
    return nf(2).format(n) + units[i];
  }

  function fmtDuration(days) {
    if (!Number.isFinite(days) || days <= 0) return '—';
    if (days >= 730) return nf(0).format(days / 365) + ' years';
    if (days >= 2) return nf(0).format(days) + ' days';
    if (days * 24 >= 2) return nf(0).format(days * 24) + ' hours';
    const minutes = Math.round(days * 1440);
    if (minutes < 1) return 'less than a minute';
    return minutes + (minutes > 1 ? ' minutes' : ' minute');
  }

  /** "12.5" or "12,5" typed in a form: a comma is read as the decimal mark. */
  const parseDecimal = (text) => {
    const n = Number(String(text).trim().replace(/\s/g, '').replace(',', '.'));
    return Number.isFinite(n) && n > 0 ? n : 0;
  };

  const shorten = (text, head = 10, tail = 8) =>
    !text ? '—' : text.length <= head + tail + 1 ? text : text.slice(0, head) + '…' + text.slice(-tail);

  /** Only http(s) links from the API are turned into links. */
  function extLink(url, label) {
    if (typeof url === 'string' && /^https?:\/\//i.test(url)) {
      return el('a', { href: url, rel: 'noopener noreferrer', target: '_blank', class: 'num' }, label);
    }
    return el('span', { class: 'num' }, label);
  }

  /** `text` is the text to copy, or a function giving it at the moment of the click. */
  function copyButton(text) {
    const button = el('button', { type: 'button', class: 'btn ghost small' }, 'Copy');
    button.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(typeof text === 'function' ? text() : text);
        button.textContent = 'Copied';
      } catch (_) {
        button.textContent = 'Copy failed';
      }
      setTimeout(() => { button.textContent = 'Copy'; }, 1800);
    });
    return button;
  }

  // ------------------------------------------------------------ what the visitor typed
  //
  // A wallet address and a worker name per coin, kept in this browser only (nothing is
  // sent anywhere), so that the values to copy come out complete. What does not look like
  // an address or a name is neither kept nor shown in a command.

  const ADDRESS_OK = /^[A-Za-z0-9:_.-]{1,512}$/;
  const WORKER_OK = /^[A-Za-z0-9_.-]{1,32}$/;
  const kept = (key, pattern) => { const value = store(key) || ''; return pattern.test(value) ? value : ''; };
  const keptAddress = (coinKey) => kept('xp-addr-' + coinKey, ADDRESS_OK);
  const keptWorker = (coinKey) => kept('xp-worker-' + coinKey, WORKER_OK);
  const keepAddress = (coinKey, value) => { if (value === '' || ADDRESS_OK.test(value)) store('xp-addr-' + coinKey, value); };

  /**
   * One labelled field. `onChange` runs at each keystroke, after the value was kept (or
   * forgotten when the field is emptied). An unusable value is not kept: the field says so.
   */
  function keptField(id, label, storeKey, pattern, initial, placeholder, maxlength, hint, onChange) {
    const input = el('input', { id, type: 'text', value: initial, placeholder, autocomplete: 'off', spellcheck: 'false', maxlength: String(maxlength) });
    const note = el('span', { class: 'hint bad', hidden: true }, hint);
    input.addEventListener('input', () => {
      const value = input.value.trim();
      const usable = value === '' || pattern.test(value);
      note.hidden = usable;
      if (usable) store(storeKey, value);
      onChange();
    });
    return { input, node: el('label', { class: 'grow' }, label, input, note), value: () => { const v = input.value.trim(); return pattern.test(v) ? v : ''; } };
  }

  /** The two fields of a "Connect your miner" box. `fallback` is an address typed on "My miner". */
  function identityFields(coinKey, symbol, fallback, onChange) {
    const address = keptField('connect-address', 'Wallet address', 'xp-addr-' + coinKey, ADDRESS_OK,
      keptAddress(coinKey) || (ADDRESS_OK.test(fallback || '') ? fallback : ''), 'Your ' + (symbol || 'wallet') + ' address', 512,
      'Letters, digits and : _ . - only.', onChange);
    const worker = keptField('connect-worker', 'Worker name', 'xp-worker-' + coinKey, WORKER_OK, keptWorker(coinKey), 'for example rig1', 32,
      'Letters, digits and _ . - only, 32 at most.', onChange);
    worker.node.className = '';
    return { address, worker, node: el('div', { class: 'lookup identity' }, address.node, worker.node) };
  }

  // ------------------------------------------------------------ model

  const SCHEME_LABEL = { SOLO: 'Solo', PPLNS: 'PPLNS', PROP: 'PROP', PPS: 'PPS' };
  const schemeLabel = (scheme) => SCHEME_LABEL[scheme] || scheme;
  const visibleCoins = () => S.site.coins.filter((c) => c.state === 'on');
  const coinByKey = (key) => S.site.coins.find((c) => c.coin === key);
  const sitePool = (id) => S.site.coins.flatMap((c) => c.pools).find((p) => p.id === id);
  const coinOfPool = (id) => S.site.coins.find((c) => c.pools.some((p) => p.id === id));
  const symbolOf = (coin) => {
    const api = coin.pools.map((p) => S.pools.get(p.id)).find(Boolean);
    return api && api.coin ? api.coin.symbol || api.coin.type : '';
  };
  const stratumHost = () => S.site.stratumHost || location.hostname || 'pool-address';

  async function loadCore() {
    // site.json is kept on its own: the ticker still gives the operator's message, and says
    // that the pools are offline, while Miningcore's API does not answer.
    const asked = [
      getJSON('site.json').then((doc) => { S.seen = doc; return doc; }),
      getJSON('/api/pools').then((doc) => { S.apiDown = false; return doc; }, (error) => { S.apiDown = true; throw error; }),
    ];
    await Promise.allSettled(asked);   // both answers are in before the first failure is reported
    const [site, pools] = await Promise.all(asked);
    S.site = site;
    S.pools = new Map((pools.pools || []).map((p) => [p.id, p]));
    S.loadedAt = Date.now();
    document.title = site.poolName;
    await loadExternal();
  }

  // ------------------------------------------------------------ pools beside Miningcore
  //
  // Lataris has its own pool protocol and its own pool program (ltr-pool), which Miningcore
  // does not serve. Such a pool is declared in external.json and publishes one document of
  // current figures; nothing per miner, no history. A missing or unreadable file, or a pool
  // that does not answer, never stops the rest of the site.

  const LTR_UNIT = 100000000;   // base units in one LTR
  const EXT_KINDS = ['ltr-pool', 'fizzy-pool', 'canary-pool', 'shear-pool', 'nostra-pool', 'covenant-pool', 'imoney-pool'];

  function validExternal(p) {
    return p && typeof p === 'object' && EXT_KINDS.includes(p.kind)
      && typeof p.id === 'string' && /^[a-z0-9-]{1,32}$/.test(p.id) && !['miner', 'calculator', 'mineur', 'calculateur'].includes(p.id)
      && typeof p.label === 'string' && p.label.length > 0 && p.label.length <= 40
      && typeof p.symbol === 'string' && /^[A-Z0-9]{1,8}$/.test(p.symbol)
      && typeof p.stats === 'string' && /^\/[a-z0-9\/-]{1,60}$/.test(p.stats)      // a path of this site only
      && Number.isInteger(p.port) && p.port > 0 && p.port < 65536;
  }

  /**
   * A pool of external.json with what the operator chose for it in the administration
   * (site.json, "external"): null when the pool is hidden, else the pool with the values
   * the site is to announce in place of the installer's.
   */
  function withChoice(pool, choices) {
    const c = choices && typeof choices === 'object' && Object.prototype.hasOwnProperty.call(choices, pool.id) ? choices[pool.id] : null;
    if (!c || typeof c !== 'object') return pool;
    if (c.shown === false) return null;
    const out = { ...pool };
    if (typeof c.payoutEvery === 'string' && /^[a-z0-9 ]{1,40}$/.test(c.payoutEvery)) out.payoutEvery = c.payoutEvery;
    if (typeof c.minPayout === 'number' && Number.isFinite(c.minPayout) && c.minPayout > 0) out.minPayout = c.minPayout;
    if (Number.isInteger(c.maturityBlocks) && c.maturityBlocks > 0) out.maturityBlocks = c.maturityBlocks;
    return out;
  }

  async function loadExternal() {
    const declared = await getJSON('external.json').catch(() => null);
    const list = (declared && Array.isArray(declared.pools) ? declared.pools.filter(validExternal) : [])
      .map((p) => withChoice(p, S.site.external)).filter(Boolean);
    S.ext = list.filter((p) => !coinByKey(p.id)).slice(0, 8);
    const object = (value) => (value && typeof value === 'object' ? value : null);
    const [answers, services] = await Promise.all([
      Promise.all(S.ext.map((p) => getJSON(p.stats).catch(() => null))),
      Promise.all(S.ext.map((p) => (sitePath(p.pool) ? getJSON(p.pool).catch(() => null) : null))),
    ]);
    S.extStats = new Map(S.ext.map((p, i) => [p.id, object(answers[i])]));
    S.extPool = new Map(S.ext.map((p, i) => [p.id, object(services[i])]));
  }

  /** A path of this site, as external.json may give for the optional miner service. */
  const sitePath = (path) => typeof path === 'string' && /^\/[a-z0-9\/-]{1,60}$/.test(path);
  /** The pools beside Miningcore that publish figures per miner address. */
  const extWithMiner = () => S.ext.filter((p) => sitePath(p.miner) && !S.pools.has(p.id));

  const extByKey = (key) => S.ext.find((p) => p.id === key);

  /** The figures of an ltr-pool /stats document, as numbers; null when it did not answer. */
  function ltrFigures(ext) {
    const s = S.extStats.get(ext.id);
    if (!s) return null;
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const job = s.job && typeof s.job === 'object' ? s.job : null;
    const blocks = s.blocks && typeof s.blocks === 'object' ? s.blocks : {};
    const recent = (Array.isArray(blocks.recent) ? blocks.recent : []).filter((b) => b && typeof b === 'object').map((b) => ({
      blockHeight: num(b.height), hash: typeof b.hash === 'string' ? b.hash : '', reward: num(b.reward) / LTR_UNIT,
      created: new Date(num(b.time) * 1000).toISOString(), status: 'accepted', poolId: ext.id, miner: '', effort: 0,
    }));
    const blockWork = job ? num(job.block_work) : 0;
    const seconds = Number(ext.blockSeconds) > 0 ? Number(ext.blockSeconds) : 0;
    // Measured over the latest blocks by the miner service when it answers; otherwise
    // derived from the difficulty of the block being mined and the block time aimed at.
    const service = S.extPool.get(ext.id);
    const measured = service && service.network && num(service.network.hashesPerSecond) > 0 ? service.network : null;
    // Blocks of the last 24 hours and the effort of the round: exact when the miner service
    // gives them; otherwise counted in the few blocks ltr-pool lists, and no effort.
    const dayAgo = Date.now() - 86400e3;
    const listed = recent.filter((b) => Date.parse(b.created) > dayAgo).length;
    const exact = service && Number.isInteger(service.blocks24h) && service.blocks24h >= 0;
    const lastOfService = service && service.lastBlock && num(service.lastBlock.time) > 0 ? new Date(num(service.lastBlock.time) * 1000).toISOString() : null;
    const round = service && service.round && service.round.complete === true ? service.round : null;
    return {
      blocks24h: exact ? service.blocks24h : listed,
      blocks24hCapped: !exact && recent.length > 0 && listed === recent.length,
      lastBlock: lastOfService || (recent.length ? recent[0].created : null),
      effort: round && blockWork > 0 ? num(round.work) / blockWork : null,
      measured: measured ? { blocks: num(measured.blocks), seconds: num(measured.seconds) } : null,
      network: typeof s.network === 'string' ? s.network : '',
      fee: num(s.fee_bps) / 100,
      hashrate: s.hashrate ? num(s.hashrate.hashes_per_second) : 0,
      minutes: s.hashrate ? num(s.hashrate.minutes) : 0,
      miners: s.workers ? num(s.workers.connected) : 0,
      sharesAccepted: s.shares ? num(s.shares.accepted) : 0,
      sharesRejected: s.shares ? num(s.shares.rejected) : 0,
      uptime: num(s.uptime_secs),
      height: job ? num(job.height) : null,
      blockWork,
      networkRate: measured ? num(measured.hashesPerSecond) : blockWork > 0 && seconds > 0 ? blockWork / seconds : 0,
      reward: job ? num(job.coinbase_value) / LTR_UNIT : 0,
      found: num(blocks.accepted), refused: num(blocks.rejected),
      recent,
    };
  }

  // FIZZY is mined over HTTP with its project's own miner, on its project's own pool program
  // (fizzy_pool.py), which runs on another machine and is read through two relays: its
  // /pool/stats, and the /info of its node. One chain, two proof-of-work algorithms, each
  // with its own difficulty: every hashrate comes in two figures, never added together.
  const FZY_UNIT = 100000000;   // base units in one FZY
  const FZY_ADDRESS = /^FZY[0-9a-f]{40}$/;
  const FZY_ALGOS = [['rx', 'RandomX'], ['fizzy', 'FIZZYHASH']];
  const fzyAlgo = (key) => { const found = FZY_ALGOS.find((a) => a[0] === key); return found ? found[1] : ''; };

  /** The figures of a fizzy_pool.py /pool/stats document, as numbers; null when it did not answer. */
  function fizzyFigures(ext) {
    const s = S.extStats.get(ext.id);
    if (!s) return null;
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const text = (v) => (typeof v === 'string' ? v : '');
    const part = (v) => (v && typeof v === 'object' ? v : {});
    const iso = (seconds) => new Date(num(seconds) * 1000).toISOString();
    const node = S.extPool.get(ext.id);
    const seconds = Number(ext.blockSeconds) > 0 ? Number(ext.blockSeconds) : 0;
    const rates = part(s.hashrate);
    // The node knows the difficulty of both algorithms at any time; the pool only that of
    // the algorithms it has handed out work for since the last block.
    const nodeDiffs = part(node && node.diffs);
    const poolDiffs = part(s.diffs);
    const algos = FZY_ALGOS.map(([key, label]) => {
      const diff = num(nodeDiffs[key]) || num(poolDiffs[key]);
      return { key, label, rate: num(rates[key]), diff, networkRate: diff > 0 && seconds > 0 ? diff / seconds : 0 };
    });
    const tip = num(s.height);
    const confirmations = num(s.confirmations);
    // The pool lists its 15 latest blocks, the ones its node refused included: those are left out.
    const recent = (Array.isArray(s.blocks) ? s.blocks : []).filter((b) => b && typeof b === 'object' && b.accepted === true).map((b) => ({
      blockHeight: num(b.height), hash: text(b.hash), reward: num(b.reward) / FZY_UNIT, created: iso(b.time),
      status: b.status === 'confirmed' ? 'confirmed' : b.status === 'orphaned' ? 'orphaned' : 'pending',
      confirmationProgress: confirmations > 0 ? Math.max(0, Math.min(1, (tip - num(b.height)) / confirmations)) : 0,
      poolId: ext.id, miner: text(b.finder), effort: 0, algo: fzyAlgo(b.algo),
    }));
    const dayAgo = Date.now() - 86400e3;
    const kept = recent.filter((b) => b.status !== 'orphaned');
    const inDay = kept.filter((b) => Date.parse(b.created) > dayAgo).length;
    const counters = part(s.stats);
    return {
      algos,
      fee: num(s.fee), miners: num(s.miners), computers: num(s.workers),
      blocks24h: inDay, blocks24hCapped: recent.length >= 15 && inDay === kept.length && inDay > 0,
      lastBlock: kept.length ? kept[0].created : null,
      effort: null,                                    // the pool does not publish the work of the round
      found: num(counters.blocks), orphaned: num(counters.orphaned),
      shares: num(counters.shares), refused: num(counters.invalid) + num(counters.stale) + num(counters.dup),
      height: tip, confirmations, payoutMin: num(s.payout_min), txFee: num(s.tx_fee),
      payouts: s.payouts === true, owed: num(s.owed), pending: num(s.pending), paid: num(s.paid),
      network: text(s.network), version: /^[0-9][0-9a-z.-]{0,20}$/.test(text(s.version)) ? s.version : '',
      recent,
      payments: (Array.isArray(s.payments) ? s.payments : []).filter((p) => p && typeof p === 'object').map((p) => ({
        created: iso(p.time), address: text(p.to), amount: num(p.amount) / FZY_UNIT, fee: num(p.fee) / FZY_UNIT, txid: text(p.txid) })),
    };
  }

  // Canary is mined with its project's own program (canary pool-mine), on XtraPool's own pool
  // program for it (xtrapool-canary), which runs on another machine beside its node and its
  // wallet and is read through one relay: its /pool/stats. Two modes, PPLNS and solo, each on
  // its own port. Canary's proof of work is a search for a short vector, not a hash: the
  // pool counts "tickets" (attempts that found one), so every rate here is in tickets per
  // second. Amounts come as decimal text, in CANARY.
  const CANARY_PREFIX = { mainnet: 'canary1', testnet: 'tcanary1', devnet: 'dcanary1' };
  const CANARY_MODES = [['pplns', 'PPLNS'], ['solo', 'Solo']];
  const canaryMode = (key) => { const found = CANARY_MODES.find((m) => m[0] === key); return found ? found[1] : ''; };

  /** A rate of the Canary pool, in tickets per second. */
  function fmtTickets(value) {
    const n = Number(value);
    if (!Number.isFinite(n) || n <= 0) return '0 tickets/s';
    return (n < 1000 ? nf(n < 10 ? 2 : 1).format(n) : fmtCompact(n)) + ' tickets/s';
  }

  /** The figures of an xtrapool-canary /pool/stats document, as numbers; null when it did not answer. */
  function canaryFigures(ext) {
    const s = S.extStats.get(ext.id);
    if (!s) return null;
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const text = (v) => (typeof v === 'string' ? v : '');
    const part = (v) => (v && typeof v === 'object' ? v : {});
    const iso = (seconds) => new Date(num(seconds) * 1000).toISOString();
    const seconds = Number(ext.blockSeconds) > 0 ? Number(ext.blockSeconds) : 0;
    const modes = CANARY_MODES.map(([key, label]) => {
      const m = part(part(s.modes)[key]);
      return { key, label, port: Number.isInteger(m.port) && m.port > 0 && m.port < 65536 ? m.port : 0,
        rate: num(m.hashrate), miners: num(m.miners), computers: num(m.workers) };
    }).filter((m) => m.port > 0);
    const tip = num(s.network_height);
    const confirmations = num(s.confirmations);
    const difficulty = num(s.network_difficulty);
    const recent = (Array.isArray(s.blocks) ? s.blocks : []).filter((b) => b && typeof b === 'object').map((b) => ({
      blockHeight: num(b.height), hash: text(b.hash), reward: num(b.reward), created: iso(b.time),
      status: b.status === 'confirmed' ? 'confirmed' : b.status === 'orphaned' ? 'orphaned' : 'pending',
      confirmationProgress: confirmations > 0 ? Math.max(0, Math.min(1, (tip - num(b.height)) / confirmations)) : 0,
      poolId: ext.id, miner: text(b.finder), effort: 0, mode: canaryMode(b.mode),
    }));
    const dayAgo = Date.now() - 86400e3;
    const kept = recent.filter((b) => b.status !== 'orphaned');
    const inDay = kept.filter((b) => Date.parse(b.created) > dayAgo).length;
    const network = text(s.network);
    return {
      fmtRate: fmtTickets,
      modes,
      fee: num(s.fee_percent),
      hashrate: modes.reduce((sum, m) => sum + m.rate, 0),
      miners: modes.reduce((sum, m) => sum + m.miners, 0),
      computers: modes.reduce((sum, m) => sum + m.computers, 0),
      // The pool lists its 50 latest blocks.
      blocks24h: inDay, blocks24hCapped: recent.length >= 50 && inDay === kept.length && inDay > 0,
      lastBlock: kept.length ? kept[0].created : null,
      effort: null,                                    // the pool does not publish the work of the round
      found: num(s.blocks_pending) + num(s.blocks_confirmed), orphaned: num(s.blocks_orphaned),
      height: tip, difficulty, confirmations,
      networkRate: difficulty > 0 && seconds > 0 ? difficulty / seconds : 0,
      reward: num(s.block_reward), payoutMin: num(s.min_payout),
      // Payouts are off when the pool was started without its wallet password; a paused
      // pool hands out no work at all (its node has no peer or is behind).
      payouts: s.payouts === true, paused: typeof s.paused === 'string' && s.paused !== '',
      owed: num(s.owed), pending: num(s.pending), paid: num(s.paid),
      network, addressPrefix: CANARY_PREFIX[network] || CANARY_PREFIX.mainnet,
      version: /^[0-9][0-9a-z.-]{0,20}$/.test(text(s.version)) ? s.version : '',
      recent,
      payments: (Array.isArray(s.payments) ? s.payments : []).filter((p) => p && typeof p === 'object').map((p) => ({
        created: iso(p.time), address: text(p.address), amount: num(p.amount), fee: num(p.fee), txid: text(p.txid) })),
    };
  }

  /** The modes a Canary pool offers, as the installer declared them; from its figures when they are there. */
  function canaryPorts(ext, f) {
    if (f && f.modes.length) return f.modes.map((m) => ({ key: m.key, label: m.label, port: m.port }));
    const declared = [['pplns', ext.pplnsPort], ['solo', ext.soloPort]]
      .filter(([, port]) => Number.isInteger(port) && port > 0 && port < 65536)
      .map(([key, port]) => ({ key, label: canaryMode(key), port }));
    return declared.length ? declared : [{ key: 'pplns', label: 'PPLNS', port: ext.port }];
  }

  /** Canary: figures in tickets per second, one command per mode for the project's miner. */
  function renderCanary(ext) {
    const f = canaryFigures(ext);
    const coin = { coin: ext.id, label: ext.label };
    const symbol = ext.symbol;
    const host = stratumHost();
    const ports = canaryPorts(ext, f);
    const prefix = f ? f.addressPrefix : CANARY_PREFIX.mainnet;
    const commands = ports.map((p) => {
      const code = el('code', {});
      const line = () => 'canary pool-mine --pool ' + host + ':' + p.port + ' --user ' + (fields.address.value() || prefix + 'YOUR_ADDRESS')
        + '.' + (fields.worker.value() || 'NAME');
      return { ...p, code, line };
    });
    const refresh = () => { for (const c of commands) c.code.textContent = c.line(); };
    const fields = identityFields(ext.id, symbol, store('xp-lookup-address-' + ext.id), refresh);
    refresh();
    const last = f && f.recent.length ? f.recent.find((b) => b.status !== 'orphaned') : null;
    const share = f && f.networkRate > 0 && f.hashrate <= f.networkRate ? ' · ' + fmtPercent(f.hashrate / f.networkRate) + ' of the network' : '';

    const tiles = f ? el('div', { class: 'tiles' },
      tile('Pool rate', fmtTickets(f.hashrate), 'estimate from the shares of the last minutes' + share),
      f.modes.length > 1 ? f.modes.map((m) => tile(m.label, fmtTickets(m.rate),
        fmtNumber(m.miners, 0) + (m.miners === 1 ? ' miner' : ' miners') + ' · ' + fmtNumber(m.computers, 0) + (m.computers === 1 ? ' computer' : ' computers'))) : null,
      tile('Miners online', fmtNumber(f.miners, 0), fmtNumber(f.computers, 0) + (f.computers === 1 ? ' computer' : ' computers') + ' connected'),
      tile('Last block found', last ? fmtAgo(last.created) : 'none', last ? fmtDate(last.created) + (last.mode ? ' · ' + last.mode : '') : null),
      tile('Network rate', f.networkRate > 0 ? fmtTickets(f.networkRate) : '—',
        f.networkRate > 0 ? 'estimate: difficulty ' + fmtCompact(f.difficulty) + ', one block every ' + fmtNumber(ext.blockSeconds / 60, 0) + ' min aimed at' : 'difficulty unknown for now'),
      tile('Block height', fmtNumber(f.height, 0), f.reward > 0 ? 'next block: ' + fmtAmount(f.reward, symbol) + ' for its miner' : 'the latest block of the chain'),
      tile('Blocks found', fmtNumber(f.found, 0), fmtNumber(f.orphaned, 0) + ' orphaned · ' + fmtAmount(f.pending, symbol) + ' waiting for confirmations'))
      : el('p', { class: 'banner bad' }, 'The statistics of this pool are unavailable for now.');

    const limits = [
      'Only the program of the ' + ext.label + ' project can mine here (canary pool-mine): this coin has its own proof of work and its own miner.',
      'No encrypted (TLS) port: that miner only opens plain connections.',
      ports.some((p) => p.key === 'solo') ? 'Solo: a block goes to the miner who found it, less the pool fee. PPLNS: each block is shared between miners according to their latest shares.' : null,
      f && f.confirmations ? 'A block is credited ' + fmtNumber(f.confirmations, 0) + ' blocks after it was found. An orphaned block pays nothing.' : null,
      f ? 'Payments are automatic' + (f.payoutMin ? ', once ' + fmtAmount(f.payoutMin, symbol) + ' are due' : '')
        + '. The network fee of each payment is taken out of the amount paid.' : null,
      sitePath(ext.miner) ? '"My miner" shows your computers one by one; their figures start again from zero when the pool program restarts. No history charts and no calculator for this coin.'
        : 'No "My miner" page, no history charts and no calculator for this coin.',
    ].filter(Boolean);

    // The pool lists its 50 latest blocks and payments; the page shows 15 of each.
    const blockRows = f ? f.recent.slice(0, 15).map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.blockHeight, 0)),
      el('td', {}, b.mode || '—'),
      el('td', {}, statusPill(b)),
      el('td', { class: 'num', title: b.hash }, shorten(b.hash, 12, 10)),
      el('td', { class: 'r num' }, b.reward > 0 ? fmtAmount(b.reward, symbol) : '—'),
      el('td', { title: fmtDate(b.created) }, fmtAgo(b.created)))) : [];
    const paymentRows = f ? f.payments.slice(0, 15).map((p) => el('tr', {},
      el('td', { title: fmtDate(p.created) }, fmtDate(p.created)),
      el('td', { class: 'num', title: p.address }, shorten(p.address)),
      el('td', { class: 'r num' }, fmtAmount(p.amount, symbol)),
      el('td', { class: 'r num' }, fmtAmount(p.fee, symbol)),
      el('td', { class: 'num', title: p.txid }, shorten(p.txid, 12, 10)))) : [];

    return [
      el('section', {},
        el('div', { class: 'head' },
          badge(coin, symbol),
          el('h1', {}, ext.label),
          el('span', { class: 'chip' }, symbol),
          ext.algorithm ? el('span', { class: 'chip' }, String(ext.algorithm)) : null,
          ports.map((p) => el('span', { class: 'chip' }, p.label)),
          f ? el('span', { class: 'chip' }, 'fee ' + fmtNumber(f.fee, 2) + '%') : null,
          f && f.payoutMin ? el('span', { class: 'chip' }, 'minimum payout ' + fmtAmount(f.payoutMin, symbol)) : null),
        coinLinks(ext.id),
        el('p', { class: 'muted' }, ext.label + ' has its own proof of work and its own miner. This pool runs beside the others: '
          + 'it shows current figures only, without history charts. Rates are in tickets per second, the measure of that miner.'),
        f && f.network && f.network !== 'mainnet' ? el('p', { class: 'banner bad' }, 'This pool is on the ' + f.network + ' network, not on the main network: its coins have no value.') : null,
        f && f.paused ? el('p', { class: 'banner bad' }, 'This pool hands out no work for now: its node is out of step with the network. Miners reconnect by themselves.') : null,
        f && !f.payouts ? el('p', { class: 'banner bad' }, 'Payments are paused on this pool for now. Shares and balances keep being counted.') : null,
        tiles),
      el('section', {}, el('div', { class: 'connect' },
        el('h2', {}, 'Connect your miner'),
        fields.node,
        el('p', { class: 'muted small' }, 'Type your address and a name for the computer: the commands below then come out ready to copy. They stay in this browser.'),
        el('dl', { class: 'kv' },
          commands.flatMap((c) => [
            el('dt', {}, c.label), el('dd', {}, c.code, copyButton(c.line),
              el('span', { class: 'muted' }, 'port ' + c.port + (c.key === 'solo' ? ' · the block you find is yours' : ' · blocks are shared'))),
          ]),
          el('dt', {}, 'On Windows'), el('dd', {}, 'The same command with canary.exe, in a terminal opened in its folder.'),
          el('dt', {}, 'Miner'), el('dd', {},
            typeof ext.minerUrl === 'string' && /^https:\/\/github\.com\//.test(ext.minerUrl)
              ? el('a', { href: ext.minerUrl, rel: 'noopener noreferrer', target: '_blank' }, 'Download ' + ext.label + ' (GitHub)')
              : 'the ' + ext.label + ' package',
            el('span', { class: 'muted' }, 'node, wallet and miner of the ' + ext.label + ' project, one program' + (f && f.version ? ' · this pool runs xtrapool-canary ' + f.version : '')))),
        el('p', { class: 'muted' }, 'Your address is your login: no account, no password. It starts with ' + prefix + ' and is about 120 characters long; the name of the computer comes after a dot.'),
        el('ul', { class: 'muted limits' }, limits.map((line) => el('li', {}, line))))),
      el('section', {}, el('h2', {}, 'Recent blocks'),
        table([{ label: 'Height', right: true }, { label: 'Mode' }, { label: 'Status' }, { label: 'Hash' }, { label: 'Reward', right: true }, { label: 'Found' }], blockRows,
          f ? 'No block found yet.' : 'Unavailable for now.')),
      el('section', {}, el('h2', {}, 'Recent payments'),
        table([{ label: 'Date' }, { label: 'Address' }, { label: 'Amount', right: true }, { label: 'Network fee', right: true }, { label: 'Transaction' }], paymentRows,
          f ? 'No payment yet.' : 'Unavailable for now.'),
        f ? el('p', { class: 'muted small' }, fmtAmount(f.paid, symbol) + ' paid so far, ' + fmtAmount(f.owed, symbol) + ' due to miners. The amount is what the miner received, the network fee already taken out.') : null),
    ];
  }


  // Nostra is mined on XtraPool's own pool program for it (xtrapool-nostra), which runs on
  // another machine beside its node and its wallet and publishes the same document as
  // xtrapool-canary: /pool/stats, two modes on two ports, amounts as decimal text (in N).
  // What differs: rates are hashes per second (RandomX, on processors); an address is 0x
  // and 64 hexadecimal characters; a payment the chain never took is marked "void" by the
  // pool and left out here (its amount is back in the miner's balance); and the miner is a
  // program written for this pool, which the site itself offers to download: the Nostra
  // project's own miner only mines with its own node.
  const NOSTRA_ADDRESS = /^0x[0-9a-f]{64}$/;
  const NOSTRA_ALGORITHMS = { randomx: 'RandomX', scrypt: 'scrypt' };
  /** The miner to download, as the installer listed it: a file of this site, nothing else. */
  const nostraDownload = (ext) => (typeof ext.minerDownload === 'string' && /^\/downloads\/[a-z0-9][a-z0-9.-]{0,60}\.zip$/.test(ext.minerDownload) ? ext.minerDownload : '');
  /** The page of the Nostra project, where its installer is. */
  const nostraProject = (ext) => (typeof ext.projectUrl === 'string' && /^https:\/\/[a-z0-9.-]{1,60}\.[a-z]{2,10}\/$/.test(ext.projectUrl) ? ext.projectUrl : '');

  /** The figures of an xtrapool-nostra /pool/stats document; null when it did not answer. */
  function nostraFigures(ext) {
    const f = canaryFigures(ext);
    if (!f) return null;
    const s = S.extStats.get(ext.id);
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const text = (v) => (typeof v === 'string' ? v : '');
    return {
      ...f,
      fmtRate: null,                                   // hashes per second, as everywhere else
      addressPrefix: '0x',
      algorithm: NOSTRA_ALGORITHMS[text(s.algorithm)] || '',
      payments: (Array.isArray(s.payments) ? s.payments : []).filter((p) => p && typeof p === 'object' && p.void !== true).map((p) => ({
        created: new Date(num(p.time) * 1000).toISOString(), address: text(p.address), amount: num(p.amount), fee: num(p.fee), txid: text(p.txid) })),
    };
  }

  /** Nostra: figures in hashes per second, XtraPool's own miner to download, one command per mode. */
  function renderNostra(ext) {
    const f = nostraFigures(ext);
    const coin = { coin: ext.id, label: ext.label };
    const symbol = ext.symbol;
    const host = stratumHost();
    const ports = canaryPorts(ext, f);
    const commands = ports.map((p) => {
      const code = el('code', {});
      const line = () => 'node xtrapool-nostra-miner.mjs --pool ' + host + ':' + p.port + ' --address ' + (fields.address.value() || '0xYOUR_ADDRESS')
        + (fields.worker.value() ? ' --worker ' + fields.worker.value() : '');
      return { ...p, code, line };
    });
    const refresh = () => { for (const c of commands) c.code.textContent = c.line(); };
    const fields = identityFields(ext.id, symbol, store('xp-lookup-address-' + ext.id), refresh);
    refresh();
    const last = f && f.recent.length ? f.recent.find((b) => b.status !== 'orphaned') : null;
    const share = f && f.networkRate > 0 && f.hashrate <= f.networkRate ? ' · ' + fmtPercent(f.hashrate / f.networkRate) + ' of the network' : '';
    const algorithm = (f && f.algorithm) || (ext.algorithm ? String(ext.algorithm) : '');
    const every = Number(ext.blockSeconds) === 60 ? 'minute' : fmtNumber(ext.blockSeconds / 60, 0) + ' min';
    const download = nostraDownload(ext);
    const project = nostraProject(ext);
    const outside = (href, label) => el('a', { href, rel: 'noopener noreferrer', target: '_blank' }, label);

    const tiles = f ? el('div', { class: 'tiles' },
      tile('Pool hashrate', fmtHashrate(f.hashrate), 'estimate from the shares of the last minutes' + share),
      f.modes.length > 1 ? f.modes.map((m) => tile(m.label, fmtHashrate(m.rate),
        fmtNumber(m.miners, 0) + (m.miners === 1 ? ' miner' : ' miners') + ' · ' + fmtNumber(m.computers, 0) + (m.computers === 1 ? ' computer' : ' computers'))) : null,
      tile('Miners online', fmtNumber(f.miners, 0), fmtNumber(f.computers, 0) + (f.computers === 1 ? ' computer' : ' computers') + ' connected'),
      tile('Last block found', last ? fmtAgo(last.created) : 'none', last ? fmtDate(last.created) + (last.mode ? ' · ' + last.mode : '') : null),
      tile('Network hashrate', f.networkRate > 0 ? fmtHashrate(f.networkRate) : '—',
        f.networkRate > 0 ? 'estimate: difficulty ' + fmtCompact(f.difficulty) + ', one block every ' + every + ' aimed at' : 'difficulty unknown for now'),
      tile('Block height', fmtNumber(f.height, 0), 'the latest block of the chain'),
      tile('Blocks found', fmtNumber(f.found, 0), fmtNumber(f.orphaned, 0) + ' orphaned · ' + fmtAmount(f.pending, symbol) + ' waiting for confirmations'))
      : el('p', { class: 'banner bad' }, 'The statistics of this pool are unavailable for now.');

    const limits = [
      'Only this miner program can mine here: ' + ext.label + ' has no Stratum, and the miner of the ' + ext.label + ' project only mines with its own node.',
      'Mined with a processor. In fast mode the miner takes about 2 GB of memory and prepares a table before its first share, and again each time the network changes its key; with less than 4 GB, or with --light, it uses 256 MB and is several times slower.',
      'No encrypted (TLS) port: the miner opens plain connections. It sends your address and its shares, nothing else.',
      ports.some((p) => p.key === 'solo') ? 'Solo: a block goes to the miner who found it, less the pool fee. PPLNS: each block is shared between miners according to their latest shares.' : null,
      f && f.confirmations ? 'A block is credited ' + fmtNumber(f.confirmations, 0) + ' blocks after it was found. An orphaned block pays nothing.' : null,
      f ? 'Payments are automatic' + (f.payoutMin ? ', once ' + fmtAmount(f.payoutMin, symbol) + ' are due' : '')
        + '. The network fee of each payment is taken out of the amount paid.' : null,
      sitePath(ext.miner) ? '"My miner" shows your computers one by one; their figures start again from zero when the pool program restarts. No history charts and no calculator for this coin.'
        : 'No "My miner" page, no history charts and no calculator for this coin.',
    ].filter(Boolean);

    // The pool lists its 50 latest blocks and payments; the page shows 15 of each.
    const blockRows = f ? f.recent.slice(0, 15).map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.blockHeight, 0)),
      el('td', {}, b.mode || '—'),
      el('td', {}, statusPill(b)),
      el('td', { class: 'num', title: b.hash }, shorten(b.hash, 12, 10)),
      el('td', { class: 'r num' }, b.reward > 0 ? fmtAmount(b.reward, symbol) : '—'),
      el('td', { title: fmtDate(b.created) }, fmtAgo(b.created)))) : [];
    const paymentRows = f ? f.payments.slice(0, 15).map((p) => el('tr', {},
      el('td', { title: fmtDate(p.created) }, fmtDate(p.created)),
      el('td', { class: 'num', title: p.address }, shorten(p.address)),
      el('td', { class: 'r num' }, fmtAmount(p.amount, symbol)),
      el('td', { class: 'r num' }, fmtAmount(p.fee, symbol)),
      el('td', { class: 'num', title: p.txid }, shorten(p.txid, 12, 10)))) : [];

    return [
      el('section', {},
        el('div', { class: 'head' },
          badge(coin, symbol),
          el('h1', {}, ext.label),
          el('span', { class: 'chip' }, symbol),
          algorithm ? el('span', { class: 'chip' }, algorithm) : null,
          ports.map((p) => el('span', { class: 'chip' }, p.label)),
          f ? el('span', { class: 'chip' }, 'fee ' + fmtNumber(f.fee, 2) + '%') : null,
          f && f.payoutMin ? el('span', { class: 'chip' }, 'minimum payout ' + fmtAmount(f.payoutMin, symbol)) : null),
        coinLinks(ext.id),
        el('p', { class: 'muted' }, ext.label + ' is mined with a processor. The miner of the ' + ext.label + ' project cannot mine on a pool, so this pool comes with its own miner program, below. '
          + 'It runs beside the others: it shows current figures only, without history charts.'),
        f && f.network && f.network !== 'nostra-mainnet-1' ? el('p', { class: 'banner bad' }, 'This pool is on the ' + f.network + ' network, not on the main network: its coins have no value.') : null,
        f && f.paused ? el('p', { class: 'banner bad' }, 'This pool hands out no work for now: its node is out of step with the network. Miners wait and start again by themselves.') : null,
        f && !f.payouts ? el('p', { class: 'banner bad' }, 'Payments are paused on this pool for now. Shares and balances keep being counted.') : null,
        tiles),
      el('section', {}, el('div', { class: 'connect' },
        el('h2', {}, 'Connect your miner'),
        fields.node,
        el('p', { class: 'muted small' }, 'Type your address and a name for the computer: the commands below then come out ready to copy. They stay in this browser.'),
        el('dl', { class: 'kv' },
          el('dt', {}, '1. Node.js'), el('dd', {}, outside('https://nodejs.org/', 'Node.js 22 or later'),
            el('span', { class: 'muted' }, 'the miner is a Node.js program')),
          el('dt', {}, '2. ' + ext.label), el('dd', {}, project ? outside(project, 'Install ' + ext.label) : 'Install ' + ext.label + ' with the installer of its project',
            el('span', { class: 'muted' }, 'the miner computes with its code · no chain to download and no wallet on the computer for this')),
          el('dt', {}, '3. Miner'), el('dd', {},
            download ? el('a', { href: download, download: '' }, 'Download xtrapool-nostra-miner (zip)') : 'xtrapool-nostra-miner: not offered on this site for now',
            el('span', { class: 'muted' }, 'unzip it anywhere' + (f && f.version ? ' · this pool runs xtrapool-nostra ' + f.version : ''))),
          commands.flatMap((c) => [
            el('dt', {}, c.label), el('dd', {}, c.code, copyButton(c.line),
              el('span', { class: 'muted' }, 'port ' + c.port + (c.key === 'solo' ? ' · the block you find is yours' : ' · blocks are shared'))),
          ]),
          el('dt', {}, 'How'), el('dd', {}, 'Type the command in a terminal opened in the folder of the miner. On Windows you can instead put your address in pool-miner.cmd with Notepad, then double-click it.')),
        el('p', { class: 'muted' }, 'Your address is your login: no account, no password. It is 0x followed by 64 characters. The name of the computer is optional.'),
        el('ul', { class: 'muted limits' }, limits.map((line) => el('li', {}, line))))),
      el('section', {}, el('h2', {}, 'Recent blocks'),
        table([{ label: 'Height', right: true }, { label: 'Mode' }, { label: 'Status' }, { label: 'Block' }, { label: 'Reward', right: true }, { label: 'Found' }], blockRows,
          f ? 'No block found yet.' : 'Unavailable for now.')),
      el('section', {}, el('h2', {}, 'Recent payments'),
        table([{ label: 'Date' }, { label: 'Address' }, { label: 'Amount', right: true }, { label: 'Network fee', right: true }, { label: 'Payment' }], paymentRows,
          f ? 'No payment yet.' : 'Unavailable for now.'),
        f ? el('p', { class: 'muted small' }, fmtAmount(f.paid, symbol) + ' paid so far, ' + fmtAmount(f.owed, symbol) + ' due to miners. The amount is what the miner received, the network fee already taken out.') : null),
    ];
  }


  // Covenant Standard (CVN) is mined on XtraPool's own pool program for it (xtrapool-covenant),
  // which runs on another machine beside its node and publishes the same document as
  // xtrapool-canary: /pool/stats, two modes on two ports, amounts as decimal text (in CVN).
  // What differs: rates are hashes per second (RandomX with CVN's own settings, on
  // processors: XMRig "CVN edition" only); an address is CVN_ and 48 hexadecimal characters;
  // and the coin has no main network yet, which the page says.
  const COVENANT_ADDRESS = /^CVN_[0-9a-f]{48}$/;
  /** A CVN address as typed: the prefix in capitals, the rest in lower case. */
  const covenantAddress = (typed) => { const t = String(typed).trim(); return /^cvn_/i.test(t) ? 'CVN_' + t.slice(4).toLowerCase() : t; };
  /** A network that is not the main one: this coin has none yet. */
  const covenantTest = (network) => /testnet|devnet/.test(network || '');

  /** The figures of an xtrapool-covenant /pool/stats document; null when it did not answer. */
  function covenantFigures(ext) {
    const f = canaryFigures(ext);
    if (!f) return null;
    const s = S.extStats.get(ext.id);
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const text = (v) => (typeof v === 'string' ? v : '');
    return {
      ...f,
      fmtRate: null,                                   // hashes per second, as everywhere else
      addressPrefix: 'CVN_',
      // The node's own estimate, which the pool passes on.
      networkRate: num(s.network_hashrate) > 0 ? num(s.network_hashrate) : f.networkRate,
      paymentFee: num(s.payment_fee), payoutInterval: num(s.payout_interval), toCheck: num(s.payments_to_check),
      payments: (Array.isArray(s.payments) ? s.payments : []).filter((p) => p && typeof p === 'object').map((p) => ({
        created: new Date(num(p.time) * 1000).toISOString(), address: text(p.address), amount: num(p.amount), fee: num(p.fee),
        txid: text(p.txid), settled: p.settled === true })),
    };
  }

  /** "every hour", "every 2 hours", "every 20 minutes": how often the pool pays. */
  function covenantEvery(seconds) {
    if (!(seconds > 0)) return '';
    if (seconds % 3600 === 0) return seconds === 3600 ? 'every hour' : 'every ' + fmtNumber(seconds / 3600, 0) + ' hours';
    const minutes = Math.max(1, Math.round(seconds / 60));
    return minutes === 1 ? 'every minute' : 'every ' + fmtNumber(minutes, 0) + ' minutes';
  }

  /** Covenant Standard: figures in hashes per second, one command per mode for XMRig "CVN edition". */
  function renderCovenant(ext) {
    const f = covenantFigures(ext);
    const coin = { coin: ext.id, label: ext.label };
    const symbol = ext.symbol;
    const host = stratumHost();
    const ports = canaryPorts(ext, f);
    const commands = ports.map((p) => {
      const code = el('code', {});
      const line = () => 'xmrig -o ' + host + ':' + p.port + ' -u ' + (covenantAddress(fields.address.value()) || 'CVN_YOUR_ADDRESS')
        + (fields.worker.value() ? '.' + fields.worker.value() : '') + ' -a rx/0 --keepalive';
      return { ...p, code, line };
    });
    const refresh = () => { for (const c of commands) c.code.textContent = c.line(); };
    const fields = identityFields(ext.id, symbol, store('xp-lookup-address-' + ext.id), refresh);
    refresh();
    const last = f && f.recent.length ? f.recent.find((b) => b.status !== 'orphaned') : null;
    const share = f && f.networkRate > 0 && f.hashrate <= f.networkRate ? ' · ' + fmtPercent(f.hashrate / f.networkRate) + ' of the network' : '';
    const test = f && covenantTest(f.network);
    const project = nostraProject(ext);
    const outside = (href, label) => el('a', { href, rel: 'noopener noreferrer', target: '_blank' }, label);
    const every = f ? covenantEvery(f.payoutInterval) : '';

    const tiles = f ? el('div', { class: 'tiles' },
      tile('Pool hashrate', fmtHashrate(f.hashrate), 'estimate from the shares of the last minutes' + share),
      f.modes.length > 1 ? f.modes.map((m) => tile(m.label, fmtHashrate(m.rate),
        fmtNumber(m.miners, 0) + (m.miners === 1 ? ' miner' : ' miners') + ' · ' + fmtNumber(m.computers, 0) + (m.computers === 1 ? ' computer' : ' computers'))) : null,
      tile('Miners online', fmtNumber(f.miners, 0), fmtNumber(f.computers, 0) + (f.computers === 1 ? ' computer' : ' computers') + ' connected'),
      tile('Last block found', last ? fmtAgo(last.created) : 'none', last ? fmtDate(last.created) + (last.mode ? ' · ' + last.mode : '') : null),
      tile('Network hashrate', f.networkRate > 0 ? fmtHashrate(f.networkRate) : '—',
        f.difficulty > 0 ? 'difficulty ' + fmtCompact(f.difficulty) + ', one block every ' + fmtNumber(ext.blockSeconds, 0) + ' s aimed at' : 'difficulty unknown for now'),
      tile('Block height', fmtNumber(f.height, 0), 'the latest block of the chain'),
      tile('Blocks found', fmtNumber(f.found, 0), fmtNumber(f.orphaned, 0) + ' orphaned · ' + fmtAmount(f.pending, symbol) + ' waiting for confirmations'))
      : el('p', { class: 'banner bad' }, 'The statistics of this pool are unavailable for now.');

    const limits = [
      'Only XMRig "CVN edition" can mine here: ' + ext.label + ' uses RandomX with settings of its own. It is in the packages of the ' + ext.label + ' project.',
      'Mined with a processor. In fast mode the miner takes a little over 2 GB of memory.',
      'No encrypted (TLS) port: the miner opens plain connections. It sends your address and its shares, nothing else.',
      ports.some((p) => p.key === 'solo') ? 'Solo: a block goes to the miner who found it, less the pool fee. PPLNS: each block is shared between miners according to their latest shares.' : null,
      f && f.confirmations ? 'A block is credited ' + fmtNumber(f.confirmations, 0) + ' blocks after it was found. An orphaned block pays nothing.' : null,
      f ? 'Payments are automatic' + (every ? ', ' + every : '') + (f.payoutMin ? ', once ' + fmtAmount(f.payoutMin, symbol) + ' are due' : '')
        + '. The network fee of each payment' + (f.paymentFee ? ' (' + fmtAmount(f.paymentFee, symbol) + ')' : '') + ' is shared between the miners it pays, in proportion, and taken out of the amounts paid.' : null,
      sitePath(ext.miner) ? '"My miner" shows your computers one by one; their figures start again from zero when the pool program restarts. No history charts and no calculator for this coin.'
        : 'No "My miner" page, no history charts and no calculator for this coin.',
    ].filter(Boolean);

    // The pool lists its 50 latest blocks and payments; the page shows 15 of each.
    const blockRows = f ? f.recent.slice(0, 15).map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.blockHeight, 0)),
      el('td', {}, b.mode || '—'),
      el('td', {}, statusPill(b)),
      el('td', { class: 'num', title: b.hash }, shorten(b.hash, 12, 10)),
      el('td', { class: 'num', title: b.miner }, shorten(b.miner)),
      el('td', { class: 'r num' }, b.reward > 0 ? fmtAmount(b.reward, symbol) : '—'),
      el('td', { title: fmtDate(b.created) }, fmtAgo(b.created)))) : [];
    const paymentRows = f ? f.payments.slice(0, 15).map((p) => el('tr', {},
      el('td', { title: fmtDate(p.created) }, fmtDate(p.created)),
      el('td', { class: 'num', title: p.address }, shorten(p.address)),
      el('td', { class: 'r num' }, fmtAmount(p.amount, symbol)),
      el('td', { class: 'r num' }, fmtAmount(p.fee, symbol)),
      el('td', {}, p.settled ? 'in a block' : 'sent'),
      el('td', { class: 'num', title: p.txid }, shorten(p.txid, 12, 10)))) : [];

    return [
      el('section', {},
        el('div', { class: 'head' },
          badge(coin, symbol),
          el('h1', {}, ext.label),
          el('span', { class: 'chip' }, symbol),
          ext.algorithm ? el('span', { class: 'chip' }, String(ext.algorithm)) : null,
          ports.map((p) => el('span', { class: 'chip' }, p.label)),
          f ? el('span', { class: 'chip' }, 'fee ' + fmtNumber(f.fee, 2) + '%') : null,
          f && f.payoutMin ? el('span', { class: 'chip' }, 'minimum payout ' + fmtAmount(f.payoutMin, symbol)) : null,
          test ? el('span', { class: 'chip' }, 'test network') : null),
        coinLinks(ext.id),
        el('p', { class: 'muted' }, ext.label + ' is mined with a processor. '
          + 'This pool runs beside the others: it shows current figures only, without history charts.'),
        test ? el('p', { class: 'banner bad' }, 'This pool is on the test network of ' + ext.label + ' (' + f.network + '): this coin has no main network yet, and the coins mined here have no value.') : null,
        f && f.paused ? el('p', { class: 'banner bad' }, 'This pool hands out no work for now: its node gives none. Miners wait and start again by themselves.') : null,
        f && !f.payouts ? el('p', { class: 'banner bad' }, 'Payments are paused on this pool for now. Shares and balances keep being counted.') : null,
        tiles),
      el('section', {}, el('div', { class: 'connect' },
        el('h2', {}, 'Connect your miner'),
        fields.node,
        el('p', { class: 'muted small' }, 'Type your address and a name for the computer: the commands below then come out ready to copy. They stay in this browser.'),
        el('dl', { class: 'kv' },
          el('dt', {}, 'Miner'), el('dd', {},
            typeof ext.minerUrl === 'string' && /^https:\/\/github\.com\//.test(ext.minerUrl)
              ? outside(ext.minerUrl, 'Download the ' + ext.label + ' package (GitHub)') : 'The package of the ' + ext.label + ' project',
            el('span', { class: 'muted' }, 'XMRig "CVN edition" is in its xmrig-cvn folder' + (f && f.version ? ' · this pool runs xtrapool-covenant ' + f.version : ''))),
          commands.flatMap((c) => [
            el('dt', {}, c.label), el('dd', {}, c.code, copyButton(c.line),
              el('span', { class: 'muted' }, 'port ' + c.port + (c.key === 'solo' ? ' · the block you find is yours' : ' · blocks are shared'))),
          ]),
          el('dt', {}, 'How'), el('dd', {}, 'Type the command in a terminal opened in the xmrig-cvn folder (on Windows: xmrig.exe).'),
          project ? [el('dt', {}, 'Project'), el('dd', {}, outside(project, ext.label), el('span', { class: 'muted' }, 'the wallet is in the same package'))] : null),
        el('p', { class: 'muted' }, 'Your address is your login: no account, no password. It is CVN_ followed by 48 characters. The name of the computer is optional.'),
        el('ul', { class: 'muted limits' }, limits.map((text) => el('li', {}, text))))),
      el('section', {}, el('h2', {}, 'Recent blocks'),
        table([{ label: 'Height', right: true }, { label: 'Mode' }, { label: 'Status' }, { label: 'Block' }, { label: 'Found by' }, { label: 'Reward', right: true }, { label: 'Found' }], blockRows,
          f ? 'No block found yet.' : 'Unavailable for now.')),
      el('section', {}, el('h2', {}, 'Recent payments'),
        table([{ label: 'Date' }, { label: 'Address' }, { label: 'Amount', right: true }, { label: 'Network fee', right: true }, { label: 'State' }, { label: 'Payment' }], paymentRows,
          f ? 'No payment yet.' : 'Unavailable for now.'),
        f ? el('p', { class: 'muted small' }, fmtAmount(f.paid, symbol) + ' paid so far, ' + fmtAmount(f.owed, symbol) + ' due to miners. The amount is what the miner received, its part of the network fee already taken out.') : null),
    ];
  }


  // Internet Money (IMN) is mined on the Internet Money project's own pool program
  // (imoney-stratum), which runs on another machine beside its node. A front beside it
  // (xtrapool-imoney-front) publishes the same document as xtrapool-canary: /pool/stats,
  // two ports, amounts as decimal text (in IMN). What differs: rates are hashes per
  // second (graphics cards, the project's own miner only); an address is imn: and letters
  // and digits; the project's pool lists no computer and no share, pays the network fee of
  // its payments itself, and its solo port (the same program without the pool accounting)
  // publishes no figure at all.
  const IMONEY_ADDRESS = /^imn(test)?:[a-z0-9]{40,90}$/;
  /** An IMN address as typed: lower case, without the name of the computer. */
  const imoneyAddress = (typed) => String(typed).trim().toLowerCase();
  /** A network that is not the main one. */
  const imoneyTest = (network) => /testnet|devnet/.test(network || '');

  /** The figures of an xtrapool-imoney-front /pool/stats document; null when it did not answer. */
  function imoneyFigures(ext) {
    const f = canaryFigures(ext);
    if (!f) return null;
    const s = S.extStats.get(ext.id);
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const text = (v) => (typeof v === 'string' ? v : '');
    return {
      ...f,
      fmtRate: null,                                   // hashes per second, as everywhere else
      addressPrefix: imoneyTest(f.network) ? 'imntest:' : 'imn:',
      // The node's own estimate, which the front passes on.
      networkRate: num(s.network_hashrate) > 0 ? num(s.network_hashrate) : f.networkRate,
      // Blocks the network merged without paying them ("red" blocks): counted, not listed.
      orphaned: num(s.blocks_orphaned),
      found: num(s.blocks_found) > 0 ? num(s.blocks_found) : f.found,
      soloFigures: s.solo_figures !== false,
      payments: (Array.isArray(s.payments) ? s.payments : []).filter((p) => p && typeof p === 'object').map((p) => ({
        created: new Date(num(p.time) * 1000).toISOString(), address: text(p.address), amount: num(p.amount), fee: num(p.fee),
        txid: text(p.txid), settled: p.settled === true })),
    };
  }

  /** Internet Money: figures in hashes per second, one command per port for the project's miner. */
  function renderImoney(ext) {
    const f = imoneyFigures(ext);
    const coin = { coin: ext.id, label: ext.label };
    const symbol = ext.symbol;
    const host = stratumHost();
    const ports = canaryPorts(ext, f);
    const prefix = f ? f.addressPrefix : 'imn:';
    const commands = ports.map((p) => {
      const code = el('code', {});
      const line = () => 'imoney-gpu-miner --stratum ' + host + ':' + p.port + ' --address ' + (imoneyAddress(fields.address.value()) || prefix + 'YOUR_ADDRESS')
        + (fields.worker.value() ? '.' + fields.worker.value() : '');
      return { ...p, code, line };
    });
    const refresh = () => { for (const c of commands) c.code.textContent = c.line(); };
    const fields = identityFields(ext.id, symbol, store('xp-lookup-address-' + ext.id), refresh);
    refresh();
    const last = f && f.recent.length ? f.recent[0] : null;
    const share = f && f.networkRate > 0 && f.hashrate <= f.networkRate ? ' · ' + fmtPercent(f.hashrate / f.networkRate) + ' of the network' : '';
    const test = f && imoneyTest(f.network);
    const project = nostraProject(ext);
    const outside = (href, label) => el('a', { href, rel: 'noopener noreferrer', target: '_blank' }, label);
    const solo = ports.some((p) => p.key === 'solo');

    const tiles = f ? el('div', { class: 'tiles' },
      tile('Pool hashrate', fmtHashrate(f.hashrate), 'estimate from the shares of the last minutes' + share + (solo ? ' · shared port only' : '')),
      tile('Miners online', fmtNumber(f.miners, 0), solo ? 'on the shared port · the solo port is not counted' : 'addresses mining right now'),
      tile('Last block paid', last ? fmtAgo(last.created) : 'none', last ? fmtDate(last.created) : null),
      tile('Network hashrate', f.networkRate > 0 ? fmtHashrate(f.networkRate) : '—',
        f.difficulty > 0 ? 'difficulty ' + fmtCompact(f.difficulty) + ', one block every ' + fmtNumber(ext.blockSeconds, 0) + ' s aimed at' : 'difficulty unknown for now'),
      tile('Block height', fmtNumber(f.height, 0), 'the latest block of the chain'),
      tile('Blocks found', fmtNumber(f.found, 0), fmtNumber(f.orphaned, 0) + ' merged without a reward ("red")'))
      : el('p', { class: 'banner bad' }, 'The statistics of this pool are unavailable for now.');

    const limits = [
      'Only the miner of the ' + ext.label + ' project can mine here (imoney-gpu-miner): the coin uses FishHash with a setting of its own. One graphics card per miner started.',
      'Mined with a graphics card of 6 GB or more. The first start builds a 4.6 GB table, which takes several minutes.',
      'No encrypted (TLS) port: the miner opens plain connections. It sends your address and its shares, nothing else.',
      solo ? 'Solo: each block you find pays your address directly, on the chain; the pool holds nothing, takes no fee and shows no figure for that port. Shared (PPLNS): each block is shared between miners according to their latest shares.' : null,
      ext.label + ' keeps blocks found at the same moment. A block the network merges as "red" pays nothing: the pool credits only the rewards the network really paid.',
      f && f.confirmations ? 'A block is credited when its reward is ' + fmtNumber(f.confirmations, 0) + ' blocks deep, a few minutes after it was found.' : null,
      f ? 'Payments are automatic' + (f.payoutMin ? ', once ' + fmtAmount(f.payoutMin, symbol) + ' are due' : '') + '. The network fee of a payment is paid by the pool.' : null,
      'The pool program is the project\'s own: it keeps no list of your computers and no count of your shares. "My miner" shows your hashrate, what is due and what was paid. No history charts and no calculator for this coin.',
      'The shares not yet attached to a block are lost when the pool program restarts (an update, for instance). What is due is kept.',
    ].filter(Boolean);

    // The front lists the 50 latest rewards and payments; the page shows 15 of each.
    const blockRows = f ? f.recent.slice(0, 15).map((b) => el('tr', {},
      el('td', { class: 'r num' }, b.blockHeight > 0 ? fmtNumber(b.blockHeight, 0) : '—'),
      el('td', {}, statusPill(b)),
      el('td', { class: 'num', title: b.hash }, shorten(b.hash, 12, 10)),
      el('td', { class: 'r num' }, b.reward > 0 ? fmtAmount(b.reward, symbol) : '—'),
      el('td', { title: fmtDate(b.created) }, fmtAgo(b.created)))) : [];
    const paymentRows = f ? f.payments.slice(0, 15).map((p) => el('tr', {},
      el('td', { title: fmtDate(p.created) }, fmtDate(p.created)),
      el('td', { class: 'num', title: p.address }, shorten(p.address)),
      el('td', { class: 'r num' }, fmtAmount(p.amount, symbol)),
      el('td', {}, p.settled ? 'confirmed' : 'sent'),
      el('td', { class: 'num', title: p.txid }, shorten(p.txid, 12, 10)))) : [];

    return [
      el('section', {},
        el('div', { class: 'head' },
          badge(coin, symbol),
          el('h1', {}, ext.label),
          el('span', { class: 'chip' }, symbol),
          ext.algorithm ? el('span', { class: 'chip' }, String(ext.algorithm)) : null,
          ports.map((p) => el('span', { class: 'chip' }, p.label)),
          f ? el('span', { class: 'chip' }, 'fee ' + fmtNumber(f.fee, 2) + '%' + (solo ? ' (solo: 0%)' : '')) : null,
          f && f.payoutMin ? el('span', { class: 'chip' }, 'minimum payout ' + fmtAmount(f.payoutMin, symbol)) : null,
          test ? el('span', { class: 'chip' }, 'test network') : null),
        coinLinks(ext.id),
        el('p', { class: 'muted' }, ext.label + ' is mined with a graphics card. '
          + 'This pool runs beside the others: it shows current figures only, without history charts.'),
        test ? el('p', { class: 'banner bad' }, 'This pool is on a test network of ' + ext.label + ' (' + f.network + '): the coins mined here have no value.') : null,
        f && f.paused ? el('p', { class: 'banner bad' }, 'This pool may hand out no work for now: its node or its pool program does not answer, or the node has lost its peers. Miners wait and start again by themselves.') : null,
        tiles),
      el('section', {}, el('div', { class: 'connect' },
        el('h2', {}, 'Connect your miner'),
        fields.node,
        el('p', { class: 'muted small' }, 'Type your address and a name for the computer: the commands below then come out ready to copy. They stay in this browser.'),
        el('dl', { class: 'kv' },
          el('dt', {}, 'Miner'), el('dd', {},
            typeof ext.minerUrl === 'string' && /^https:\/\/gitlab\.com\/internet-money-network\//.test(ext.minerUrl)
              ? outside(ext.minerUrl, 'Download imoney-gpu-miner (GitLab, the ' + ext.label + ' project)') : 'imoney-gpu-miner, from the ' + ext.label + ' project',
            el('span', { class: 'muted' }, 'Windows and Linux' + (f && f.version ? ' · figures by xtrapool-imoney-front ' + f.version : ''))),
          commands.flatMap((c) => [
            el('dt', {}, c.key === 'solo' ? 'Solo' : 'Shared (PPLNS)'), el('dd', {}, c.code, copyButton(c.line),
              el('span', { class: 'muted' }, 'port ' + c.port + (c.key === 'solo' ? ' · the block you find pays your address directly, no fee' : ' · blocks are shared'))),
          ]),
          el('dt', {}, 'How'), el('dd', {}, 'Type the command in a terminal opened in the folder of the miner (on Windows: imoney-gpu-miner.exe). With several graphics cards, start one miner per card (--device 0, --device 1…).'),
          project ? [el('dt', {}, 'Project'), el('dd', {}, outside(project, ext.label), el('span', { class: 'muted' }, 'its wallet gives you an address'))] : null),
        el('p', { class: 'muted' }, 'Your address is your login: no account, no password. It starts with "' + prefix + '". The name of the computer is optional.'),
        el('ul', { class: 'muted limits' }, limits.map((text) => el('li', {}, text))))),
      el('section', {}, el('h2', {}, 'Recent blocks paid to the pool'),
        table([{ label: 'Height', right: true }, { label: 'Status' }, { label: 'Reward id' }, { label: 'Reward', right: true }, { label: 'Found' }], blockRows,
          f ? 'No block paid yet.' : 'Unavailable for now.'),
        f ? el('p', { class: 'muted small' }, 'Shared port only. The height is worked out from the confirmations of the reward.') : null),
      el('section', {}, el('h2', {}, 'Recent payments'),
        table([{ label: 'Date' }, { label: 'Address' }, { label: 'Amount', right: true }, { label: 'State' }, { label: 'Payment' }], paymentRows,
          f ? 'No payment yet.' : 'Unavailable for now.'),
        f ? el('p', { class: 'muted small' }, fmtAmount(f.paid, symbol) + ' paid so far, ' + fmtAmount(f.owed, symbol) + ' due to miners.') : null),
    ];
  }


  // Shear is mined with its project's own program (shear-k), on the Shear project's own pool
  // server, which runs on another machine beside its node and is read through one relay: the
  // document of its front (xtrapool-shear-front), with the pool's own figures inside. This
  // pool holds no coins and pays nobody: the chain itself shares every block among the
  // recent shares of the whole network, and each miner claims what it mined with its own
  // wallet. One port, no payments, and a miner is known by a worker name, never an address.
  const SHEAR_WORKER_OK = /^[A-Za-z0-9_-]{1,32}$/;
  const SHEAR_TAG_OK = /^shc1[0-9a-z]{83}$/;
  const SHEAR_CONFIRMED_BLOCKS = 9;   // the pool's own count before it says "confirmed"

  /** The figures of an xtrapool-shear-front /pool/stats document, as numbers; null when the pool did not answer. */
  /** A pool that runs and gives no work yet, because it is reading its chain again: { height } (null when unknown), or null. */
  function extSyncing(ext) {
    const s = S.extStats.get(ext.id);
    if (!s || typeof s !== 'object' || s.state !== 'syncing') return null;
    return { height: Number.isSafeInteger(s.sync_height) && s.sync_height >= 0 ? s.sync_height : null };
  }

  function shearFigures(ext) {
    const s = S.extStats.get(ext.id);
    if (!s || s.up !== true || !s.shear || typeof s.shear !== 'object') return null;
    const sh = s.shear;
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const text = (v) => (typeof v === 'string' ? v : '');
    const iso = (ms) => new Date(num(ms)).toISOString();
    const height = num(sh.height);
    const bits = num(sh.bits);                       // the block target, as a base-2 logarithm
    const seconds = num(sh.targetBlockIntervalMs) > 0 ? num(sh.targetBlockIntervalMs) / 1000 : (Number(ext.blockSeconds) > 0 ? Number(ext.blockSeconds) : 0);
    const difficulty = bits > 0 && bits < 64 ? Math.pow(2, bits) : 0;   // hashes a block takes, on average
    const recent = (Array.isArray(sh.recentBlocks) ? sh.recentBlocks : []).filter((b) => b && typeof b === 'object').map((b) => ({
      blockHeight: num(b.height), hash: /^[0-9a-f]{16,128}$/.test(text(b.id)) ? b.id : '', reward: 0, created: iso(b.foundAt),
      status: b.status === 'confirmed' ? 'confirmed' : 'pending',
      confirmationProgress: Math.max(0, Math.min(1, (height - num(b.height) + 1) / SHEAR_CONFIRMED_BLOCKS)),
      poolId: ext.id, miner: '', effort: 0,
    }));
    const dayAgo = Date.now() - 86400e3;
    const inDay = recent.filter((b) => Date.parse(b.created) > dayAgo).length;
    const network = text(s.network);
    return {
      fee: num(s.fee_percent),
      hashrate: num(sh.hashrate), miners: num(sh.miners), computers: num(sh.connections),
      // The pool lists its 10 latest blocks.
      blocks24h: inDay, blocks24hCapped: recent.length >= 10 && inDay === recent.length,
      lastBlock: num(sh.lastFoundAt) > 0 ? iso(sh.lastFoundAt) : null,
      effort: null,                                    // the pool does not publish the work of the round
      found: num(sh.blocks), accepted: num(sh.accepted), stale: num(sh.stale), refused: num(sh.refused),
      since: num(sh.since) > 0 ? iso(sh.since) : null,
      height, bits, difficulty,
      networkRate: difficulty > 0 && seconds > 0 ? difficulty / seconds : 0,
      blockSeconds: seconds,
      // The smallest share the chain takes, as the pool states it: 2^shareBits hashes.
      floorHashes: num(sh.shareBits) > 0 && num(sh.shareBits) < 64 ? Math.pow(2, num(sh.shareBits)) : 0,
      network,
      version: /^[0-9][0-9a-z.-]{0,20}$/.test(text(s.version)) ? s.version : '',
      sentinel: /^[0-9][0-9a-z.-]{0,20}$/.test(text(s.sentinel)) ? s.sentinel : '',
      recent,
    };
  }

  /** Shear: one port, the project's miner, a mining tag and a worker name; no payments here. */
  function renderShear(ext) {
    const f = shearFigures(ext);
    const coin = { coin: ext.id, label: ext.label };
    const symbol = ext.symbol;
    const host = stratumHost();
    // The fee is the front's own word: known while the pool behind it reads its chain again.
    const said = S.extStats.get(ext.id);
    const saidFee = said && typeof said === 'object' && [0, 0.5, 1, 1.5, 2].includes(said.fee_percent) ? said.fee_percent : null;
    const fee = f ? f.fee : (extSyncing(ext) ? saidFee : null);
    const code = el('code', {});
    const line = () => 'shear-k --claim-key ' + (tag.value() || 'shc1YOUR_MINING_TAG') + ' --pool ' + host + ':' + ext.port
      + ' --worker ' + (worker.value() || 'NAME') + (fee !== null ? ' --max-fee ' + fee : '');
    const refresh = () => { code.textContent = line(); };
    const tag = keptField('connect-address', 'Mining tag (shc1…)', 'xp-shear-tag-' + ext.id, SHEAR_TAG_OK, kept('xp-shear-tag-' + ext.id, SHEAR_TAG_OK),
      'From the Flux tab of your Continuum wallet', 100, 'A mining tag starts with shc1 and is 87 characters long.', refresh);
    const worker = keptField('connect-worker', 'Worker name', 'xp-shear-worker-' + ext.id, SHEAR_WORKER_OK, kept('xp-shear-worker-' + ext.id, SHEAR_WORKER_OK),
      'for example rig1', 32, 'Letters, digits, _ and - only, 32 at most.', refresh);
    worker.node.className = '';
    refresh();
    const last = f && f.recent.length ? f.recent[0] : null;
    const syncing = f ? null : extSyncing(ext);
    const share = f && f.networkRate > 0 && f.hashrate <= f.networkRate ? ' · ' + fmtPercent(f.hashrate / f.networkRate) + ' of the network' : '';

    const tiles = f ? el('div', { class: 'tiles' },
      tile('Pool rate', fmtHashrate(f.hashrate), 'estimate from the shares of the last ten minutes' + share),
      tile('Workers online', fmtNumber(f.miners, 0), fmtNumber(f.computers, 0) + (f.computers === 1 ? ' connection' : ' connections')),
      tile('Last block found', f.lastBlock ? fmtAgo(f.lastBlock) : 'none', f.lastBlock ? fmtDate(f.lastBlock) : (f.since ? 'since ' + fmtDate(f.since) : null)),
      tile('Network rate', f.networkRate > 0 ? fmtHashrate(f.networkRate) : '—',
        f.networkRate > 0 ? 'estimate: ' + fmtNumber(f.bits, 2) + ' bits, one block every ' + fmtNumber(f.blockSeconds, 0) + ' s aimed at' : 'difficulty unknown for now'),
      tile('Block height', fmtNumber(f.height, 0), 'the latest block of the chain'),
      tile('Blocks found', fmtNumber(f.found, 0), f.since ? 'since ' + fmtDate(f.since) + ', when the pool program started' : null),
      tile('Shares', fmtNumber(f.accepted, 0), fmtNumber(f.stale, 0) + ' stale · ' + fmtNumber(f.refused, 0) + ' refused'))
      : syncing ? null : el('p', { class: 'banner bad' }, 'The statistics of this pool are unavailable for now.');

    const limits = [
      'This pool holds no coins and makes no payment. What you mine is credited by the chain itself to your mining tag, and you claim it in your Continuum wallet: Flux tab, "Import mined shares", then "Claim".',
      'Your miner keeps the secret of every share in the file sheark-shares.jsonl of its data folder. Keep that file, and keep it private: without it those shares can never be claimed, and nobody, this pool included, can bring it back.',
      fee !== null ? (fee > 0 ? 'The fee, ' + fmtNumber(fee, 2) + '%, is taken by the chain out of each share mined here; --max-fee is the most you allow.' : 'This pool takes no fee.') : null,
      'One port and no PPLNS or solo choice: the chain shares every block among the recent shares of the whole network, at one rate. The smallest share is set by the chain'
        + (f && f.floorHashes > 0 ? ' (about ' + fmtCompact(f.floorHashes) + ' hashes now)' : '') + ', not by the pool: a small computer may take a long time to find one.',
      'No encrypted (TLS) port for now: use the command as it is, without --tls.',
      'Only the program of the ' + ext.label + ' project can mine here (shear-k): CPU mining, ShearHash.',
      sitePath(ext.miner) ? '"My miner" shows one worker name: no address is ever sent to the pool. A worker name is no secret: whoever knows it reads its figures, and two miners using the same name are counted together. Figures start again from zero when the pool program restarts. No history charts and no calculator for this coin.'
        : 'No "My miner" page, no history charts and no calculator for this coin.',
    ].filter(Boolean);

    const blockRows = f ? f.recent.map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.blockHeight, 0)),
      el('td', {}, statusPill(b)),
      el('td', { class: 'num', title: b.hash }, shorten(b.hash, 12, 10)),
      el('td', { title: fmtDate(b.created) }, fmtAgo(b.created)))) : [];

    return [
      el('section', {},
        el('div', { class: 'head' },
          badge(coin, symbol),
          el('h1', {}, ext.label),
          el('span', { class: 'chip' }, symbol),
          ext.algorithm ? el('span', { class: 'chip' }, String(ext.algorithm)) : null,
          fee !== null ? el('span', { class: 'chip' }, fee > 0 ? 'fee ' + fmtNumber(fee, 2) + '%' : 'no fee') : null,
          syncing ? el('span', { class: 'chip' }, 'syncing') : null,
          el('span', { class: 'chip' }, 'no custody')),
        coinLinks(ext.id),
        el('p', { class: 'muted' }, ext.label + ' has its own miner, and its chain pays miners itself: this pool hands out work and holds nothing. '
          + 'It runs beside the others and shows current figures only, without history charts.'),
        f && f.network && f.network !== 'mainnet' ? el('p', { class: 'banner bad' }, 'This pool is on the ' + f.network + ' network, not on the main network: its coins have no value.') : null,
        syncing ? el('p', { class: 'banner', id: 'shear-syncing' }, 'Syncing its chain' + (syncing.height !== null ? ' (block ' + fmtNumber(syncing.height, 0) + ' so far)' : '')
          + '. The pool reads the whole chain again after a restart, which takes hours, and gives no work until it is level with its node. '
          + 'A miner can stay connected: it starts by itself when the pool is ready.') : null,
        tiles),
      el('section', {}, el('div', { class: 'connect' },
        el('h2', {}, 'Connect your miner'),
        el('div', { class: 'lookup identity' }, tag.node, worker.node),
        el('p', { class: 'muted small' }, 'Type your mining tag and a name for the computer: the command below then comes out ready to copy. They stay in this browser. The tag is public: it spends nothing.'),
        el('dl', { class: 'kv' },
          el('dt', {}, 'Command'), el('dd', {}, code, copyButton(line), el('span', { class: 'muted' }, 'port ' + ext.port)),
          el('dt', {}, 'On Windows'), el('dd', {}, 'The same options with shear-k.cmd, in a terminal opened in the folder of the miner.'),
          el('dt', {}, 'Miner'), el('dd', {},
            typeof ext.minerUrl === 'string' && /^https:\/\/github\.com\//.test(ext.minerUrl)
              ? el('a', { href: ext.minerUrl, rel: 'noopener noreferrer', target: '_blank' }, 'Download ShearK-Miner and Continuum (GitHub)')
              : 'the ' + ext.label + ' packages',
            el('span', { class: 'muted' }, 'the miner and the wallet of the ' + ext.label + ' project'
              + (f && f.sentinel ? ' · this pool runs the project\'s pool server ' + f.sentinel : '')))),
        el('p', { class: 'muted' }, 'No account and no password. The pool is given your worker name and nothing else of you: the mining tag stays inside your shares.'),
        el('ul', { class: 'muted limits' }, limits.map((text) => el('li', {}, text))))),
      el('section', {}, el('h2', {}, 'Recent blocks'),
        table([{ label: 'Height', right: true }, { label: 'Status' }, { label: 'Block' }, { label: 'Found' }], blockRows,
          f ? 'No block found since the pool program started.' : syncing ? 'The pool is syncing its chain.' : 'Unavailable for now.'),
        f ? el('p', { class: 'muted small' }, 'The last 10 blocks found through this pool. A block pays every recent share of the network, not its finder alone.') : null),
    ];
  }

  /** The figures of a pool beside Miningcore, read the way its kind publishes them. */
  const extFigures = (ext) => (ext.kind === 'fizzy-pool' ? fizzyFigures(ext) : ext.kind === 'canary-pool' ? canaryFigures(ext)
    : ext.kind === 'nostra-pool' ? nostraFigures(ext) : ext.kind === 'covenant-pool' ? covenantFigures(ext)
    : ext.kind === 'imoney-pool' ? imoneyFigures(ext)
    : ext.kind === 'shear-pool' ? shearFigures(ext) : ltrFigures(ext));
  /** How such a pool shares what it mines, for the lists of the site. */
  const extModes = (ext, f) => (ext.kind === 'canary-pool' || ext.kind === 'nostra-pool' || ext.kind === 'covenant-pool' || ext.kind === 'imoney-pool' ? canaryPorts(ext, f).map((p) => p.label).join(' · ') : ext.kind === 'shear-pool' ? 'Shared' : 'PPLNS');
  /** A rate of such a pool, in the unit its figures come in (hashes per second unless they say otherwise). */
  const extRate = (f, value) => (f && f.fmtRate ? f.fmtRate(value) : fmtHashrate(value));

  /** One line per algorithm in a table cell, in the order of the algorithm chips of the row. */
  const perAlgo = (algos, value) => algos.map((a) => el('div', { title: a.label }, value(a)));

  // ------------------------------------------------------------ shared pieces

  function statusPill(block) {
    if (block.status === 'confirmed') return el('span', { class: 'pill ok' }, 'confirmed');
    if (block.status === 'orphaned') return el('span', { class: 'pill bad' }, 'orphaned');
    if (block.status === 'accepted') return el('span', { class: 'pill ok' }, 'accepted');   // by the node, for a pool beside Miningcore
    const progress = Math.round(Number(block.confirmationProgress || 0) * 100);
    return el('span', { class: 'pill warn' }, 'pending ' + progress + '%');
  }

  function table(headers, rows, emptyText) {
    if (!rows.length) return el('div', { class: 'scroll' }, el('div', { class: 'empty' }, emptyText));
    return el('div', { class: 'scroll' },
      el('table', {},
        el('thead', {}, el('tr', {}, headers.map((h) => el('th', { class: h.right ? 'r' : null }, h.label)))),
        el('tbody', {}, rows)));
  }

  function blocksTable(blocks, symbolFor, withPool) {
    const headers = [{ label: 'Height', right: true }, { label: 'Status' }]
      .concat(withPool ? [{ label: 'Pool' }] : [])
      .concat([{ label: 'Found by' }, { label: 'Effort', right: true }, { label: 'Reward', right: true }, { label: 'Found' }]);
    const rows = blocks.map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.blockHeight, 0)),
      el('td', {}, statusPill(b)),
      withPool ? el('td', {}, b.poolId) : null,
      el('td', { class: 'num', title: b.miner || '' }, shorten(b.miner)),
      el('td', { class: 'r num' }, Number(b.effort) > 0 ? fmtPercent(b.effort) : '—'),
      el('td', { class: 'r num' }, Number(b.reward) > 0 ? fmtAmount(b.reward, symbolFor(b)) : '—'),
      el('td', { title: fmtDate(b.created) }, fmtAgo(b.created))));
    return table(headers, rows, 'No block found yet.');
  }

  function paymentsTable(payments, symbol, withAddress) {
    const headers = [{ label: 'Date' }]
      .concat(withAddress ? [{ label: 'Address' }] : [])
      .concat([{ label: 'Amount', right: true }, { label: 'Transaction' }]);
    const rows = payments.map((p) => el('tr', {},
      el('td', { title: fmtDate(p.created) }, fmtDate(p.created)),
      withAddress ? el('td', { class: 'num', title: p.address || '' }, shorten(p.address)) : null,
      el('td', { class: 'r num' }, fmtAmount(p.amount, symbol)),
      el('td', {}, extLink(p.transactionInfoLink, shorten(p.transactionConfirmationData)))));
    return table(headers, rows, 'No payment yet.');
  }

  const tile = (label, value, hint) => el('div', { class: 'tile' },
    el('span', { class: 'label' }, label),
    el('span', { class: 'value' }, value),
    hint ? el('span', { class: 'hint' }, hint) : null);

  // ------------------------------------------------------------ charts
  //
  // Drawn here as inline SVG and coloured by style.css, so that no library is loaded and
  // the site's content security policy (own scripts and styles only) stays as it is.

  const SVG_NS = 'http://www.w3.org/2000/svg';

  function svg(tag, attrs, ...children) {
    const node = document.createElementNS(SVG_NS, tag);
    for (const [key, value] of Object.entries(attrs || {})) {
      if (value !== null && value !== undefined && value !== false) node.setAttribute(key, value);
    }
    for (const child of children.flat()) {
      if (child === null || child === undefined || child === false) continue;
      node.append(child.nodeType ? child : document.createTextNode(String(child)));
    }
    return node;
  }

  /** Periods offered by Miningcore's API, with the spacing of its samples. */
  const RANGES = {
    hour: { label: '1 hour', span: 3600e3, step: 180e3, from: '1 h ago', mid: '30 min ago', note: 'One point every 3 minutes.',
      stop: 'A stopped worker shows: its line falls to zero.' },
    day: { label: '24 hours', span: 86400e3, step: 3600e3, from: '24 h ago', mid: '12 h ago', note: 'One point per hour. Each point is the average over that hour.',
      stop: 'A stop shows if it covers a whole hour: the line falls to zero.' },
    month: { label: '30 days', span: 30 * 86400e3, step: 86400e3, from: '30 d ago', mid: '15 d ago', note: 'One point per day. Each point is the average over that day.',
      stop: 'A stop shows if it covers a whole day: the line falls to zero.' },
  };

  function savedRange(key, allowed) {
    const value = store('xp-range-' + key);
    return allowed.includes(value) ? value : 'day';
  }

  function rangeTabs(keys, current, onPick) {
    return el('div', { class: 'tabs', role: 'group', 'aria-label': 'Period shown' },
      keys.map((key) => el('button', { type: 'button', 'aria-pressed': String(key === current), onclick: () => onPick(key) }, RANGES[key].label)));
  }

  function niceMax(value) {
    if (!(value > 0)) return 1;
    const power = Math.pow(10, Math.floor(Math.log10(value)));
    for (const m of [1, 2, 2.5, 5, 10]) if (value <= m * power) return m * power;
    return 10 * power;
  }

  /**
   * The pieces of line to draw for one series between `start` and `end`.
   * A missing sample means nothing was measured. With gaps 'zero' the line falls to zero
   * (a machine or a pool that stopped); with 'break' it is cut (values of the network,
   * which did not stop because the pool recorded nothing).
   */
  function segments(points, range, start, end, gaps) {
    const sorted = points
      .filter((p) => Number.isFinite(p.t) && Number.isFinite(p.v) && p.t >= start - range.step && p.t <= end + range.step)
      .sort((a, b) => a.t - b.t);
    if (!sorted.length) return [];
    const clamp = (t) => Math.min(Math.max(t, start), end);
    const limit = range.step * 1.5;
    const out = [[]];
    const zero = (t) => out[out.length - 1].push({ t: clamp(t), v: 0 });
    if (gaps === 'zero' && sorted[0].t - start > limit) { zero(start); zero(sorted[0].t - range.step); }
    sorted.forEach((p, i) => {
      const prev = sorted[i - 1];
      if (prev && p.t - prev.t > limit) {
        if (gaps === 'zero') { zero(prev.t + range.step); zero(p.t - range.step); } else out.push([]);
      }
      out[out.length - 1].push({ t: clamp(p.t), v: p.v });
    });
    const last = sorted[sorted.length - 1];
    // The API leaves out the period still being filled: allow for it before saying "stopped".
    if (gaps === 'zero' && end - last.t > range.step * 2.6) { zero(last.t + range.step); zero(end); }
    return out;
  }

  /**
   * chart({ aria, range, wide, series: [{ label, cls, points: [{t, v}], axis, format, gaps, area, whole }] })
   * `axis` is 'left' (default) or 'right'; each axis has its own scale, labelled with the
   * `format` of its first series. The lines are an SVG stretched to the width available;
   * the labels are ordinary text around it, so they keep the same size on every screen.
   */
  function chart(opts) {
    const range = RANGES[opts.range];
    const end = Date.now();
    const start = end - range.span;
    const W = 1000, H = 100;
    const drawn = opts.series.map((s) => ({ ...s, axis: s.axis || 'left', segs: segments(s.points, range, start, end, s.gaps || 'zero') }));
    if (!drawn.some((s) => s.segs.length)) {
      return el('div', { class: 'empty' }, 'No measurement yet for this period.');
    }
    const scale = {};
    for (const axis of ['left', 'right']) {
      const mine = drawn.filter((s) => s.axis === axis);
      const max = niceMax(Math.max(0, ...mine.flatMap((s) => s.segs.flat().map((p) => p.v))));
      scale[axis] = mine.some((s) => s.whole) ? Math.max(2, max) : max;
    }
    const x = (t) => (((t - start) / (end - start)) * W).toFixed(1);
    const y = (v, axis) => (H - (v / scale[axis]) * H).toFixed(2);
    const plot = svg('svg', { class: 'draw', viewBox: '0 0 ' + W + ' ' + H, preserveAspectRatio: 'none', role: 'img', 'aria-label': opts.aria });
    for (const gy of [0, H / 2, H]) plot.append(svg('line', { class: 'grid', x1: 0, x2: W, y1: gy, y2: gy }));
    for (const s of drawn) {
      for (const seg of s.segs) {
        const points = seg.map((p) => x(p.t) + ',' + y(p.v, s.axis)).join(' ');
        if (seg.length === 1) {
          // a lone sample: a zero-length stroke with round ends draws a dot that stays round
          plot.append(svg('polyline', { class: 'line pt ' + s.cls, points: points + ' ' + points }));
          continue;
        }
        if (s.area) {
          plot.append(svg('polygon', { class: 'area ' + s.cls, points: x(seg[0].t) + ',' + H + ' ' + points + ' ' + x(seg[seg.length - 1].t) + ',' + H }));
        }
        plot.append(svg('polyline', { class: 'line ' + s.cls, points }));
      }
    }
    const axisLabels = (axis) => {
      const first = drawn.find((s) => s.axis === axis);
      if (!first) return null;
      const format = first.format || ((v) => fmtNumber(v));
      return el('div', { class: 'axis ' + axis, 'aria-hidden': 'true' },
        el('span', {}, format(scale[axis])), el('span', {}, format(scale[axis] / 2)), el('span', {}, '0'));
    };
    const legend = drawn.length > 1 ? el('div', { class: 'legend' },
      drawn.map((s) => el('span', { class: 'key' },
        svg('svg', { viewBox: '0 0 24 8', 'aria-hidden': 'true' }, svg('line', { class: 'line ' + s.cls, x1: 1, x2: 23, y1: 4, y2: 4 })),
        s.label))) : null;
    return el('figure', { class: 'chart' + (opts.wide ? ' wide' : '') },
      el('div', { class: 'plot' }, axisLabels('left'), plot, axisLabels('right')),
      el('div', { class: 'times', 'aria-hidden': 'true' },
        el('span', {}, range.from), el('span', {}, range.mid), el('span', {}, 'now')),
      legend);
  }

  const samplesOf = (list, field) => list.map((s) => ({ t: Date.parse(s.created), v: Number(s[field]) }));

  S.range.pool = savedRange('pool', ['day', 'month']);
  S.range.miner = savedRange('miner', ['hour', 'day', 'month']);

  // ------------------------------------------------------------ home

  /** Coloured disc carrying the coin's symbol; the name always sits next to it. */
  const BADGE_KNOWN = ['bitcoin', 'litecoin', 'dogecoin', 'monero', 'ravencoin', 'kaspa', 'zcash'];
  function badge(coin, symbol) {
    let hash = 0;
    for (const ch of coin.coin) hash = (hash * 31 + ch.charCodeAt(0)) % 997;
    const cls = BADGE_KNOWN.includes(coin.coin) ? 'k-' + coin.coin : 'c' + (hash % 6);
    return el('span', { class: 'badge ' + cls, 'aria-hidden': 'true' }, (symbol || coin.label).slice(0, 4).toUpperCase());
  }

  const sum = (values) => values.reduce((total, v) => total + (Number(v) || 0), 0);

  /** The table of the home page: ten columns, so its cells are set closer than elsewhere. */
  function coinsTable(headers, rows, emptyText) {
    const node = table(headers, rows, emptyText);
    node.classList.add('coins');
    return node;
  }

  async function renderHome() {
    const coins = visibleCoins();
    const apisOf = (coin) => coin.pools.map((p) => S.pools.get(p.id)).filter(Boolean);

    // The latest blocks of every pool Miningcore serves (asking for another one would be an
    // error in the console). 100 is the most the API gives at once: the blocks of the last
    // 24 hours are counted in them, and shown as "100+" when all of them are that recent.
    const served = coins.flatMap((coin) => coin.pools.filter((p) => S.pools.has(p.id)));
    const lists = await Promise.all(served.map((p) =>
      getJSON('/api/pools/' + encodeURIComponent(p.id) + '/blocks?page=0&pageSize=' + HOME_BLOCKS).catch(() => null)));
    const blocksOf = new Map(served.map((p, i) => [p.id, Array.isArray(lists[i]) ? lists[i] : null]));
    const dayAgo = Date.now() - 86400e3;
    const pct = (rate, net) => (net > 0 ? fmtPercent(Math.min(1, rate / net)) + ' of network' : null);
    const blocksCell = (count, capped, last) => el('td', { class: 'r num' }, count === null ? '—' : fmtNumber(count, 0) + (capped ? '+' : ''),
      el('div', { class: 'sub' }, last ? 'last ' + fmtAgo(last) : 'none yet'));
    const effortCell = (effort) => el('td', { class: 'r num' }, effort === null ? '—' : fmtPercent(effort));

    const rows = coins.map((coin) => {
      const symbol = symbolOf(coin);
      const apis = apisOf(coin);
      const first = apis[0];
      const viaCoin = coin.pools.map((p) => p.minedVia && coinOfPool(p.minedVia)).find(Boolean);
      const modes = coin.pools.map((p) => (p.directSolo ? 'Direct solo' : schemeLabel(p.scheme)) + (p.stratum || p.minedVia ? '' : ' (closed)'));
      const fees = [...new Set(apis.map((a) => Number(a.poolFeePercent)).filter(Number.isFinite))].sort((a, b) => a - b);
      const fee = !fees.length ? '—' : fees.length === 1 ? fmtNumber(fees[0], 2) + '%' : fmtNumber(fees[0], 2) + '–' + fmtNumber(fees[fees.length - 1], 2) + '%';
      const net = (first && first.networkStats) || {};
      const rate = sum(apis.map((a) => a.poolStats && a.poolStats.poolHashrate));
      // One line for the solo and the PPLNS pool of a coin: their blocks are added, the
      // latest block is the more recent of the two, and the effort is the one of the
      // PPLNS round (miners of a solo pool share no round).
      const known = coin.pools.map((p) => blocksOf.get(p.id)).filter(Boolean);
      const recentCount = known.length ? sum(known.map((list) => list.filter((b) => Date.parse(b.created) > dayAgo).length)) : null;
      const capped = known.some((list) => list.length >= HOME_BLOCKS && list.every((b) => Date.parse(b.created) > dayAgo));
      const lastTimes = apis.map((a) => a.lastPoolBlockTime).filter(Boolean).sort();
      const last = lastTimes.length ? lastTimes[lastTimes.length - 1] : null;
      const shared = coin.pools.find((p) => p.scheme === 'PPLNS' && !p.directSolo && S.pools.has(p.id));
      const sharedApi = shared ? S.pools.get(shared.id) : null;
      const effort = sharedApi && sharedApi.lastPoolBlockTime && Number.isFinite(Number(sharedApi.poolEffort)) && sharedApi.poolEffort !== null
        ? Number(sharedApi.poolEffort) : null;
      return el('tr', {},
        el('td', {}, el('div', { class: 'coin' }, badge(coin, symbol),
          el('div', {}, el('a', { class: 'name', href: '#' + coin.coin }, coin.label),
            el('div', { class: 'sub' }, first ? symbol : 'statistics unavailable')))),
        el('td', {}, first && first.coin ? el('span', { class: 'chip' }, first.coin.algorithm) : '—'),
        el('td', { class: 'muted' }, modes.join(' · '), viaCoin ? el('div', { class: 'sub' }, 'mined with ' + viaCoin.label) : null),
        el('td', { class: 'r num' }, fee),
        el('td', { class: 'r num strong' }, first ? fmtHashrate(rate, first) : '—',
          first && pct(rate, Number(net.networkHashrate)) ? el('div', { class: 'sub' }, pct(rate, Number(net.networkHashrate))) : null),
        el('td', { class: 'r num muted' }, first ? fmtHashrate(net.networkHashrate, first) : '—'),
        el('td', { class: 'r num' }, first ? fmtNumber(sum(apis.map((a) => a.poolStats && a.poolStats.connectedMiners)), 0) : '—'),
        first ? blocksCell(recentCount, capped, last) : el('td', { class: 'r num' }, '—'),
        first ? effortCell(effort) : el('td', { class: 'r num' }, '—'),
        el('td', { class: 'r' }, el('a', { class: 'btn ghost small', href: '#' + coin.coin, 'aria-label': 'Mine ' + coin.label }, 'Mine')));
    });

    // Pools beside Miningcore: one row each, from their own statistics.
    const extRows = S.ext.map((ext) => ({ ext, f: extFigures(ext) }));
    for (const { ext, f } of extRows) {
      const coin = { coin: ext.id, label: ext.label };
      const two = f && Array.isArray(f.algos);   // two algorithms, two figures
      rows.push(el('tr', {},
        el('td', {}, el('div', { class: 'coin' }, badge(coin, ext.symbol),
          el('div', {}, el('a', { class: 'name', href: '#' + ext.id }, ext.label),
            el('div', { class: 'sub' }, f ? ext.symbol : extSyncing(ext) ? 'syncing its chain' : 'statistics unavailable')))),
        el('td', {}, two ? f.algos.map((a) => el('div', {}, el('span', { class: 'chip' }, a.label)))
          : ext.algorithm ? el('span', { class: 'chip' }, String(ext.algorithm)) : '—'),
        el('td', { class: 'muted' }, extModes(ext, f),
          el('div', { class: 'sub' }, 'own miner program')),
        el('td', { class: 'r num' }, f ? fmtNumber(f.fee, 2) + '%' : '—'),
        two ? el('td', { class: 'r num strong' }, perAlgo(f.algos, (a) => fmtHashrate(a.rate)))
          : el('td', { class: 'r num strong' }, f ? extRate(f, f.hashrate) : '—',
            f && pct(f.hashrate, f.networkRate) ? el('div', { class: 'sub' }, pct(f.hashrate, f.networkRate)) : null),
        two ? el('td', { class: 'r num muted' }, perAlgo(f.algos, (a) => (a.networkRate > 0 ? fmtHashrate(a.networkRate) : '—')))
          : el('td', { class: 'r num muted' }, f && f.networkRate > 0 ? extRate(f, f.networkRate) : '—'),
        el('td', { class: 'r num' }, f ? fmtNumber(f.miners, 0) : '—'),
        f ? blocksCell(f.blocks24h, f.blocks24hCapped, f.lastBlock) : el('td', { class: 'r num' }, '—'),
        f ? effortCell(f.effort) : el('td', { class: 'r num' }, '—'),
        el('td', { class: 'r' }, el('a', { class: 'btn ghost small', href: '#' + ext.id, 'aria-label': 'Mine ' + ext.label }, 'Mine'))));
    }
    const extLive = extRows.map((x) => x.f).filter(Boolean);

    const recent = [...blocksOf.values()].filter(Boolean).flat().concat(extLive.flatMap((f) => f.recent))
      .sort((a, b) => new Date(b.created) - new Date(a.created)).slice(0, 10);
    const symbolFor = (block) => {
      const ext = extByKey(block.poolId);
      if (ext) return ext.symbol;
      const coin = coinOfPool(block.poolId);
      return coin ? symbolOf(coin) : '';
    };
    // For the ticker: the latest block of each coin, the orphaned ones left out.
    const latest = new Map();
    for (const block of [...blocksOf.values()].filter(Boolean).flat().concat(extLive.flatMap((f) => f.recent))) {
      const ext = extByKey(block.poolId);
      const coin = ext ? null : coinOfPool(block.poolId);
      const key = ext ? ext.id : coin ? coin.coin : '';
      const at = Date.parse(block.created);
      if (!key || block.status === 'orphaned' || !Number.isFinite(at)) continue;
      const known = latest.get(key);
      if (!known || at > known.at) latest.set(key, { key, at, created: block.created, height: Number(block.blockHeight) || 0, symbol: symbolFor(block) || key.toUpperCase() });
    }
    S.lastBlocks = [...latest.values()].sort((a, b) => b.at - a.at).slice(0, NEWS_BLOCKS);

    // Totals over the pools of the listed coins, as the API gives them.
    const all = coins.flatMap(apisOf);
    const open = coins.flatMap((coin) => coin.pools).filter((p) => p.stratum || p.minedVia).length + S.ext.length;
    const listed = coins.length + S.ext.length;
    const stat = (value, label) => el('div', { class: 'stat' }, el('span', { class: 'value' }, value), el('span', { class: 'label' }, label));

    return [
      el('section', { class: 'hero' },
        el('h1', {}, 'Multi-coin mining pool'),
        el('p', { class: 'lead' }, 'Solo or PPLNS, no account: your wallet address is your login.'),
        el('div', { class: 'stats' },
          stat(fmtNumber(listed, 0), listed === 1 ? 'active coin' : 'active coins'),
          stat(fmtNumber(open, 0), open === 1 ? 'open pool' : 'open pools'),
          stat(fmtNumber(sum(all.map((a) => a.poolStats && a.poolStats.connectedMiners)) + sum(extLive.map((f) => f.miners)), 0), 'miners online'),
          stat(fmtNumber(sum(all.map((a) => a.totalBlocks)) + sum(extLive.map((f) => f.found)), 0), 'blocks found'))),
      el('section', {},
        el('h2', {}, 'Coins'),
        listed
          ? coinsTable([{ label: 'Coin' }, { label: 'Algorithm' }, { label: 'Modes' }, { label: 'Fee', right: true }, { label: 'Pool hashrate', right: true },
            { label: 'Network', right: true }, { label: 'Miners', right: true }, { label: 'Blocks 24 h', right: true }, { label: 'Effort', right: true }, { label: '' }], rows, '')
          : el('p', { class: 'banner' }, 'No coin is open for mining right now.')),
      el('section', {},
        el('h2', {}, 'Latest blocks found'),
        blocksTable(recent, symbolFor, true)),
    ];
  }

  // ------------------------------------------------------------ coin page

  function connectBox(coin, pool, api) {
    const symbol = symbolOf(coin);

    if (pool.minedVia) {
      const parent = sitePool(pool.minedVia);
      const parentCoin = coinOfPool(pool.minedVia);
      return el('div', { class: 'connect' },
        el('h2', {}, 'Connect your miner'),
        el('p', {}, coin.label + ' is mined together with ' + parentCoin.label + ': one connection, two rewards.'),
        el('p', {}, 'Connect your miner to the ' + parentCoin.label + ' ' + schemeLabel(parent.scheme)
          + ' pool and give your ' + coin.label + ' address in the password: ',
          el('code', {}, (parent.mergedParam || 'doge') + '=YOUR_' + symbol + '_ADDRESS'), '.'),
        el('div', {}, el('a', { class: 'btn ghost', href: '#' + parentCoin.coin }, 'See the ' + parentCoin.label + ' connection')));
    }
    if (!pool.stratum) {
      return el('div', { class: 'connect' },
        el('h2', {}, 'Connect your miner'),
        el('p', {}, 'Mining on this pool is closed for now.'));
    }

    // The username and, for merged mining, the password follow what is typed in the fields.
    const typedOnMyMiner = coin.pools.map((p) => store('xp-lookup-address-' + p.id)).find(Boolean);
    const user = el('code', {});
    const userText = () => (fields.address.value() || 'YOUR_' + (symbol || 'WALLET') + '_ADDRESS') + '.' + (fields.worker.value() || 'worker_name');
    const aux = pool.mergedWith ? coinOfPool(pool.mergedWith) : null;
    const auxSymbol = aux ? symbolOf(aux) : '';
    const password = el('code', {});
    const passwordText = () => (aux ? pool.mergedParam + '=' + (auxField.value() || 'YOUR_' + auxSymbol + '_ADDRESS') : 'x');
    const show = () => { user.textContent = userText(); password.textContent = passwordText(); };
    const fields = identityFields(coin.coin, symbol, typedOnMyMiner, show);
    const auxField = aux ? keptField('connect-aux-address', aux.label + ' address', 'xp-addr-' + aux.coin, ADDRESS_OK, keptAddress(aux.coin),
      'Your ' + (auxSymbol || aux.label) + ' address', 512, 'Letters, digits and : _ . - only.', show) : null;
    if (auxField) fields.node.append(auxField.node);
    show();

    const rows = [];
    const apiPorts = (api && api.ports) || {};
    let encrypted = false;
    for (const port of pool.ports) {
      const info = apiPorts[String(port)] || {};
      encrypted = encrypted || !!info.tls;
      const url = (info.tls ? 'stratum+ssl://' : 'stratum+tcp://') + stratumHost() + ':' + port;
      rows.push(el('dt', {}, info.tls ? 'Pool address (TLS)' : 'Pool address'), el('dd', {}, el('code', {}, url), copyButton(url),
        info.difficulty !== undefined ? el('span', { class: 'muted' }, 'starting difficulty ' + fmtNumber(info.difficulty, 6)) : null));
    }
    // The certificate is the pool's own: a miner that wants to check it pins its fingerprint.
    const fingerprint = S.site.tlsFingerprint;
    if (encrypted && typeof fingerprint === 'string' && /^[0-9a-f]{64}$/.test(fingerprint)) {
      rows.push(el('dt', {}, 'TLS fingerprint'), el('dd', {}, el('code', {}, fingerprint), copyButton(fingerprint),
        el('span', { class: 'muted' }, 'SHA-256, optional: --tls-fingerprint with XMRig')));
    }
    rows.push(el('dt', {}, 'Username'), el('dd', {}, user, copyButton(userText)));
    if (aux) {
      rows.push(el('dt', {}, 'Password'),
        el('dd', {}, password, copyButton(passwordText),
          el('span', { class: 'muted' }, 'your ' + aux.label + ' address, mined at the same time')));
    } else {
      rows.push(el('dt', {}, 'Password'), el('dd', {}, password));
    }

    let note;
    if (pool.directSolo) {
      note = 'Direct solo: if you find a block, it pays your address directly. The pool never holds your reward.';
    } else if (pool.scheme === 'SOLO') {
      note = 'Solo: if you find a block, the whole reward is yours, minus the fee. It is paid once the block has matured.';
    } else if (pool.scheme === 'PPLNS') {
      note = 'PPLNS: each block the pool finds is shared between miners according to their latest shares. Balances are paid once blocks have matured, above the minimum payout.';
    }
    return el('div', { class: 'connect' },
      el('h2', {}, 'Connect your miner'),
      fields.node,
      el('p', { class: 'muted small' }, 'Type your address and a name for the machine: the values below then come out ready to copy. They stay in this browser.'),
      el('dl', { class: 'kv' }, rows),
      note ? el('p', { class: 'muted' }, note) : null);
  }

  async function poolCharts(coin, pool) {
    const key = S.range.pool;
    const query = key === 'month' ? '?r=Month&i=Day' : '?r=Day&i=Hour';
    const data = await getJSON('/api/pools/' + encodeURIComponent(pool.id) + '/performance' + query).catch(() => null);
    const stats = (data && data.stats) || [];
    const pick = (next) => { S.range.pool = next; store('xp-range-pool', next); render(); };
    return [
      el('section', {},
        el('div', { class: 'head spread' }, el('h2', {}, 'Pool hashrate'), rangeTabs(['day', 'month'], key, pick)),
        el('div', { class: 'panel' },
          chart({ aria: 'Chart of the pool hashrate', range: key, wide: true,
            series: [{ label: 'Pool hashrate', cls: 's1', points: samplesOf(stats, 'poolHashrate'), format: fmtHashrate, area: true }] }),
          el('p', { class: 'muted small' }, RANGES[key].note))),
      el('section', {},
        el('div', { class: 'charts' },
          el('div', { class: 'panel' },
            el('h2', {}, 'Miners online'),
            chart({ aria: 'Chart of the number of miners online', range: key,
              series: [{ label: 'Miners online', cls: 's2', points: samplesOf(stats, 'connectedMiners'), format: (v) => fmtNumber(v, 1), whole: true }] })),
          el('div', { class: 'panel' },
            el('h2', {}, coin.label + ' network'),
            chart({ aria: 'Charts of the network hashrate and difficulty', range: key,
              series: [
                { label: 'Network hashrate (left scale)', cls: 's1', points: samplesOf(stats, 'networkHashrate'), format: fmtHashrate, gaps: 'break' },
                { label: 'Difficulty (right scale)', cls: 's3', points: samplesOf(stats, 'networkDifficulty'), format: fmtCompact, gaps: 'break', axis: 'right' },
              ] })))),
    ];
  }

  async function renderCoin(coin) {
    if (!coin || coin.state !== 'on') {
      return [el('section', {},
        el('h1', {}, 'Coin unavailable'),
        el('p', {}, 'This coin is not open for mining. If you mined it here, your payments can still be seen under "My miner".'),
        el('div', {}, el('a', { class: 'btn', href: '#' }, 'See the coins')))];
    }
    const saved = S.mode[coin.coin] || store('xp-mode-' + coin.coin);
    const pool = coin.pools.find((p) => p.id === saved) || coin.pools[0];
    S.mode[coin.coin] = pool.id;
    const api = S.pools.get(pool.id);
    const symbol = symbolOf(coin);
    const id = encodeURIComponent(pool.id);
    const [blocks, payments] = await Promise.all([
      getJSON('/api/pools/' + id + '/blocks?page=0&pageSize=' + PAGE_SIZE).catch(() => []),
      getJSON('/api/pools/' + id + '/payments?page=0&pageSize=' + PAGE_SIZE).catch(() => []),
    ]);

    const tabs = coin.pools.length > 1 ? el('div', { class: 'tabs', role: 'tablist', 'aria-label': 'Payout scheme' },
      coin.pools.map((p) => el('button', {
        type: 'button', role: 'tab', 'aria-selected': String(p.id === pool.id),
        onclick: () => { S.mode[coin.coin] = p.id; store('xp-mode-' + coin.coin, p.id); render(); },
      }, schemeLabel(p.scheme)))) : null;

    const stats = (api && api.poolStats) || {};
    const net = (api && api.networkStats) || {};
    const pay = (api && api.paymentProcessing) || {};
    const poolRate = Number(stats.poolHashrate) || 0;
    const netRate = Number(net.networkHashrate) || 0;
    const effort = api && Number.isFinite(Number(api.poolEffort)) && api.poolEffort !== null ? Number(api.poolEffort) : null;
    const reward = api ? Number(api.blockReward) || 0 : 0;
    const tiles = api ? el('div', { class: 'tiles' },
      tile('Pool hashrate', fmtHashrate(poolRate, api), netRate > 0 ? fmtPercent(poolRate / netRate) + ' of the network' : null),
      tile('Miners online', fmtNumber(stats.connectedMiners, 0), fmtNumber(stats.sharesPerSecond, 3) + ' shares per second'),
      tile('Current round effort', effort === null ? '—' : fmtPercent(effort), '100% = one block expected on average'),
      tile('Last block found', api.lastPoolBlockTime ? fmtAgo(api.lastPoolBlockTime) : 'none', api.lastPoolBlockTime ? fmtDate(api.lastPoolBlockTime) : null),
      tile('Network hashrate', fmtHashrate(netRate, api), 'difficulty ' + fmtCompact(net.networkDifficulty)),
      tile('Block height', fmtNumber(net.blockHeight, 0), net.lastNetworkBlockTime ? 'last network block ' + fmtAgo(net.lastNetworkBlockTime) : null),
      tile('Block reward', reward > 0 ? fmtAmount(reward, symbol) : '—', reward > 0 ? 'last confirmed block of the pool' : 'known after a first confirmed block'),
      tile('Blocks found', fmtNumber(api.totalBlocks, 0),
        fmtNumber(api.totalConfirmedBlocks, 0) + ' confirmed, ' + fmtNumber(api.totalPendingBlocks, 0) + ' pending'
        + (pool.directSolo ? '' : ' · ' + fmtAmount(api.totalPaid, symbol) + ' paid')))
      : el('p', { class: 'banner bad' }, 'The statistics of this pool are unavailable for now.');
    const charts = api ? await poolCharts(coin, pool) : [];

    return [
      el('section', {},
        el('div', { class: 'head' },
          badge(coin, symbol),
          el('h1', {}, coin.label),
          symbol ? el('span', { class: 'chip' }, symbol) : null,
          api && api.coin ? el('span', { class: 'chip' }, api.coin.algorithm) : null,
          api ? el('span', { class: 'chip' }, 'fee ' + fmtNumber(api.poolFeePercent, 2) + '%') : null,
          api ? el('span', { class: 'chip' }, pool.directSolo ? 'paid in the block' : 'minimum payout ' + fmtAmount(pay.minimumPayment, symbol)) : null),
        coinLinks(coin.coin),
        tabs,
        tiles),
      charts,
      el('section', {}, connectBox(coin, pool, api)),
      el('section', {}, el('h2', {}, 'Recent blocks'), blocksTable(blocks, () => symbol, false),
        el('p', { class: 'muted small' }, 'Effort compares the work done with the work expected on average for one block: under 100% is a lucky round.')),
      pool.directSolo ? null
        : el('section', {}, el('h2', {}, 'Recent payments'), paymentsTable(payments, symbol, true)),
    ];
  }

  // ------------------------------------------------------------ page of a pool beside Miningcore

  /** FIZZY: figures per algorithm, the pool's address as the project's miner takes it. */
  function renderFizzy(ext) {
    const f = fizzyFigures(ext);
    const coin = { coin: ext.id, label: ext.label };
    const symbol = ext.symbol;
    const url = 'http://' + stratumHost() + ':' + ext.port;
    const commandCode = el('code', {});
    const command = () => 'python fizzy_miner.py --pool ' + url + ' --address ' + (fields.address.value() || 'FZY_YOUR_ADDRESS')
      + ' --worker ' + (fields.worker.value() || 'NAME') + ' --algo rx';
    const fields = identityFields(ext.id, symbol, store('xp-lookup-address-' + ext.id), () => { commandCode.textContent = command(); });
    commandCode.textContent = command();
    const last = f && f.recent.length ? f.recent.find((b) => b.status !== 'orphaned') : null;
    const share = (a) => (a.networkRate > 0 && a.rate <= a.networkRate ? ' · ' + fmtPercent(a.rate / a.networkRate) + ' of the network' : '');

    const tiles = f ? el('div', { class: 'tiles' },
      f.algos.map((a) => tile('Pool hashrate · ' + a.label, fmtHashrate(a.rate), 'estimate from the shares of the last 10 min' + share(a))),
      tile('Miners online', fmtNumber(f.miners, 0), fmtNumber(f.computers, 0) + (f.computers === 1 ? ' computer' : ' computers') + ' seen in the last 10 min'),
      tile('Last block found', last ? fmtAgo(last.created) : 'none', last ? fmtDate(last.created) + (last.algo ? ' · ' + last.algo : '') : null),
      f.algos.map((a) => tile('Network hashrate · ' + a.label, a.networkRate > 0 ? fmtHashrate(a.networkRate) : '—',
        a.networkRate > 0 ? 'estimate: difficulty ' + fmtCompact(a.diff) + ', one block every ' + fmtNumber(ext.blockSeconds / 60, 0) + ' min aimed at' : 'difficulty unknown for now')),
      tile('Block height', fmtNumber(f.height, 0), 'the latest block of the chain'),
      tile('Blocks found', fmtNumber(f.found, 0), fmtNumber(f.orphaned, 0) + ' orphaned · ' + fmtAmount(f.pending, symbol) + ' waiting for confirmations'))
      : el('p', { class: 'banner bad' }, 'The statistics of this pool are unavailable for now.');

    const limits = [
      'Only the miner of the ' + ext.label + ' project can mine here: it talks to the pool over HTTP, not Stratum. The project publishes it for Windows.',
      'PPLNS only: no solo mode, and no encrypted (TLS) port.',
      f && f.confirmations ? 'A block is credited ' + fmtNumber(f.confirmations, 0) + ' blocks after it was found. An orphaned block pays nothing.' : null,
      f ? 'Payments are automatic' + (f.payoutMin ? ', once ' + fmtAmount(f.payoutMin, symbol) + ' are due' : '')
        + (f.txFee ? '. The ' + ext.label + ' network takes a ' + fmtNumber(f.txFee, 2) + '% transaction fee out of every payment' : '') + '.' : null,
      sitePath(ext.miner) ? '"My miner" shows your computers one by one. No history charts and no calculator for this coin.'
        : 'No "My miner" page, no history charts and no calculator for this coin.',
    ].filter(Boolean);

    const blockRows = f ? f.recent.map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.blockHeight, 0)),
      el('td', {}, b.algo || '—'),
      el('td', {}, statusPill(b)),
      el('td', { class: 'num', title: b.hash }, shorten(b.hash, 12, 10)),
      el('td', { class: 'r num' }, b.reward > 0 ? fmtAmount(b.reward, symbol) : '—'),
      el('td', { title: fmtDate(b.created) }, fmtAgo(b.created)))) : [];
    const paymentRows = f ? f.payments.map((p) => el('tr', {},
      el('td', { title: fmtDate(p.created) }, fmtDate(p.created)),
      el('td', { class: 'num', title: p.address }, shorten(p.address)),
      el('td', { class: 'r num' }, fmtAmount(p.amount, symbol)),
      el('td', { class: 'r num' }, fmtAmount(p.fee, symbol)),
      el('td', { class: 'num', title: p.txid }, shorten(p.txid, 12, 10)))) : [];

    return [
      el('section', {},
        el('div', { class: 'head' },
          badge(coin, symbol),
          el('h1', {}, ext.label),
          el('span', { class: 'chip' }, symbol),
          ext.algorithm ? el('span', { class: 'chip' }, String(ext.algorithm)) : null,
          el('span', { class: 'chip' }, 'PPLNS'),
          f ? el('span', { class: 'chip' }, 'fee ' + fmtNumber(f.fee, 2) + '%') : null,
          f && f.payoutMin ? el('span', { class: 'chip' }, 'minimum payout ' + fmtAmount(f.payoutMin, symbol)) : null),
        coinLinks(ext.id),
        el('p', { class: 'muted' }, ext.label + ' has its own pool protocol and its own miner, and two mining algorithms on one chain. This pool runs beside the others: '
          + 'it shows current figures only, without history charts.'),
        f && !f.payouts ? el('p', { class: 'banner bad' }, 'Payments are paused on this pool for now. Shares and balances keep being counted.') : null,
        tiles),
      el('section', {}, el('div', { class: 'connect' },
        el('h2', {}, 'Connect your miner'),
        fields.node,
        el('p', { class: 'muted small' }, 'Type your address and a name for the computer: the command below then comes out ready to copy. They stay in this browser.'),
        el('dl', { class: 'kv' },
          el('dt', {}, 'Pool address'), el('dd', {}, el('code', {}, url), copyButton(url)),
          el('dt', {}, 'In FIZZY HQ'), el('dd', {}, 'Press Pool, paste the pool address, press Save, then Start.'),
          el('dt', {}, 'Command'), el('dd', {}, commandCode, copyButton(command),
            el('span', { class: 'muted' }, 'for RandomX; with --algo fizzy for FIZZYHASH')),
          el('dt', {}, 'Miner'), el('dd', {},
            typeof ext.minerUrl === 'string' && /^https:\/\/github\.com\//.test(ext.minerUrl)
              ? el('a', { href: ext.minerUrl, rel: 'noopener noreferrer', target: '_blank' }, 'Download ' + ext.label + ' (GitHub)')
              : 'the ' + ext.label + ' package',
            el('span', { class: 'muted' }, 'node, wallet and miner of the ' + ext.label + ' project' + (f && f.version ? ' · this pool runs ' + f.version : '')))),
        el('p', { class: 'muted' }, 'Your address is your login: no account, no password. PPLNS: each block the pool finds is shared between miners according to their latest shares on the algorithm of that block.'),
        el('ul', { class: 'muted limits' }, limits.map((line) => el('li', {}, line))))),
      el('section', {}, el('h2', {}, 'Recent blocks'),
        table([{ label: 'Height', right: true }, { label: 'Algorithm' }, { label: 'Status' }, { label: 'Hash' }, { label: 'Reward', right: true }, { label: 'Found' }], blockRows,
          f ? 'No block found yet.' : 'Unavailable for now.')),
      el('section', {}, el('h2', {}, 'Recent payments'),
        table([{ label: 'Date' }, { label: 'Address' }, { label: 'Amount', right: true }, { label: 'Network fee', right: true }, { label: 'Transaction' }], paymentRows,
          f ? 'No payment yet.' : 'Unavailable for now.'),
        f ? el('p', { class: 'muted small' }, fmtAmount(f.paid, symbol) + ' paid so far, ' + fmtAmount(f.owed, symbol) + ' due to miners. The amount is what the miner received; the network fee was taken on top of it from the balance.') : null),
    ];
  }

  function renderExternal(ext) {
    if (ext.kind === 'fizzy-pool') return renderFizzy(ext);
    if (ext.kind === 'canary-pool') return renderCanary(ext);
    if (ext.kind === 'nostra-pool') return renderNostra(ext);
    if (ext.kind === 'covenant-pool') return renderCovenant(ext);
    if (ext.kind === 'imoney-pool') return renderImoney(ext);
    if (ext.kind === 'shear-pool') return renderShear(ext);
    const f = ltrFigures(ext);
    const coin = { coin: ext.id, label: ext.label };
    const symbol = ext.symbol;
    const host = stratumHost();
    const commandCode = el('code', {});
    const command = () => 'ltr-miner --pool ' + host + ':' + ext.port + ' --user ' + (fields.address.value() || 'lt1YOUR_ADDRESS')
      + ' --worker ' + (fields.worker.value() || 'NAME') + ' --large-pages';
    const fields = identityFields(ext.id, symbol, store('xp-lookup-address-' + ext.id), () => { commandCode.textContent = command(); });
    commandCode.textContent = command();
    const minPayout = Number(ext.minPayout) > 0 ? Number(ext.minPayout) : 0;
    const maturity = Number.isInteger(ext.maturityBlocks) && ext.maturityBlocks > 0 ? ext.maturityBlocks : 0;
    const perIp = Number.isInteger(ext.maxPerIp) && ext.maxPerIp > 0 ? ext.maxPerIp : 0;
    const version = typeof ext.minerVersion === 'string' && /^[0-9][0-9a-z.-]{0,20}$/.test(ext.minerVersion) ? ext.minerVersion : '';
    const last = f && f.recent.length ? f.recent[0] : null;

    const tiles = f ? el('div', { class: 'tiles' },
      tile('Pool hashrate', fmtHashrate(f.hashrate), 'estimate from the shares of the last ' + fmtNumber(f.minutes, 0) + ' min'
        + (f.networkRate > 0 && f.hashrate <= f.networkRate ? ' · ' + fmtPercent(f.hashrate / f.networkRate) + ' of the network' : '')),
      tile('Miners online', fmtNumber(f.miners, 0), 'connections to the pool'),
      tile('Shares accepted', fmtNumber(f.sharesAccepted, 0), fmtNumber(f.sharesRejected, 0) + ' refused, since the pool started ' + fmtDuration(f.uptime / 86400) + ' ago'),
      tile('Last block found', last ? fmtAgo(last.created) : 'none', last ? fmtDate(last.created) : null),
      tile('Network hashrate', f.networkRate > 0 ? fmtHashrate(f.networkRate) : '—',
        f.measured ? 'estimate: work of the last ' + fmtNumber(f.measured.blocks, 0) + ' blocks, found in ' + fmtDuration(f.measured.seconds / 86400)
          : f.networkRate > 0 ? 'estimate: ' + fmtCompact(f.blockWork) + ' hashes expected per block, one block every ' + fmtNumber(ext.blockSeconds, 0) + ' s' : null),
      tile('Job height', f.height === null ? '—' : fmtNumber(f.height, 0), f.height === null ? 'the pool has no work from its node' : 'the block being mined'),
      tile('Block reward', f.reward > 0 ? fmtAmount(f.reward, symbol) : '—', f.reward > 0 ? 'of the block being mined, fees included' : null),
      tile('Blocks found', fmtNumber(f.found, 0), 'since the pool started · ' + fmtNumber(f.refused, 0) + ' refused by the node'))
      : el('p', { class: 'banner bad' }, 'The statistics of this pool are unavailable for now.');

    const limits = [
      'Only the command-line ltr-miner can mine on a pool. The desktop and Android applications mine solo.',
      'PPLNS only: no solo mode, and no encrypted (TLS) port.',
      perIp ? 'At most ' + fmtNumber(perIp, 0) + ' connections per IP address.' : null,
      'Payments: ' + (typeof ext.payoutEvery === 'string' && /^[a-z0-9 ]{1,40}$/.test(ext.payoutEvery) ? ext.payoutEvery : 'by the operator')
        + (minPayout ? ', once ' + fmtAmount(minPayout, symbol) + ' are due' : '')
        + (maturity ? '. A block can be paid ' + fmtNumber(maturity, 0) + ' blocks after it was found' : '') + '.',
      sitePath(ext.miner)
        ? '"My miner" shows your address as a whole: no detail per machine, and no calculator for this coin.'
        : 'No "My miner" page and no calculator for this coin: the pool program publishes no figure per address.',
    ].filter(Boolean);

    const recentRows = f ? f.recent.map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.blockHeight, 0)),
      el('td', { class: 'num', title: b.hash }, shorten(b.hash, 12, 10)),
      el('td', { class: 'r num' }, b.reward > 0 ? fmtAmount(b.reward, symbol) : '—'),
      el('td', { title: fmtDate(b.created) }, fmtAgo(b.created)))) : [];

    return [
      el('section', {},
        el('div', { class: 'head' },
          badge(coin, symbol),
          el('h1', {}, ext.label),
          el('span', { class: 'chip' }, symbol),
          ext.algorithm ? el('span', { class: 'chip' }, String(ext.algorithm)) : null,
          el('span', { class: 'chip' }, 'PPLNS'),
          f ? el('span', { class: 'chip' }, 'fee ' + fmtNumber(f.fee, 2) + '%') : null,
          minPayout ? el('span', { class: 'chip' }, 'minimum payout ' + fmtAmount(minPayout, symbol)) : null),
        coinLinks(ext.id),
        el('p', { class: 'muted' }, ext.label + ' has its own pool protocol and its own miner. This pool runs beside the others: '
          + 'it shows current figures only, without history charts.'),
        tiles),
      el('section', {}, el('div', { class: 'connect' },
        el('h2', {}, 'Connect your miner'),
        fields.node,
        el('p', { class: 'muted small' }, 'Type your address and a name for the machine: the command below then comes out ready to copy. They stay in this browser.'),
        el('dl', { class: 'kv' },
          el('dt', {}, 'Pool address'), el('dd', {}, el('code', {}, host + ':' + ext.port), copyButton(host + ':' + ext.port)),
          el('dt', {}, 'Command'), el('dd', {}, commandCode, copyButton(command)),
          el('dt', {}, 'Miner'), el('dd', {},
            typeof ext.minerUrl === 'string' && /^https:\/\/github\.com\//.test(ext.minerUrl)
              ? el('a', { href: ext.minerUrl, rel: 'noopener noreferrer', target: '_blank' }, 'Download ltr-miner' + (version ? ' ' + version : '') + ' (GitHub)')
              : 'ltr-miner' + (version ? ' ' + version : ''),
            el('span', { class: 'muted' }, 'the command-line miner of the ' + ext.label + ' project'))),
        el('p', { class: 'muted' }, 'Your address is your login: no account, no password. PPLNS: each block the pool finds is shared between miners according to their latest shares.'),
        el('ul', { class: 'muted limits' }, limits.map((text) => el('li', {}, text))))),
      el('section', {}, el('h2', {}, 'Recent blocks'),
        table([{ label: 'Height', right: true }, { label: 'Hash' }, { label: 'Reward', right: true }, { label: 'Found' }], recentRows,
          f ? 'No block found yet.' : 'Unavailable for now.'),
        el('p', { class: 'muted small' }, 'The latest blocks the node accepted from this pool. The "Blocks found" count above starts again from zero when the pool program restarts.')),
    ];
  }

  // ------------------------------------------------------------ miner page

  async function minerResult(poolId, address) {
    const coin = coinOfPool(poolId);
    const pool = sitePool(poolId);
    const api = S.pools.get(poolId);
    const symbol = symbolOf(coin);
    const base = '/api/pools/' + encodeURIComponent(poolId) + '/miners/' + encodeURIComponent(address);
    let stats;
    try {
      stats = await getJSON(base);
    } catch (error) {
      return [el('p', { class: 'banner bad' }, 'No data for this address on this pool (' + error.message + '). Check the address and the pool chosen.')];
    }
    // The API answers with zeros for an address it has never seen.
    const known = stats.performance || Number(stats.totalPaid) || Number(stats.pendingBalance) || Number(stats.pendingShares)
      || stats.totalConfirmedBlocks || stats.totalPendingBlocks;
    if (!known) {
      return [el('p', { class: 'banner' }, 'No known activity for this address on this pool. Check the address and the pool chosen.')];
    }
    const key = S.range.miner;
    const mode = { hour: 'Hour', day: 'Day', month: 'Month' }[key];
    const page = '?page=0&pageSize=' + PAGE_SIZE;
    const [perf, payments, daily, changes] = await Promise.all([
      getJSON(base + '/performance?mode=' + mode).catch(() => []),
      pool.directSolo ? [] : getJSON(base + '/payments' + page).catch(() => []),
      pool.directSolo ? [] : getJSON(base + '/earnings/daily' + page).catch(() => []),
      pool.directSolo ? [] : getJSON(base + '/balancechanges' + page).catch(() => []),
    ]);

    const workers = Object.entries((stats.performance && stats.performance.workers) || {});
    const rate = workers.reduce((sum, [, w]) => sum + (Number(w.hashrate) || 0), 0);
    const poolRate = Number(api && api.poolStats && api.poolStats.poolHashrate) || 0;
    const net = (api && api.networkStats) || {};
    const effort = Number(stats.minerEffort);
    const workerRows = workers.map(([name, w]) => el('tr', {},
      el('td', {}, name || '(unnamed)'),
      el('td', { class: 'r num' }, fmtHashrate(w.hashrate, api)),
      el('td', { class: 'r num' }, fmtNumber(w.sharesPerSecond, 3)),
      el('td', { class: 'r num' }, Number(w.bestShare) > 0 ? fmtCompact(w.bestShare) : '—')));

    // One line per machine while that stays readable, their sum beyond.
    const samples = Array.isArray(perf) ? perf : [];
    const names = [...new Set(samples.flatMap((s) => Object.keys(s.workers || {})))].sort();
    const valueOf = (s, name) => Number(s.workers && s.workers[name] && s.workers[name].hashrate) || 0;
    const classes = ['s1', 's2', 's3', 's4', 's5'];
    const series = names.length <= classes.length
      ? names.map((name, i) => ({ label: name || '(unnamed)', cls: classes[i], format: fmtHashrate,
        points: samples.map((s) => ({ t: Date.parse(s.created), v: valueOf(s, name) })) }))
      : [{ label: 'Total of the ' + names.length + ' workers', cls: 's1', format: fmtHashrate, area: true,
        points: samples.map((s) => ({ t: Date.parse(s.created), v: names.reduce((sum, name) => sum + valueOf(s, name), 0) })) }];
    const pick = (next) => { S.range.miner = next; store('xp-range-miner', next); render(); };

    const dailyRows = (Array.isArray(daily) ? daily : []).map((d) => el('tr', {},
      el('td', {}, new Date(d.date).toLocaleDateString('en-US', { day: 'numeric', month: 'short', year: 'numeric' })),
      el('td', { class: 'r num' }, fmtAmount(d.amount, symbol))));
    const changeRows = (Array.isArray(changes) ? changes : []).map((c) => el('tr', {},
      el('td', { title: fmtDate(c.created) }, fmtDate(c.created)),
      el('td', { class: 'wrap' }, c.usage || '—'),
      el('td', { class: 'r num' }, (Number(c.amount) > 0 ? '+' : '') + fmtAmount(c.amount, symbol))));

    return [
      el('div', { class: 'tiles' },
        tile('Current hashrate', fmtHashrate(rate, api), poolRate > 0 && rate > 0 && rate <= poolRate ? fmtPercent(rate / poolRate) + ' of the pool' : null),
        tile('Workers online', fmtNumber(workers.length, 0)),
        pool.directSolo
          ? tile('Pending balance', 'not applicable', 'the block pays your address directly')
          : tile('Pending balance', fmtAmount(stats.pendingBalance, symbol), 'paid above the minimum payout'),
        pool.directSolo ? null : tile('Total paid', fmtAmount(stats.totalPaid, symbol), stats.lastPayment ? 'last payment ' + fmtAgo(stats.lastPayment) : null),
        pool.directSolo ? null : tile('Paid today', fmtAmount(stats.todayPaid, symbol)),
        tile('Best share', Number(stats.bestShare) > 0 ? fmtCompact(stats.bestShare) : '—',
          net.networkDifficulty ? 'network difficulty: ' + fmtCompact(net.networkDifficulty) : null),
        tile('Miner effort', Number.isFinite(effort) && effort > 0 ? fmtPercent(effort) : '—', 'since the last block of the pool'),
        tile('Blocks found', fmtNumber((stats.totalConfirmedBlocks || 0) + (stats.totalPendingBlocks || 0), 0),
          fmtNumber(stats.totalConfirmedBlocks, 0) + ' confirmed, ' + fmtNumber(stats.totalPendingBlocks, 0) + ' pending')),
      el('div', { class: 'head spread' }, el('h2', {}, 'Hashrate by worker'), rangeTabs(['hour', 'day', 'month'], key, pick)),
      el('div', { class: 'panel' },
        chart({ aria: 'Charts of the hashrate of each worker', range: key, wide: true, series }),
        el('p', { class: 'muted small' }, RANGES[key].note + ' ' + RANGES[key].stop)),
      el('h2', {}, 'Workers'),
      table([{ label: 'Name' }, { label: 'Hashrate', right: true }, { label: 'Shares per second', right: true }, { label: 'Best share', right: true }], workerRows,
        'No worker active right now.'),
      pool.directSolo ? null : el('h2', {}, 'Payments received'),
      pool.directSolo ? null : paymentsTable(payments, symbol, false),
      pool.directSolo ? null : el('h2', {}, 'Payouts per day'),
      pool.directSolo ? null : table([{ label: 'Day' }, { label: 'Amount', right: true }], dailyRows, 'No payout yet.'),
      pool.directSolo ? null : el('h2', {}, 'Balance changes'),
      pool.directSolo ? null : table([{ label: 'Date' }, { label: 'Reason' }, { label: 'Amount', right: true }], changeRows, 'No change yet.'),
    ];
  }

  /** A miner of a pool beside Miningcore: what its miner service knows of one address. */
  /** A miner of the FIZZY pool: what the pool program itself publishes for one address. */
  async function fizzyMinerResult(ext, address) {
    if (!FZY_ADDRESS.test(address)) {
      return [el('p', { class: 'banner bad' }, 'This is not a ' + ext.label + ' address: FZY followed by 40 characters, digits and letters a to f.')];
    }
    let d;
    try {
      d = await getJSON(ext.miner + address);
    } catch (error) {
      return [el('p', { class: 'banner bad' }, 'The figures per miner of this pool are unavailable for now (' + error.message + ').')];
    }
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const symbol = ext.symbol;
    const workers = d && Array.isArray(d.workers) ? d.workers.filter((w) => w && typeof w === 'object') : [];
    const payments = d && Array.isArray(d.payments) ? d.payments.filter((p) => p && typeof p === 'object') : [];
    const found = d && Array.isArray(d.blocks) ? d.blocks.map(num) : [];
    if (!d || typeof d !== 'object' || !(workers.length || payments.length || num(d.owed) || num(d.pending) || num(d.paid))) {
      return [el('p', { class: 'banner' }, 'No known activity for this address on this pool. Check the address and the pool chosen.')];
    }
    const rates = d.hashrate && typeof d.hashrate === 'object' ? d.hashrate : {};
    const online = workers.filter((w) => w.online === true).length;
    const iso = (seconds) => new Date(num(seconds) * 1000).toISOString();

    const tiles = el('div', { class: 'tiles' },
      FZY_ALGOS.map(([key, label]) => tile('Hashrate · ' + label, fmtHashrate(rates[key]), 'estimate, last 10 min, all computers of this address')),
      tile('Computers online', fmtNumber(online, 0), 'of ' + fmtNumber(workers.length, 0) + ' seen since the pool program started'),
      tile('Share of recent work', fmtPercent(num(d.share_pct) / 100), 'your part of the shares the pool keeps for the next blocks'),
      tile('Balance due', fmtAmount(num(d.owed), symbol), num(d.payout_min) > 0 ? 'paid automatically from ' + fmtAmount(num(d.payout_min), symbol) : null),
      tile('Waiting for confirmations', fmtAmount(num(d.pending), symbol), 'your part of blocks not credited yet'),
      tile('Total paid', fmtAmount(num(d.paid), symbol), 'received by this address'),
      tile('Blocks found', fmtNumber(found.length, 0) + (found.length >= 10 ? '+' : ''),
        found.length ? 'by this address (the pool lists the last 10), latest at height ' + fmtNumber(found[0], 0) : 'by this address'));

    const workerRows = workers.map((w) => {
      const r = w.hashrate && typeof w.hashrate === 'object' ? w.hashrate : {};
      return el('tr', {},
        el('td', {}, String(w.name === undefined ? '' : w.name).slice(0, 32)),
        el('td', {}, el('span', { class: 'pill ' + (w.online === true ? 'ok' : 'warn') }, w.online === true ? 'online' : 'offline')),
        FZY_ALGOS.map(([key]) => el('td', { class: 'r num' }, fmtHashrate(r[key]))),
        el('td', { class: 'r num' }, fmtNumber(w.shares, 0)),
        el('td', {}, fmtAgo(new Date(Date.now() - num(w.last) * 1000).toISOString())));
    });
    const paymentRows = payments.map((p) => el('tr', {},
      el('td', { title: fmtDate(iso(p.time)) }, fmtDate(iso(p.time))),
      el('td', { class: 'r num' }, fmtAmount(num(p.amount) / FZY_UNIT, symbol)),
      el('td', { class: 'r num' }, fmtAmount(num(p.fee) / FZY_UNIT, symbol)),
      el('td', { class: 'num', title: typeof p.txid === 'string' ? p.txid : '' }, shorten(typeof p.txid === 'string' ? p.txid : '', 12, 10))));

    return [
      tiles,
      el('h2', {}, 'Computers'),
      table([{ label: 'Name' }, { label: 'State' }].concat(FZY_ALGOS.map((a) => ({ label: a[1], right: true })))
        .concat([{ label: 'Shares', right: true }, { label: 'Last share' }]), workerRows, 'No computer seen since the pool program started.'),
      el('p', { class: 'muted small' }, 'Shares are counted since the pool program started. A computer is online when it sent a share in the last 2 minutes.'),
      el('h2', {}, 'Payments'),
      table([{ label: 'Date' }, { label: 'Amount', right: true }, { label: 'Network fee', right: true }, { label: 'Transaction' }], paymentRows, 'No payment yet.'),
      el('p', { class: 'muted small' }, 'The last 10 payments. The amount is what this address received; the network fee was taken on top of it from the balance. No history chart for this pool.'),
    ];
  }

  /** A miner of the Canary pool: what the pool program itself publishes for one address. */
  async function canaryMinerResult(ext, address) {
    const f = canaryFigures(ext);
    const prefix = f ? f.addressPrefix : CANARY_PREFIX.mainnet;
    if (!(address.startsWith(prefix) && /^[a-z0-9]{40,200}$/.test(address))) {
      return [el('p', { class: 'banner bad' }, 'This is not a ' + ext.label + ' address: it starts with ' + prefix + ', lower-case letters and digits only, about 120 characters, without the name of the computer.')];
    }
    let d;
    try {
      d = await getJSON(ext.miner + address);
    } catch (error) {
      return [el('p', { class: 'banner bad' }, 'The figures per miner of this pool are unavailable for now (' + error.message + ').')];
    }
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const symbol = ext.symbol;
    const workers = d && Array.isArray(d.workers) ? d.workers.filter((w) => w && typeof w === 'object') : [];
    const payments = d && Array.isArray(d.payments) ? d.payments.filter((p) => p && typeof p === 'object') : [];
    if (!d || typeof d !== 'object' || !(workers.length || payments.length || num(d.balance) || num(d.pending) || num(d.paid))) {
      return [el('p', { class: 'banner' }, 'No known activity for this address on this pool. Check the address and the pool chosen.')];
    }
    const iso = (seconds) => new Date(num(seconds) * 1000).toISOString();
    const accepted = workers.reduce((sum, w) => sum + num(w.accepted), 0);
    const rejected = workers.reduce((sum, w) => sum + num(w.rejected), 0);

    const tiles = el('div', { class: 'tiles' },
      tile('Rate', fmtTickets(num(d.hashrate)), 'estimate from the latest shares, all computers of this address'),
      tile('Computers connected', fmtNumber(workers.length, 0), workers.length ? 'right now' : 'none right now'),
      tile('Shares', fmtNumber(accepted, 0), fmtNumber(rejected, 0) + ' refused · since these computers connected'),
      tile('Balance due', fmtAmount(num(d.balance), symbol), f && f.payoutMin > 0 ? 'paid automatically from ' + fmtAmount(f.payoutMin, symbol) : null),
      tile('Waiting for confirmations', fmtAmount(num(d.pending), symbol), 'your part of blocks not credited yet'),
      tile('Total paid', fmtAmount(num(d.paid), symbol), 'received by this address · ' + fmtAmount(num(d.fees), symbol) + ' of network fees'));

    const workerRows = workers.map((w) => el('tr', {},
      el('td', {}, String(w.worker === undefined ? '' : w.worker).slice(0, 32)),
      el('td', {}, canaryMode(w.mode) || '—'),
      el('td', { class: 'r num' }, fmtTickets(num(w.hashrate))),
      el('td', { class: 'r num' }, fmtCompact(num(w.difficulty))),
      el('td', { class: 'r num' }, fmtNumber(num(w.accepted), 0)),
      el('td', { class: 'r num' }, fmtNumber(num(w.rejected), 0)),
      el('td', {}, num(w.last_share) > 0 ? fmtAgo(iso(w.last_share)) : 'none yet')));
    const paymentRows = payments.map((p) => el('tr', {},
      el('td', { title: fmtDate(iso(p.time)) }, fmtDate(iso(p.time))),
      el('td', { class: 'r num' }, fmtAmount(num(p.amount), symbol)),
      el('td', { class: 'r num' }, fmtAmount(num(p.fee), symbol)),
      el('td', { class: 'num', title: typeof p.txid === 'string' ? p.txid : '' }, shorten(typeof p.txid === 'string' ? p.txid : '', 12, 10))));

    return [
      d.payment_to_check === true ? el('p', { class: 'banner bad' }, 'A payment to this address is being checked by the operator: no new payment is sent to it until then. Nothing is lost.') : null,
      tiles,
      el('h2', {}, 'Computers'),
      table([{ label: 'Name' }, { label: 'Mode' }, { label: 'Rate', right: true }, { label: 'Share difficulty', right: true },
        { label: 'Shares', right: true }, { label: 'Refused', right: true }, { label: 'Last share' }], workerRows, 'No computer connected right now.'),
      el('p', { class: 'muted small' }, 'Only the computers connected right now are listed, with their shares since they connected. Balances and payments are kept whatever happens.'),
      el('h2', {}, 'Payments'),
      table([{ label: 'Date' }, { label: 'Amount', right: true }, { label: 'Network fee', right: true }, { label: 'Transaction' }], paymentRows, 'No payment yet.'),
      el('p', { class: 'muted small' }, 'The last 50 payments. The amount is what this address received, the network fee already taken out. No history chart for this pool.'),
    ].filter(Boolean);
  }

  /** A miner of the Nostra pool: what the pool program itself publishes for one address. */
  async function nostraMinerResult(ext, typed) {
    const address = typed.toLowerCase();
    if (!NOSTRA_ADDRESS.test(address)) {
      return [el('p', { class: 'banner bad' }, 'This is not a ' + ext.label + ' address: 0x followed by 64 characters, digits and the letters a to f, without the name of the computer.')];
    }
    const f = nostraFigures(ext);
    let d;
    try {
      d = await getJSON(ext.miner + address);
    } catch (error) {
      return [el('p', { class: 'banner bad' }, 'The figures per miner of this pool are unavailable for now (' + error.message + ').')];
    }
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const symbol = ext.symbol;
    const workers = d && Array.isArray(d.workers) ? d.workers.filter((w) => w && typeof w === 'object') : [];
    // A payment the chain never took is not one: its amount is back in the balance.
    const payments = d && Array.isArray(d.payments) ? d.payments.filter((p) => p && typeof p === 'object' && p.void !== true) : [];
    if (!d || typeof d !== 'object' || !(workers.length || payments.length || num(d.balance) || num(d.pending) || num(d.paid))) {
      return [el('p', { class: 'banner' }, 'No known activity for this address on this pool. Check the address and the pool chosen.')];
    }
    const iso = (seconds) => new Date(num(seconds) * 1000).toISOString();
    const accepted = workers.reduce((sum, w) => sum + num(w.accepted), 0);
    const rejected = workers.reduce((sum, w) => sum + num(w.rejected), 0);

    const tiles = el('div', { class: 'tiles' },
      tile('Hashrate', fmtHashrate(num(d.hashrate)), 'estimate from the shares of the last minutes, all computers of this address'),
      tile('Computers connected', fmtNumber(workers.length, 0), workers.length ? 'right now' : 'none right now'),
      tile('Shares', fmtNumber(accepted, 0), fmtNumber(rejected, 0) + ' refused · since these computers connected'),
      tile('Balance due', fmtAmount(num(d.balance), symbol), f && f.payoutMin > 0 ? 'paid automatically from ' + fmtAmount(f.payoutMin, symbol) : null),
      tile('Waiting for confirmations', fmtAmount(num(d.pending), symbol), 'your part of blocks not credited yet'),
      tile('Total paid', fmtAmount(num(d.paid), symbol), 'received by this address · ' + fmtAmount(num(d.fees), symbol) + ' of network fees'));

    const workerRows = workers.map((w) => el('tr', {},
      el('td', {}, String(w.worker === undefined ? '' : w.worker).slice(0, 32)),
      el('td', {}, canaryMode(w.mode) || '—'),
      el('td', { class: 'r num' }, fmtHashrate(num(w.hashrate))),
      el('td', { class: 'r num' }, fmtCompact(num(w.difficulty))),
      el('td', { class: 'r num' }, fmtNumber(num(w.accepted), 0)),
      el('td', { class: 'r num' }, fmtNumber(num(w.rejected), 0)),
      el('td', {}, num(w.last_share) > 0 ? fmtAgo(iso(w.last_share)) : 'none yet')));
    const paymentRows = payments.map((p) => el('tr', {},
      el('td', { title: fmtDate(iso(p.time)) }, fmtDate(iso(p.time))),
      el('td', { class: 'r num' }, fmtAmount(num(p.amount), symbol)),
      el('td', { class: 'r num' }, fmtAmount(num(p.fee), symbol)),
      el('td', {}, Number.isInteger(p.height) && p.height > 0 ? 'block ' + fmtNumber(p.height, 0) : 'waiting for a block'),
      el('td', { class: 'num', title: typeof p.txid === 'string' ? p.txid : '' }, shorten(typeof p.txid === 'string' ? p.txid : '', 12, 10))));

    return [
      d.payment_to_check === true ? el('p', { class: 'banner bad' }, 'A payment to this address is being checked by the operator: no new payment is sent to it until then. Nothing is lost.') : null,
      tiles,
      el('h2', {}, 'Computers'),
      table([{ label: 'Name' }, { label: 'Mode' }, { label: 'Hashrate', right: true }, { label: 'Share difficulty', right: true },
        { label: 'Shares', right: true }, { label: 'Refused', right: true }, { label: 'Last share' }], workerRows, 'No computer connected right now.'),
      el('p', { class: 'muted small' }, 'Only the computers connected right now are listed, with their shares since they connected. A computer that has just started shows a hashrate after a few minutes. Balances and payments are kept whatever happens.'),
      el('h2', {}, 'Payments'),
      table([{ label: 'Date' }, { label: 'Amount', right: true }, { label: 'Network fee', right: true }, { label: 'On the chain' }, { label: 'Payment' }], paymentRows, 'No payment yet.'),
      el('p', { class: 'muted small' }, 'The last 50 payments. The amount is what this address received, the network fee already taken out. No history chart for this pool.'),
    ].filter(Boolean);
  }

  /** A miner of the Covenant Standard pool: what the pool itself publishes for one address. */
  async function covenantMinerResult(ext, typed) {
    const address = covenantAddress(typed);
    if (!COVENANT_ADDRESS.test(address)) {
      return [el('p', { class: 'banner bad' }, 'This is not a ' + ext.label + ' address: CVN_ followed by 48 characters, digits and the letters a to f, without the name of the computer.')];
    }
    const f = covenantFigures(ext);
    let d;
    try {
      d = await getJSON(ext.miner + address);
    } catch (error) {
      return [el('p', { class: 'banner bad' }, 'The figures per miner of this pool are unavailable for now (' + error.message + ').')];
    }
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const symbol = ext.symbol;
    const workers = d && Array.isArray(d.workers) ? d.workers.filter((w) => w && typeof w === 'object') : [];
    const payments = d && Array.isArray(d.payments) ? d.payments.filter((p) => p && typeof p === 'object') : [];
    if (!d || typeof d !== 'object' || !(workers.length || payments.length || num(d.balance) || num(d.pending) || num(d.paid))) {
      return [el('p', { class: 'banner' }, 'No known activity for this address on this pool. Check the address and the pool chosen.')];
    }
    const iso = (seconds) => new Date(num(seconds) * 1000).toISOString();
    const accepted = workers.reduce((sum, w) => sum + num(w.accepted), 0);
    const rejected = workers.reduce((sum, w) => sum + num(w.rejected), 0);

    const every = f ? covenantEvery(f.payoutInterval) : '';
    const tiles = el('div', { class: 'tiles' },
      tile('Hashrate', fmtHashrate(num(d.hashrate)), 'estimate from the shares of the last minutes, all computers of this address'),
      tile('Computers connected', fmtNumber(workers.length, 0), workers.length ? 'right now' : 'none right now'),
      tile('Shares', fmtNumber(accepted, 0), fmtNumber(rejected, 0) + ' refused · since these computers connected'),
      tile('Balance due', fmtAmount(num(d.balance), symbol), f && f.payoutMin > 0 ? 'paid automatically from ' + fmtAmount(f.payoutMin, symbol) + (every ? ', ' + every : '') : null),
      tile('Waiting for confirmations', fmtAmount(num(d.pending), symbol), 'your part of blocks not credited yet'),
      tile('Total paid', fmtAmount(num(d.paid), symbol), 'received by this address · ' + fmtAmount(num(d.fees), symbol) + ' of network fees'));

    const workerRows = workers.map((w) => el('tr', {},
      el('td', {}, String(w.worker === undefined ? '' : w.worker).slice(0, 32) || '—'),
      el('td', {}, canaryMode(w.mode) || '—'),
      el('td', { class: 'r num' }, fmtHashrate(num(w.hashrate))),
      el('td', { class: 'r num' }, fmtCompact(num(w.difficulty))),
      el('td', { class: 'r num' }, fmtNumber(num(w.accepted), 0)),
      el('td', { class: 'r num' }, fmtNumber(num(w.rejected), 0)),
      el('td', {}, num(w.last_share) > 0 ? fmtAgo(iso(w.last_share)) : 'none yet')));
    const paymentRows = payments.map((p) => el('tr', {},
      el('td', { title: fmtDate(iso(p.time)) }, fmtDate(iso(p.time))),
      el('td', { class: 'r num' }, fmtAmount(num(p.amount), symbol)),
      el('td', { class: 'r num' }, fmtAmount(num(p.fee), symbol)),
      el('td', {}, Number.isInteger(p.height) && p.height > 0 ? 'block ' + fmtNumber(p.height, 0) : 'waiting for a block'),
      el('td', { class: 'num', title: typeof p.txid === 'string' ? p.txid : '' }, shorten(typeof p.txid === 'string' ? p.txid : '', 12, 10))));

    return [
      f && covenantTest(f.network) ? el('p', { class: 'banner' }, 'Test network (' + f.network + '): these coins have no value.') : null,
      d.payment_to_check === true ? el('p', { class: 'banner bad' }, 'A payment to this address is being checked by the operator: no new payment is sent to it until then. Nothing is lost.') : null,
      tiles,
      el('h2', {}, 'Computers'),
      table([{ label: 'Name' }, { label: 'Mode' }, { label: 'Hashrate', right: true }, { label: 'Share difficulty', right: true },
        { label: 'Shares', right: true }, { label: 'Refused', right: true }, { label: 'Last share' }], workerRows, 'No computer connected right now.'),
      el('p', { class: 'muted small' }, 'Only the computers connected right now are listed, with their shares since they connected. A computer that has just started shows a hashrate after a few minutes. What is paid and due is kept by the pool whatever happens.'),
      el('h2', {}, 'Payments'),
      table([{ label: 'Date' }, { label: 'Amount', right: true }, { label: 'Network fee', right: true }, { label: 'On the chain' }, { label: 'Payment' }], paymentRows, 'No payment yet.'),
      el('p', { class: 'muted small' }, 'The latest payments. The amount is what this address received, its part of the network fee already taken out. No history chart for this pool.'),
    ].filter(Boolean);
  }

  /** A worker of the Shear pool: what the pool itself has counted for one worker name since it started. */
  async function shearMinerResult(ext, name) {
    if (!SHEAR_WORKER_OK.test(name)) {
      return [el('p', { class: 'banner bad' }, 'This is not a worker name: letters, digits, _ and - only, 32 at most, as given to the miner with --worker. The pool never sees your mining tag or any address.')];
    }
    let d;
    try {
      d = await getJSON(ext.miner + name);
    } catch (error) {
      if (error.message === 'not found') {
        return [el('p', { class: 'banner' }, 'The pool has not seen this worker name since it last started. Names are matched exactly: Rig1 and rig1 are two workers.')];
      }
      return [el('p', { class: 'banner bad' }, 'The figures per worker of this pool are unavailable for now (' + error.message + ').')];
    }
    if (!d || typeof d !== 'object' || d.ok !== true) {
      return [el('p', { class: 'banner' }, 'The pool has not seen this worker name since it last started.')];
    }
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const iso = (ms) => new Date(num(ms)).toISOString();
    const tiles = el('div', { class: 'tiles' },
      tile('Rate', fmtHashrate(num(d.hashrate)), 'estimate from the shares of the last ten minutes'),
      tile('Connected', d.connected === true ? 'yes' : 'no', fmtNumber(num(d.connections), 0) + (num(d.connections) === 1 ? ' connection' : ' connections') + ' right now'),
      tile('Shares', fmtNumber(num(d.accepted), 0), fmtNumber(num(d.stale), 0) + ' stale · ' + fmtNumber(num(d.refused), 0) + ' refused'),
      tile('Blocks', fmtNumber(num(d.blocks), 0), 'found by this worker name'),
      tile('First seen', num(d.firstSeen) > 0 ? fmtAgo(iso(d.firstSeen)) : '—', num(d.firstSeen) > 0 ? fmtDate(iso(d.firstSeen)) : null),
      tile('Last share or login', num(d.lastSeen) > 0 ? fmtAgo(iso(d.lastSeen)) : '—', num(d.lastSeen) > 0 ? fmtDate(iso(d.lastSeen)) : null));
    return [
      tiles,
      el('p', { class: 'muted small' }, 'Counted by the pool since ' + (num(d.since) > 0 ? fmtDate(iso(d.since)) : 'it started') + ', when its program last started. A big enough computer sends few, large shares: about one an hour is usual, so the rate above moves a lot.'),
      el('p', { class: 'muted small' }, 'What these shares earned is not shown here: the pool holds no coins and knows no wallet. It is in your Continuum wallet, Flux tab, once the file sheark-shares.jsonl of your miner is imported there.'),
    ];
  }

  /** A miner of the Internet Money pool: what the project's pool tells for one address. */
  async function imoneyMinerResult(ext, typed) {
    // The name of the computer, if it was typed with the address, is not part of it.
    const address = imoneyAddress(typed).replace(/\.[a-z0-9_-]{0,64}$/, '');
    if (!IMONEY_ADDRESS.test(address)) {
      return [el('p', { class: 'banner bad' }, 'This is not a ' + ext.label + ' address: imn: followed by letters and digits, without the name of the computer.')];
    }
    const f = imoneyFigures(ext);
    let d;
    try {
      d = await getJSON(ext.miner + address);
    } catch (error) {
      return [el('p', { class: 'banner bad' }, /\b400\b/.test(error.message) ? 'The pool does not take this for a ' + ext.label + ' address: check it, character by character.'
        : 'The figures per miner of this pool are unavailable for now (' + error.message + ').')];
    }
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const symbol = ext.symbol;
    const payments = d && Array.isArray(d.payments) ? d.payments.filter((p) => p && typeof p === 'object') : [];
    if (!d || typeof d !== 'object' || !(num(d.hashrate) || payments.length || num(d.balance) || num(d.pending) || num(d.paid))) {
      return [el('p', { class: 'banner' }, 'No known activity for this address on this pool. Check the address and the pool chosen. A miner on the solo port is not shown here: its blocks pay its address directly.')];
    }
    const iso = (seconds) => new Date(num(seconds) * 1000).toISOString();
    const tiles = el('div', { class: 'tiles' },
      tile('Hashrate', fmtHashrate(num(d.hashrate)), 'estimate from the shares of the last minutes, all computers of this address, shared port'),
      tile('Balance due', fmtAmount(num(d.balance), symbol), f && f.payoutMin > 0 ? 'paid automatically from ' + fmtAmount(f.payoutMin, symbol) : null),
      tile('Being paid', fmtAmount(num(d.pending), symbol), 'sent, waiting for its confirmations'),
      tile('Total paid', fmtAmount(num(d.paid), symbol), 'received by this address'));
    const paymentRows = payments.map((p) => el('tr', {},
      el('td', { title: fmtDate(iso(p.time)) }, fmtDate(iso(p.time))),
      el('td', { class: 'r num' }, fmtAmount(num(p.amount), symbol)),
      el('td', {}, Number.isInteger(p.height) && p.height > 0 ? 'near block ' + fmtNumber(p.height, 0) : 'waiting for a block'),
      el('td', { class: 'num', title: typeof p.txid === 'string' ? p.txid : '' }, shorten(typeof p.txid === 'string' ? p.txid : '', 12, 10))));
    return [
      f && imoneyTest(f.network) ? el('p', { class: 'banner' }, 'Test network (' + f.network + '): these coins have no value.') : null,
      tiles,
      el('p', { class: 'muted small' }, 'The pool program of the ' + ext.label + ' project keeps no list of computers and no count of shares: only a hashrate per address. A computer that has just started shows a hashrate after a few minutes. What is paid and due is kept by the pool whatever happens.'),
      el('h2', {}, 'Payments'),
      table([{ label: 'Date' }, { label: 'Amount', right: true }, { label: 'On the chain' }, { label: 'Payment' }], paymentRows, 'No payment among the latest of the pool.'),
      el('p', { class: 'muted small' }, 'Taken from the latest payments of the pool: older ones are in "Total paid". The network fee is paid by the pool. No history chart for this pool.'),
    ].filter(Boolean);
  }

  async function extMinerResult(ext, address) {
    if (ext.kind === 'fizzy-pool') return fizzyMinerResult(ext, address);
    if (ext.kind === 'canary-pool') return canaryMinerResult(ext, address);
    if (ext.kind === 'nostra-pool') return nostraMinerResult(ext, address);
    if (ext.kind === 'covenant-pool') return covenantMinerResult(ext, address);
    if (ext.kind === 'imoney-pool') return imoneyMinerResult(ext, address);
    if (ext.kind === 'shear-pool') return shearMinerResult(ext, address);
    if (!/^[a-z0-9]{8,120}$/.test(address)) {
      return [el('p', { class: 'banner bad' }, 'This is not a ' + ext.label + ' address: lower-case letters and digits only, as given to the miner with --user.')];
    }
    let d;
    try {
      d = await getJSON(ext.miner + address);
    } catch (error) {
      return [el('p', { class: 'banner bad' }, 'The figures per miner of this pool are unavailable for now (' + error.message + ').')];
    }
    if (!d || typeof d !== 'object' || !d.known) {
      return [el('p', { class: 'banner' }, 'No known activity for this address on this pool. Check the address and the pool chosen.')];
    }
    const symbol = ext.symbol;
    const num = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? n : 0; };
    const coins = (units) => fmtAmount(num(units) / LTR_UNIT, symbol);
    const ago = (seconds) => (num(seconds) > 0 ? fmtAgo(new Date(num(seconds) * 1000).toISOString()) : '—');
    const date = (seconds) => (num(seconds) > 0 ? fmtDate(new Date(num(seconds) * 1000).toISOString()) : '—');
    const rates = d.hashrate || {};
    const earned = d.earned && typeof d.earned === 'object' ? d.earned : null;
    const paid = d.paid && typeof d.paid === 'object' ? d.paid : null;
    const since = num(d.sharesSince);
    const idle = num(d.lastShare) > 0 ? num(d.time) - num(d.lastShare) : null;
    const minPayout = Number(ext.minPayout) > 0 ? Number(ext.minPayout) : 0;
    const maturity = Number.isInteger(ext.maturityBlocks) && ext.maturityBlocks > 0 ? ext.maturityBlocks : 0;
    const blocks = Array.isArray(d.blocks) ? d.blocks : [];
    const payments = Array.isArray(d.payments) ? d.payments : [];

    const tiles = el('div', { class: 'tiles' },
      tile('Hashrate', fmtHashrate(rates.m10), 'estimate, last 10 min · 1 h: ' + fmtHashrate(rates.h1) + ' · 24 h: ' + fmtHashrate(rates.h24)),
      tile('Last share', idle === null ? 'none seen' : ago(d.lastShare),
        idle === null ? 'no share since ' + date(since) : idle < 300 ? 'this address is mining' : 'no share for more than 5 minutes'),
      tile('Shares accepted', fmtNumber(d.shares && d.shares.h24, 0), 'last 24 h · ' + fmtNumber(d.shares && d.shares.h1, 0) + ' in the last hour'),
      tile('Balance due', d.due === null || d.due === undefined ? '—' : coins(d.due),
        d.due === null || d.due === undefined ? (paid ? 'the node is not answering' : 'payments are not published yet')
          : 'spendable earnings not yet paid' + (minPayout ? ' · paid from ' + fmtAmount(minPayout, symbol) : '')),
      tile('Not yet spendable', earned ? coins(earned.immature) : '—', maturity ? 'blocks younger than ' + fmtNumber(maturity, 0) + ' blocks' : null),
      tile('Total paid', paid ? coins(paid.confirmed) : '—',
        paid ? (num(paid.pending) > 0 ? coins(paid.pending) + ' on its way · ' : '') + 'payments known up to ' + date(paid.asOf) : 'payments are not published yet'),
      tile('Total earned', earned ? coins(num(earned.payable) + num(earned.immature)) : '—',
        earned && num(earned.orphaned) > 0 ? coins(earned.orphaned) + ' lost in orphaned blocks' : 'your part of the blocks the pool found'),
      tile('Blocks shared in', fmtNumber(d.blockCount, 0), fmtNumber(blocks.filter((b) => b.found).length, 0) + ' of the last ' + fmtNumber(blocks.length, 0) + ' found by this address'));

    // Nothing is known before the service began to date the shares: those hours are left empty.
    const points = (Array.isArray(d.series) ? d.series : [])
      .filter((p) => num(p.t) + 3600 > since)
      .map((p) => ({ t: num(p.t) * 1000, v: num(p.v) }));
    const state = (name) => {
      const cls = { payable: 'ok', immature: 'warn', orphaned: 'bad', confirmed: 'ok', sent: 'warn', prepared: 'warn', abandoned: 'bad' }[name] || 'warn';
      const text = { payable: 'spendable', immature: 'maturing', unchecked: 'new', prepared: 'being sent' }[name] || String(name).slice(0, 20);
      return el('span', { class: 'pill ' + cls }, text);
    };
    const blockRows = blocks.map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.height, 0)),
      el('td', {}, state(b.state)),
      el('td', { class: 'r num' }, coins(b.units)),
      el('td', {}, b.found ? 'found by this address' : ''),
      el('td', { title: date(b.time) }, ago(b.time))));
    const paymentRows = payments.map((p) => el('tr', {},
      el('td', { title: date(p.time) }, date(p.time)),
      el('td', {}, state(p.state)),
      el('td', { class: 'r num' }, coins(p.units),
        num(p.fee) > 0 ? el('div', { class: 'sub' }, 'of which ' + coins(p.fee) + ' transaction fee') : null),
      el('td', { class: 'num', title: typeof p.txid === 'string' ? p.txid : '' }, shorten(typeof p.txid === 'string' ? p.txid : '', 12, 10))));

    return [
      tiles,
      el('div', { class: 'head spread' }, el('h2', {}, 'Hashrate of this address')),
      el('div', { class: 'panel' },
        chart({ aria: 'Chart of the hashrate of this address over 24 hours', range: 'day', wide: true,
          series: [{ label: 'Hashrate', cls: 's1', points, format: fmtHashrate, area: true, gaps: 'break' }] }),
        el('p', { class: 'muted small' }, 'One point per hour, estimated from the accepted shares of this address, all machines together. '
          + 'Shares are dated since ' + date(since) + '; nothing is known before.')),
      el('h2', {}, 'Blocks this address was paid in'),
      table([{ label: 'Height', right: true }, { label: 'State' }, { label: 'Your part', right: true }, { label: '' }, { label: 'Found' }], blockRows, 'No block yet.'),
      el('p', { class: 'muted small' }, 'A part becomes spendable' + (maturity ? ' ' + fmtNumber(maturity, 0) + ' blocks after the block' : ' once the block has matured')
        + '. The last ' + fmtNumber(blocks.length, 0) + ' of ' + fmtNumber(d.blockCount, 0) + ' are listed.'),
      el('h2', {}, 'Payments'),
      paid ? table([{ label: 'Date' }, { label: 'State' }, { label: 'Amount', right: true }, { label: 'Transaction' }], paymentRows, 'No payment yet.')
        : el('p', { class: 'banner' }, 'The payments of this pool are not published yet.'),
      paid ? el('p', { class: 'muted small' }, 'Payments are made by the operator, away from this server, ' + (typeof ext.payoutEvery === 'string' && /^[a-z0-9 ]{1,40}$/.test(ext.payoutEvery) ? ext.payoutEvery : 'regularly')
        + '. This list is the copy received on ' + date(paid.asOf) + '.') : null,
    ];
  }

  async function renderMiner() {
    // Coins being switched off stay listed here so miners can follow their last payouts.
    const coins = S.site.coins.filter((c) => c.state !== 'off');
    const options = coins.flatMap((coin) => coin.pools
      .filter((p) => S.pools.has(p.id))
      .map((p) => ({ id: p.id, label: coin.label + ' — ' + schemeLabel(p.scheme) + (coin.state === 'drain' ? ' (mining stopped, payments still running)' : '') })))
      .concat(extWithMiner().map((p) => ({ id: p.id, label: p.label + ' — ' + (p.kind === 'shear-pool' ? 'by worker name' : extModes(p, null)) })));
    if (!S.lookup.pool || !options.some((o) => o.id === S.lookup.pool)) {
      const remembered = store('xp-lookup-pool');
      S.lookup.pool = options.some((o) => o.id === remembered) ? remembered : (options[0] ? options[0].id : '');
    }
    const coinKeyOf = (poolId) => { const c = coinOfPool(poolId); return c ? c.coin : poolId; };
    // A Shear pool knows its miners by a worker name, never by an address.
    const byName = (poolId) => extWithMiner().some((p) => p.id === poolId && p.kind === 'shear-pool');
    const named = byName(S.lookup.pool);
    if (!S.lookup.address && named) {
      S.lookup.address = store('xp-lookup-address-' + S.lookup.pool) || kept('xp-shear-worker-' + S.lookup.pool, SHEAR_WORKER_OK);
    }
    if (!S.lookup.address) {
      S.lookup.address = store('xp-lookup-address-' + S.lookup.pool) || keptAddress(coinKeyOf(S.lookup.pool));
      if (!S.lookup.address && DEMO && DEMO.demoMiner) {
        const coin = coinOfPool(S.lookup.pool);
        S.lookup.address = (coin && DEMO.demoMiner[coin.coin]) || '';
      }
    }

    const select = el('select', { id: 'lookup-pool' },
      options.map((o) => el('option', { value: o.id, selected: o.id === S.lookup.pool }, o.label)));
    const input = el('input', { id: 'lookup-address', type: 'text', value: S.lookup.address, placeholder: named ? 'The name given to the miner with --worker' : 'Your wallet address',
      autocomplete: 'off', spellcheck: 'false', maxlength: '512' });
    select.addEventListener('change', () => { S.lookup.pool = select.value; S.lookup.address = ''; render(); });
    const form = el('form', { class: 'lookup' },
      el('label', {}, 'Pool', select),
      el('label', { class: 'grow' }, named ? 'Worker name' : 'Wallet address', input),
      el('button', { type: 'submit', class: 'btn' }, 'Show'));
    form.addEventListener('submit', (event) => {
      event.preventDefault();
      S.lookup.pool = select.value;
      S.lookup.address = input.value.trim();
      store('xp-lookup-pool', S.lookup.pool);
      store('xp-lookup-address-' + S.lookup.pool, S.lookup.address);
      if (S.lookup.address && !byName(S.lookup.pool)) keepAddress(coinKeyOf(S.lookup.pool), S.lookup.address);
      render();
    });

    const external = extWithMiner().find((p) => p.id === S.lookup.pool);
    const result = !(S.lookup.address && S.lookup.pool) ? []
      : external ? await extMinerResult(external, S.lookup.address) : await minerResult(S.lookup.pool, S.lookup.address);
    return [el('section', {},
      el('h1', {}, 'My miner'),
      el('p', { class: 'muted' }, named ? 'Enter the worker name your miner was started with (--worker). This pool is never given an address.'
        : 'Enter the wallet address your miner uses as its username.'),
      options.length ? form : el('p', { class: 'banner' }, 'No pool available.'),
      result)];
  }

  // ------------------------------------------------------------ calculator

  const HASH_UNITS = ['H/s', 'kH/s', 'MH/s', 'GH/s', 'TH/s', 'PH/s', 'EH/s'];

  /**
   * Hashes that a difficulty of 1 stands for, on average, per family of Miningcore coins:
   * 2^32 for the Bitcoin family and for the progpow family (Ravencoin), 1 for the Monero
   * family (its difficulty is the number of hashes itself) and for the Kaspa family and
   * Zecnero (the difficulty Miningcore publishes for them is 2^256 / target, the average
   * number of hashes per block). The blocks a miner finds per day are hashrate x 86400 / (difficulty x that
   * number). Other families are not offered.
   */
  const HASHES_PER_DIFFICULTY = { bitcoin: 4294967296, progpow: 4294967296, cryptonote: 1, kaspa: 1, zecnero: 1 };
  const familyOf = (poolId) => {
    const api = S.pools.get(poolId);
    if (!api || !api.coin) return undefined;
    // Spectre: Miningcore computes its published difficulty by another rule (SpectreJob),
    // which was not tried; no estimate is offered for it.
    if (api.coin.family === 'kaspa' && api.coin.symbol === 'SPR') return undefined;
    return api.coin.family;
  };

  function renderCalculator() {
    const options = visibleCoins().flatMap((coin) => coin.pools
      .filter((p) => (p.stratum || p.minedVia) && S.pools.has(p.id) && HASHES_PER_DIFFICULTY[familyOf(p.id)] !== undefined)
      .map((p) => ({ id: p.id, coin, label: coin.label + ' — ' + schemeLabel(p.scheme) })));
    if (!options.length) {
      return [el('section', {},
        el('h1', {}, 'Earnings calculator'),
        el('p', { class: 'banner' }, 'No open pool allows this calculation for now.'))];
    }
    const C = S.calc;
    if (!options.some((o) => o.id === C.pool)) { C.pool = options[0].id; C.reward = ''; C.unit = null; }
    const option = options.find((o) => o.id === C.pool);
    const api = S.pools.get(C.pool);
    const symbol = symbolOf(option.coin);
    const net = api.networkStats || {};
    const difficulty = Number(net.networkDifficulty) || 0;
    const perDifficulty = HASHES_PER_DIFFICULTY[familyOf(C.pool)];
    const netRate = Number(net.networkHashrate) || 0;
    const fee = Number(api.poolFeePercent) || 0;
    const known = Number(api.blockReward) || 0;
    if (C.reward === '' && known > 0) C.reward = String(known);
    if (C.unit === null) {
      // A starting unit in keeping with the network: one ten-millionth of its hashrate.
      C.unit = Math.min(HASH_UNITS.length - 1, Math.max(0, Math.floor(Math.log10(Math.max(1, netRate / 1e7)) / 3)));
    }

    const select = el('select', { id: 'calc-pool' }, options.map((o) => el('option', { value: o.id, selected: o.id === C.pool }, o.label)));
    const rate = el('input', { id: 'calc-rate', type: 'text', inputmode: 'decimal', value: C.rate, placeholder: 'for example 100', autocomplete: 'off', maxlength: '20' });
    const unit = el('select', { id: 'calc-unit' }, HASH_UNITS.map((u, i) => el('option', { value: String(i), selected: i === C.unit }, u)));
    const reward = el('input', { id: 'calc-reward', type: 'text', inputmode: 'decimal', value: C.reward, placeholder: 'current reward', autocomplete: 'off', maxlength: '20' });
    const out = el('div', { class: 'tiles' });
    const note = el('p', { class: 'muted small' });

    const update = () => {
      C.rate = rate.value; C.unit = Number(unit.value); C.reward = reward.value;
      const hashes = parseDecimal(C.rate) * Math.pow(1000, C.unit);
      const perBlock = parseDecimal(C.reward);
      const blocksPerDay = difficulty > 0 ? (hashes * 86400) / (difficulty * perDifficulty) : 0;
      const perDay = blocksPerDay * perBlock * (1 - fee / 100);
      const amount = (v) => (v > 0 ? fmtAmount(v, symbol) : '—');
      out.replaceChildren(
        tile('Per day, on average', amount(perDay), fmtNumber(fee, 2) + '% fee deducted'),
        tile('Per week', amount(perDay * 7)),
        tile('Per month (30 days)', amount(perDay * 30)),
        tile('Alone, one block on average every', blocksPerDay > 0 ? fmtDuration(1 / blocksPerDay) : '—', 'with this hashrate'));
      if (!(hashes > 0 && netRate > 0)) note.textContent = '';
      else if (hashes > netRate) note.textContent = 'This hashrate is above the current network hashrate: the estimate assumes an unchanged difficulty.';
      else note.textContent = 'This hashrate is ' + fmtPercent(hashes / netRate) + ' of the network.';
    };
    for (const input of [rate, unit, reward]) input.addEventListener('input', update);
    select.addEventListener('change', () => { C.pool = select.value; C.reward = ''; C.unit = null; render(); });
    const form = el('form', { class: 'lookup' },
      el('label', {}, 'Pool', select),
      el('label', { class: 'grow' }, 'Your hashrate', rate),
      el('label', {}, 'Unit', unit),
      el('label', {}, 'Block reward (' + (symbol || 'coin') + ')', reward));
    form.addEventListener('submit', (event) => event.preventDefault());
    update();

    return [el('section', {},
      el('h1', {}, 'Earnings calculator'),
      el('p', { class: 'muted' }, 'An estimate in coins, from the network difficulty and the block reward. No price is used.'),
      form,
      known > 0 ? null : el('p', { class: 'banner' }, 'The pool has no confirmed block for this coin yet: enter the current block reward.'),
      out,
      note,
      el('div', { class: 'panel' },
        el('p', {}, 'Calculation: your hashrate × 86,400 seconds ÷ ' + (perDifficulty === 1 ? 'difficulty' : '(difficulty × 2³²)') + ' gives the average number of blocks per day; it is multiplied by the reward, minus the pool fee.'),
        el('p', { class: 'muted' }, 'Difficulty used: ' + fmtCompact(difficulty) + ' (network hashrate: ' + fmtHashrate(netRate, api) + '). These values come from the node and change with the network.'),
        el('p', { class: 'muted' }, 'This is an average over a long time. Real earnings depend on the blocks found, so on luck.')))];
  }

  // ------------------------------------------------------------ the public API, described

  /** What the read-only routes of this address give, for a tracking site or a miner's own tool. */
  async function renderApi() {
    const origin = location.origin;
    const route = (path) => el('code', {}, 'GET ' + origin + path);
    const row = (name, meaning) => el('tr', {}, el('td', {}, el('code', {}, name)), el('td', {}, meaning));
    const fields = (rows) => el('div', { class: 'scroll' },
      el('table', { class: 'fields' },
        el('thead', {}, el('tr', {}, el('th', {}, 'Field'), el('th', {}, 'Meaning'))),
        el('tbody', {}, rows.map(([name, meaning]) => row(name, meaning)))));
    // The list itself, as the API gives it now; the page stands without it.
    let list = null;
    try { list = await getJSON('/api/v1/pools'); } catch (error) { list = null; }
    const coins = list && Array.isArray(list.coins) ? list.coins.filter((c) => c && typeof c.id === 'string' && /^[a-z0-9-]{1,30}$/.test(c.id)) : [];
    const first = coins.length ? coins[0].id : 'btc';
    const pools = visibleCoins().flatMap((c) => c.pools).filter((p) => S.pools.has(p.id));
    const poolId = pools.length ? pools[0].id : 'POOL_ID';
    const beside = extWithMiner();

    return [
      el('section', { class: 'hero' },
        el('h1', {}, 'Public API'),
        el('p', { class: 'lead' }, 'The figures of the pool as JSON, for pool-tracking sites and for your own tools. Read-only: there is nothing to write, change or start through it.')),
      el('section', {},
        el('h2', {}, 'Rules'),
        el('ul', { class: 'limits' },
          el('li', {}, 'No key, no account. Every route answers ', el('code', {}, 'GET'), ' only; anything else is refused.'),
          el('li', {}, 'Pages of other sites may read these routes from a browser (', el('code', {}, 'Access-Control-Allow-Origin: *'), ').'),
          el('li', {}, 'At most 10 requests per second from one address; beyond that the answer is ', el('code', {}, '429'), '.'),
          el('li', {}, 'The figures under ', el('code', {}, '/api/v1'), ' are renewed once a minute: asking more often brings the same answer.'),
          el('li', {}, 'Hashrates are hashes per second, amounts are in the coin, times are UTC (ISO 8601).'))),
      el('section', {},
        el('h2', {}, 'Every coin, one format'),
        el('p', {}, route('/api/v1/pools')),
        el('p', { class: 'muted' }, 'The list of the coins the pool serves, with the address of each one\'s document. A coin with two proof-of-work algorithms has one document per algorithm.'),
        coins.length ? el('p', {}, 'Now: ', coins.flatMap((c, i) => [i ? ', ' : '', el('a', { href: '/api/v1/pool/' + c.id }, c.id)])) : null,
        el('p', {}, route('/api/v1/pool/' + first)),
        el('p', { class: 'muted' }, 'One coin. Pool-wide figures only: nothing in it is about one miner. A field the pool cannot state exactly is left out rather than guessed.'),
        fields([
          ['spec', 'Format of the document: miningboard-pool-v1.'],
          ['updated_at', 'When these figures were read.'],
          ['coin, name, algorithm', 'Ticker, name and proof-of-work algorithm.'],
          ['pool.hashrate', 'Hashrate of the pool on this coin, all payout modes together.'],
          ['pool.miners', 'Miners connected (for Lataris: connections).'],
          ['pool.blocks_24h, pool.last_block_at', 'Blocks found in the last 24 hours; time of the latest one.'],
          ['pool.fee_percent', 'Pool fee, when it is the same in every mode.'],
          ['pool.payout_scheme, pool.min_payout', 'PPLNS, SOLO or both; minimum payout.'],
          ['network.hashrate, network.height, network.difficulty', 'The network of the coin, as the pool\'s node sees it.'],
          ['network.block_reward, network.block_time', 'Where known: reward of a block, seconds between blocks.'],
          ['stratum[]', 'Stratum addresses: url, tls, and the mode they belong to.'],
          ['connect[]', 'For a coin mined with its own protocol instead of Stratum: address, protocol, miner program.'],
          ['modes[]', 'Each payout mode on its own: hashrate, miners, fee, minimum payout, addresses, and miner_url.'],
          ['miner_url', 'Address of the figures of one miner; replace {address}, or {worker} where the pool knows a miner by its worker name.'],
        ])),
      el('section', {},
        el('h2', {}, 'One miner'),
        el('p', { class: 'muted' }, 'The address you mine with is your login, here too: these routes give what the "My miner" page shows.'),
        el('p', {}, route('/api/pools/' + poolId + '/miners/ADDRESS')),
        el('p', { class: 'muted' }, 'Hashrate, workers, balance and totals. Add ', el('code', {}, '/payments'), ', ', el('code', {}, '/performance'), ', ', el('code', {}, '/balancechanges'), ' or ', el('code', {}, '/earnings/daily'), ' for the lists. The pool id is the ', el('code', {}, 'id'), ' of a mode in the coin\'s document.'),
        beside.map((p) => el('p', {}, route(p.miner + (p.kind === 'shear-pool' ? 'WORKER_NAME' : 'ADDRESS')), ' ',
          el('span', { class: 'muted' }, p.label + (p.kind === 'shear-pool' ? ' (a worker name: this pool is never given an address)' : ''))))),
      el('section', {},
        el('h2', {}, 'Blocks and payments of a pool'),
        el('p', {}, route('/api/pools/' + poolId + '/blocks?page=0&pageSize=20')),
        el('p', {}, route('/api/pools/' + poolId + '/payments?page=0&pageSize=20')),
        el('p', {}, route('/api/pools/' + poolId + '/performance')),
        el('p', { class: 'muted' }, 'These three, and the routes of one miner, are those of the pool software itself (Miningcore); ', el('code', {}, '/api/pools'), ' lists every pool in its own format.')),
    ];
  }

  // ------------------------------------------------------------ links of a coin
  //
  // Under the title of a coin's page: the project's website, a block explorer and its source
  // code, as the operator typed them in the administration (site.json, "links", by coin).

  function coinLinks(key) {
    const set = S.site && S.site.links && typeof S.site.links === 'object' ? S.site.links[key] : null;
    if (!set || typeof set !== 'object') return null;
    const fine = (url) => typeof url === 'string' && url.length <= 200 && /^https:\/\/[A-Za-z0-9.-]+\.[A-Za-z0-9-]+(\/[^\s"<>\\^`{|}]*)?$/.test(url);
    const items = [
      ['Website', set.website],
      ['Explorer', set.explorer],
      [fine(set.source) && /^https:\/\/github\.com\//.test(set.source) ? 'GitHub' : 'Source code', set.source],
    ].filter(([, url]) => fine(url));
    if (!items.length) return null;
    return el('p', { class: 'links' }, items.map(([label, url]) => el('a', { href: url, rel: 'noopener noreferrer', target: '_blank' }, label)));
  }

  // ------------------------------------------------------------ news ticker
  //
  // A band under the header. On every page: the pools that are offline, the payments that
  // are suspended and the operator's message (site.json, "notice"). On the home page, the
  // latest block of each coin as well. Nothing to say: no band. It only moves when its text
  // is wider than its box, stops under the pointer or the keyboard focus, and is laid out
  // on several lines, still, for a visitor who asked their system for less motion.

  const NEWS_BLOCKS = 6;
  const NEWS_SPEED = 70;                          // pixels per second, about
  const NEWS_DURATIONS = [15, 20, 30, 40, 60, 80, 120];   // seconds; the classes of style.css
  const lessMotion = window.matchMedia ? window.matchMedia('(prefers-reduced-motion: reduce)') : null;
  let newsDrawn = '';

  /** What the ticker says now: [{ key, cls, text }] and, for a block, href, height and created. */
  function newsItems(home) {
    const items = [];
    const site = S.seen || S.site;
    if (!site || !Array.isArray(site.coins)) return items;
    const open = (coin) => coin.pools.filter((p) => p.stratum || p.minedVia);
    const mined = site.coins.filter((c) => c.state === 'on' && open(c).length);
    if (S.apiDown) {
      // Miningcore's API does not answer: every pool it serves is counted offline.
      if (mined.length) items.push({ key: 'core', cls: 'bad', text: (mined.length === 1 ? 'Pool offline: ' : 'Pools offline: ') + mined.map((c) => c.label).join(', ') });
    } else if (S.site) {
      for (const coin of mined) {
        const apis = open(coin).map((p) => S.pools.get(p.id)).filter(Boolean);
        if (!apis.length) items.push({ key: 'off-' + coin.coin, cls: 'bad', text: coin.label + ' pool offline' });
        else if (apis.some((a) => a.networkStats && Number.isInteger(a.networkStats.connectedPeers) && a.networkStats.connectedPeers === 0)) {
          items.push({ key: 'peers-' + coin.coin, cls: 'bad', text: coin.label + ': the node of the pool has no peer' });
        }
      }
    }
    const figures = S.site ? S.ext.map((ext) => ({ ext, f: extFigures(ext) })) : [];
    for (const { ext, f } of figures) {
      if (f) continue;
      if (extSyncing(ext)) items.push({ key: 'sync-' + ext.id, cls: 'warn', text: ext.label + ' pool: syncing its chain, no work for miners yet' });
      else items.push({ key: 'off-' + ext.id, cls: 'bad', text: ext.label + ' pool offline' });
    }
    if (site.payoutsPaused === true && mined.length) {
      items.push({ key: 'paused', cls: 'warn', text: 'Payouts paused: ' + mined.map((c) => c.label).join(', ') + '. Balances keep being counted.' });
    }
    for (const { ext, f } of figures) if (f && f.payouts === false) items.push({ key: 'paused-' + ext.id, cls: 'warn', text: ext.label + ': payouts paused. Balances keep being counted.' });
    const notice = site.notice;
    if (notice && typeof notice === 'object' && typeof notice.text === 'string' && notice.text.trim() && notice.text.length <= 200
      && (notice.until === null || notice.until === undefined || (Number.isFinite(notice.until) && notice.until * 1000 > Date.now()))) {
      items.push({ key: 'notice', cls: notice.level === 'warn' ? 'warn' : 'note', text: notice.text.trim() });
    }
    if (home && S.site && !S.apiDown) {
      for (const b of S.lastBlocks) items.push({ key: 'block-' + b.key, cls: '', text: b.symbol + ' block ', href: '#' + b.key, height: b.height, created: b.created });
    }
    return items;
  }

  function newsList(items, again) {
    return el('ul', again ? { class: 'again', 'aria-hidden': 'true' } : {}, items.map((item) => {
      const words = item.href
        ? el('a', { href: item.href, tabindex: again ? '-1' : null }, item.text, el('span', { class: 'num' }, fmtNumber(item.height, 0)), ' found ',
          el('span', { 'data-ago': item.created }, fmtAgo(item.created)))
        : item.text;
      return el('li', { class: item.cls || null }, el('span', { class: 'dot', 'aria-hidden': 'true' }), words);
    }));
  }

  function drawNews(home, force) {
    const items = newsItems(home);
    if (!items.length) {
      news.hidden = true;
      news.replaceChildren();
      newsDrawn = '';
      return;
    }
    const drawn = JSON.stringify(items.map((i) => [i.key, i.cls, i.text, i.href || '', i.height || 0, i.created || '']));
    if (drawn === newsDrawn && !force) {
      // Same news: only the ages move on, without starting the band again.
      for (const node of news.querySelectorAll('[data-ago]')) node.textContent = fmtAgo(node.getAttribute('data-ago'));
      return;
    }
    newsDrawn = drawn;
    const first = newsList(items, false);
    const belt = el('div', { class: 'belt' }, first);
    const box = el('div', { class: 'view' }, belt);
    news.className = 'ticker' + (items.some((i) => i.cls === 'bad') ? ' alert' : '');
    news.replaceChildren(el('div', { class: 'tag' }, 'News'), box);
    news.hidden = false;
    const width = first.scrollWidth;
    if (width <= box.clientWidth) return;                    // everything fits: nothing moves
    if (lessMotion && lessMotion.matches) { news.classList.add('still'); return; }
    belt.append(newsList(items, true));
    const wanted = width / NEWS_SPEED;
    const seconds = NEWS_DURATIONS.reduce((best, d) => (Math.abs(d - wanted) < Math.abs(best - wanted) ? d : best));
    news.classList.add('run', 'd' + seconds);
  }

  // ------------------------------------------------------------ routing and refresh

  let renderSeq = 0;

  async function render() {
    const seq = ++renderSeq;
    // The addresses of the French version still open the same pages.
    const asked = decodeURIComponent(location.hash.replace(/^#/, ''));
    const route = { mineur: 'miner', calculateur: 'calculator' }[asked] || asked;
    let nodes;
    try {
      if (!S.site) await loadCore();
      if (route === '') nodes = await renderHome();
      else if (route === 'miner') nodes = await renderMiner();
      else if (route === 'calculator') nodes = renderCalculator();
      else if (route === 'api') nodes = await renderApi();
      else if (extByKey(route)) nodes = renderExternal(extByKey(route));
      else nodes = await renderCoin(coinByKey(route));
      S.error = '';
    } catch (error) {
      S.error = error.message || String(error);
      nodes = S.site ? null : [el('section', {},
        el('h1', {}, 'Pool temporarily unavailable'),
        el('p', {}, 'The statistics are not answering. The page retries by itself.'))];
    }
    if (seq !== renderSeq) return;            // a newer render started meanwhile
    if (nodes) view.replaceChildren(...nodes.flat().filter(Boolean));

    for (const link of document.querySelectorAll('[data-nav]')) {
      const section = route === 'miner' || route === 'calculator' || route === 'api' ? route : 'home';
      const current = link.dataset.nav === section;
      if (current) link.setAttribute('aria-current', 'page'); else link.removeAttribute('aria-current');
    }
    drawNews(route === '', false);
    const notes = [];
    if (DEMO) notes.push('Demonstration: data recorded on the test lab. Test coins, without value.');
    const problem = S.coreError || S.error;
    if (problem) notes.push('Update failed (' + problem + '). Showing the last data received.');
    banner.hidden = notes.length === 0;
    banner.className = 'banner' + (problem ? ' bad' : '');
    banner.textContent = notes.join(' ');
    // Footer of every page: the operator's e-mail address, when site.json gives one.
    const email = (S.seen || S.site || {}).contactEmail;
    if (typeof email === 'string' && /^[A-Za-z0-9._%+-]{1,64}@[A-Za-z0-9.-]{1,189}\.[A-Za-z0-9-]{1,63}$/.test(email)) {
      if (contact.dataset.email !== email) {
        contact.dataset.email = email;
        contact.replaceChildren('Contact: ', el('a', { href: 'mailto:' + email }, email));
      }
      contact.hidden = false;
    } else {
      contact.hidden = true;
      contact.replaceChildren();
      delete contact.dataset.email;
    }
    updated.textContent = S.loadedAt ? 'Data from ' + new Date(S.loadedAt).toLocaleTimeString('en-US', { hour12: false }) + ' · refreshes every ' + REFRESH_MS / 1000 + ' s' : '';
  }

  async function refresh() {
    // Do not redraw under someone typing an address or a hashrate.
    const active = document.activeElement;
    if (active && view.contains(active) && ['INPUT', 'SELECT'].includes(active.tagName)) return;
    try {
      await loadCore();
      S.coreError = '';
    } catch (error) {
      S.coreError = error.message || String(error);
    }
    render();
  }

  // The band is measured against its box: measured again when the window changes, and when
  // the visitor turns the reduction of motion on or off.
  let newsTimer = 0;
  const redrawNews = () => drawNews(location.hash.replace(/^#/, '') === '', true);
  window.addEventListener('resize', () => { clearTimeout(newsTimer); newsTimer = setTimeout(redrawNews, 200); });
  if (lessMotion && lessMotion.addEventListener) lessMotion.addEventListener('change', redrawNews);
  window.addEventListener('hashchange', () => { window.scrollTo(0, 0); render(); });
  render();
  if (!DEMO) setInterval(refresh, REFRESH_MS);
})();
