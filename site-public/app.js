/* XtraPool public site.
 *
 * Reads two things, both served from the same origin:
 *   site.json   written by the administration service: pool name, which coins are
 *               listed, and how each pool is mined right now;
 *   /api/...    Miningcore's public, read-only API.
 *
 * No dependency, no external request. Every value coming from the API is put in
 * the page with textContent, never as HTML.
 */
(() => {
  'use strict';

  const DEMO = window.XTRAPOOL_DEMO || null;   // only defined in the demonstration build
  const REFRESH_MS = 30000;
  const PAGE_SIZE = 15;

  const view = document.getElementById('view');
  const banner = document.getElementById('banner');
  const updated = document.getElementById('updated');

  /** site.json, pools by id, and the user's choices on the current page. */
  const S = {
    site: null, pools: new Map(), mode: {}, lookup: { pool: '', address: '' },
    range: { pool: 'day', miner: 'day' },                 // period shown by the charts
    calc: { pool: '', rate: '', unit: null, reward: '' }, // what was typed in the calculator
    loadedAt: 0, error: '', coreError: '',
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
      if (!(key in DEMO)) throw new Error('adresse inconnue dans les données de démonstration');
      return JSON.parse(JSON.stringify(DEMO[key]));
    }
    const response = await fetch(path, { headers: { Accept: 'application/json' }, cache: 'no-store' });
    if (response.status === 404) throw new Error('introuvable');
    if (!response.ok) throw new Error('erreur ' + response.status);
    return response.json();
  }

  const nf = (digits) => new Intl.NumberFormat('fr-FR', { maximumFractionDigits: digits });

  function fmtNumber(value, digits = 2) {
    const n = Number(value);
    if (!Number.isFinite(n)) return '—';
    if (n !== 0 && Math.abs(n) < 0.001) return n.toExponential(2).replace('.', ',');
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
    return (n < 0.01 ? n.toExponential(2).replace('.', ',') : nf(2).format(n)) + ' ' + units[i] + unit;
  }

  function fmtAmount(value, symbol) {
    const n = Number(value);
    if (!Number.isFinite(n)) return '—';
    return nf(8).format(n) + (symbol ? ' ' + symbol : '');
  }

  function fmtDate(iso) {
    const date = new Date(iso);
    if (!iso || Number.isNaN(date.getTime())) return '—';
    return date.toLocaleString('fr-FR', { day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit' });
  }

  function fmtAgo(iso) {
    const date = new Date(iso);
    if (!iso || Number.isNaN(date.getTime())) return '—';
    const seconds = Math.max(0, (Date.now() - date.getTime()) / 1000);
    if (seconds < 90) return 'il y a ' + Math.round(seconds) + ' s';
    if (seconds < 5400) return 'il y a ' + Math.round(seconds / 60) + ' min';
    if (seconds < 172800) return 'il y a ' + Math.round(seconds / 3600) + ' h';
    return 'il y a ' + Math.round(seconds / 86400) + ' j';
  }

  function fmtPercent(ratio) {
    const n = Number(ratio) * 100;
    if (!Number.isFinite(n)) return '—';
    if (n >= 10) return nf(0).format(n) + ' %';
    return new Intl.NumberFormat('fr-FR', { maximumSignificantDigits: 2 }).format(n) + ' %';
  }

  /** 146 500 000 000 000 -> « 146,5 T » : difficulties and best shares. */
  function fmtCompact(value) {
    let n = Number(value);
    if (!Number.isFinite(n)) return '—';
    if (n !== 0 && Math.abs(n) < 0.01) return n.toExponential(2).replace('.', ',');
    const units = ['', ' k', ' M', ' G', ' T', ' P', ' E'];
    let i = 0;
    while (Math.abs(n) >= 1000 && i < units.length - 1) { n /= 1000; i += 1; }
    return nf(2).format(n) + units[i];
  }

  function fmtDuration(days) {
    if (!Number.isFinite(days) || days <= 0) return '—';
    if (days >= 730) return nf(0).format(days / 365) + ' ans';
    if (days >= 2) return nf(0).format(days) + ' jours';
    if (days * 24 >= 2) return nf(0).format(days * 24) + ' heures';
    const minutes = Math.round(days * 1440);
    if (minutes < 1) return 'moins d\'une minute';
    return minutes + (minutes > 1 ? ' minutes' : ' minute');
  }

  /** « 12,5 » or « 12.5 » typed in a form. */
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

  function copyButton(text) {
    const button = el('button', { type: 'button', class: 'btn ghost small' }, 'Copier');
    button.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(text);
        button.textContent = 'Copié';
      } catch (_) {
        button.textContent = 'Copie impossible';
      }
      setTimeout(() => { button.textContent = 'Copier'; }, 1800);
    });
    return button;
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
  const stratumHost = () => S.site.stratumHost || location.hostname || 'adresse-de-la-pool';

  async function loadCore() {
    const [site, pools] = await Promise.all([getJSON('site.json'), getJSON('/api/pools')]);
    S.site = site;
    S.pools = new Map((pools.pools || []).map((p) => [p.id, p]));
    S.loadedAt = Date.now();
    document.title = site.poolName;
    document.getElementById('brand').textContent = site.poolName;
  }

  // ------------------------------------------------------------ shared pieces

  function statusPill(block) {
    if (block.status === 'confirmed') return el('span', { class: 'pill ok' }, 'confirmé');
    if (block.status === 'orphaned') return el('span', { class: 'pill bad' }, 'orphelin');
    const progress = Math.round(Number(block.confirmationProgress || 0) * 100);
    return el('span', { class: 'pill warn' }, 'en attente ' + progress + ' %');
  }

  function table(headers, rows, emptyText) {
    if (!rows.length) return el('div', { class: 'scroll' }, el('div', { class: 'empty' }, emptyText));
    return el('div', { class: 'scroll' },
      el('table', {},
        el('thead', {}, el('tr', {}, headers.map((h) => el('th', { class: h.right ? 'r' : null }, h.label)))),
        el('tbody', {}, rows)));
  }

  function blocksTable(blocks, symbolFor, withPool) {
    const headers = [{ label: 'Hauteur', right: true }, { label: 'État' }]
      .concat(withPool ? [{ label: 'Pool' }] : [])
      .concat([{ label: 'Trouvé par' }, { label: 'Effort', right: true }, { label: 'Récompense', right: true }, { label: 'Date' }]);
    const rows = blocks.map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.blockHeight, 0)),
      el('td', {}, statusPill(b)),
      withPool ? el('td', {}, b.poolId) : null,
      el('td', { class: 'num', title: b.miner || '' }, shorten(b.miner)),
      el('td', { class: 'r num' }, Number(b.effort) > 0 ? fmtPercent(b.effort) : '—'),
      el('td', { class: 'r num' }, Number(b.reward) > 0 ? fmtAmount(b.reward, symbolFor(b)) : '—'),
      el('td', { title: fmtDate(b.created) }, fmtAgo(b.created))));
    return table(headers, rows, 'Aucun bloc trouvé pour le moment.');
  }

  function paymentsTable(payments, symbol, withAddress) {
    const headers = [{ label: 'Date' }]
      .concat(withAddress ? [{ label: 'Adresse' }] : [])
      .concat([{ label: 'Montant', right: true }, { label: 'Transaction' }]);
    const rows = payments.map((p) => el('tr', {},
      el('td', { title: fmtDate(p.created) }, fmtDate(p.created)),
      withAddress ? el('td', { class: 'num', title: p.address || '' }, shorten(p.address)) : null,
      el('td', { class: 'r num' }, fmtAmount(p.amount, symbol)),
      el('td', {}, extLink(p.transactionInfoLink, shorten(p.transactionConfirmationData)))));
    return table(headers, rows, 'Aucun paiement pour le moment.');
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
    hour: { label: '1 heure', span: 3600e3, step: 180e3, from: 'il y a 1 h', mid: 'il y a 30 min', note: 'Un point toutes les 3 minutes.',
      stop: 'Une machine arrêtée se voit : sa courbe tombe à zéro.' },
    day: { label: '24 heures', span: 86400e3, step: 3600e3, from: 'il y a 24 h', mid: 'il y a 12 h', note: 'Un point par heure. Chaque point est la moyenne de l\'heure.',
      stop: 'Un arrêt se voit s\'il couvre une heure entière : la courbe tombe à zéro.' },
    month: { label: '30 jours', span: 30 * 86400e3, step: 86400e3, from: 'il y a 30 j', mid: 'il y a 15 j', note: 'Un point par jour. Chaque point est la moyenne de la journée.',
      stop: 'Un arrêt se voit s\'il couvre une journée entière : la courbe tombe à zéro.' },
  };

  function savedRange(key, allowed) {
    const value = store('xp-range-' + key);
    return allowed.includes(value) ? value : 'day';
  }

  function rangeTabs(keys, current, onPick) {
    return el('div', { class: 'tabs', role: 'group', 'aria-label': 'Période affichée' },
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
      return el('div', { class: 'empty' }, 'Pas encore de mesure sur cette période.');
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
        el('span', {}, range.from), el('span', {}, range.mid), el('span', {}, 'maintenant')),
      legend);
  }

  const samplesOf = (list, field) => list.map((s) => ({ t: Date.parse(s.created), v: Number(s[field]) }));

  S.range.pool = savedRange('pool', ['day', 'month']);
  S.range.miner = savedRange('miner', ['hour', 'day', 'month']);

  // ------------------------------------------------------------ home

  async function renderHome() {
    const coins = visibleCoins();
    const cards = coins.map((coin) => {
      const symbol = symbolOf(coin);
      const first = S.pools.get(coin.pools[0].id);
      const viaCoin = coin.pools.map((p) => p.minedVia && coinOfPool(p.minedVia)).find(Boolean);
      const modes = coin.pools.map((p) => {
        const api = S.pools.get(p.id);
        const stats = (api && api.poolStats) || {};
        const minable = p.stratum || p.minedVia;
        return el('div', { class: 'mode' },
          el('strong', {}, schemeLabel(p.scheme)),
          el('span', { class: 'num' }, minable ? fmtHashrate(stats.poolHashrate, api) : 'fermé'),
          el('span', { class: 'right muted' }, api ? fmtNumber(api.poolFeePercent, 2) + ' % de frais' : ''),
          el('span', { class: 'sub' },
            api ? fmtNumber(stats.connectedMiners, 0) + ' mineur(s) · ' + fmtNumber(api.totalBlocks, 0) + ' bloc(s) trouvé(s)' : 'statistiques indisponibles'));
      });
      return el('article', { class: 'card' },
        el('h2', {}, el('span', { class: 'dot ' + coin.coin }), coin.label,
          symbol ? el('span', { class: 'chip' }, symbol) : null),
        el('div', { class: 'head' },
          first && first.coin ? el('span', { class: 'chip' }, first.coin.algorithm) : null,
          viaCoin ? el('span', { class: 'chip' }, 'minée avec ' + viaCoin.label) : null,
          first && first.networkStats ? el('span', { class: 'chip' }, 'bloc ' + fmtNumber(first.networkStats.blockHeight, 0)) : null),
        el('div', { class: 'modes' }, modes),
        el('a', { class: 'btn', href: '#' + coin.coin }, 'Miner ' + coin.label));
    });

    const lists = await Promise.all(coins.flatMap((coin) => coin.pools.map((p) =>
      getJSON('/api/pools/' + encodeURIComponent(p.id) + '/blocks?page=0&pageSize=' + PAGE_SIZE).catch(() => []))));
    const recent = lists.flat().sort((a, b) => new Date(b.created) - new Date(a.created)).slice(0, 10);
    const symbolFor = (block) => { const coin = coinOfPool(block.poolId); return coin ? symbolOf(coin) : ''; };

    return [
      el('section', {},
        el('h1', {}, coins.length + (coins.length > 1 ? ' monnaies à miner' : ' monnaie à miner')),
        el('p', { class: 'muted' }, 'Choisissez une monnaie pour voir ses statistiques et l\'adresse de connexion. Aucun compte à créer : votre adresse de portefeuille sert d\'identifiant.'),
        coins.length ? el('div', { class: 'cards' }, cards)
          : el('p', { class: 'banner' }, 'Aucune monnaie n\'est ouverte au minage pour le moment.')),
      el('section', {},
        el('h2', {}, 'Derniers blocs trouvés'),
        blocksTable(recent, symbolFor, true)),
    ];
  }

  // ------------------------------------------------------------ coin page

  function connectBox(coin, pool, api) {
    const symbol = symbolOf(coin);
    const user = el('code', {}, 'VOTRE_ADRESSE_' + (symbol || 'PORTEFEUILLE') + '.nom_du_rig');

    if (pool.minedVia) {
      const parent = sitePool(pool.minedVia);
      const parentCoin = coinOfPool(pool.minedVia);
      return el('div', { class: 'connect' },
        el('h2', {}, 'Se connecter'),
        el('p', {}, coin.label + ' se mine en même temps que ' + parentCoin.label + ' : une seule connexion, deux récompenses.'),
        el('p', {}, 'Connectez votre mineur à la pool ' + parentCoin.label + ' ' + schemeLabel(parent.scheme)
          + ' et indiquez votre adresse ' + coin.label + ' dans le mot de passe : ',
          el('code', {}, (parent.mergedParam || 'doge') + '=VOTRE_ADRESSE_' + symbol), '.'),
        el('div', {}, el('a', { class: 'btn ghost', href: '#' + parentCoin.coin }, 'Voir la connexion ' + parentCoin.label)));
    }
    if (!pool.stratum) {
      return el('div', { class: 'connect' },
        el('h2', {}, 'Se connecter'),
        el('p', {}, 'Le minage de cette pool est fermé pour le moment.'));
    }

    const rows = [];
    const apiPorts = (api && api.ports) || {};
    for (const port of pool.ports) {
      const info = apiPorts[String(port)] || {};
      const url = (info.tls ? 'stratum+ssl://' : 'stratum+tcp://') + stratumHost() + ':' + port;
      rows.push(el('dt', {}, 'Adresse'), el('dd', {}, el('code', {}, url), copyButton(url),
        info.difficulty !== undefined ? el('span', { class: 'muted' }, 'difficulté de départ ' + fmtNumber(info.difficulty, 6)) : null));
    }
    rows.push(el('dt', {}, 'Utilisateur'), el('dd', {}, user));
    const aux = pool.mergedWith ? coinOfPool(pool.mergedWith) : null;
    if (aux) {
      rows.push(el('dt', {}, 'Mot de passe'),
        el('dd', {}, el('code', {}, pool.mergedParam + '=VOTRE_ADRESSE_' + symbolOf(aux)),
          el('span', { class: 'muted' }, 'votre adresse ' + aux.label + ', minée en même temps')));
    } else {
      rows.push(el('dt', {}, 'Mot de passe'), el('dd', {}, el('code', {}, 'x')));
    }

    let note;
    if (pool.directSolo) {
      note = 'Solo direct : si vous trouvez un bloc, il paie directement votre adresse. La pool ne détient jamais votre récompense.';
    } else if (pool.scheme === 'SOLO') {
      note = 'Solo : si vous trouvez un bloc, toute la récompense est pour vous, moins les frais. Elle est versée après maturité du bloc.';
    } else if (pool.scheme === 'PPLNS') {
      note = 'PPLNS : chaque bloc trouvé par la pool est réparti entre les mineurs selon leurs dernières parts. Les soldes sont versés après maturité, au-delà du paiement minimum.';
    }
    return el('div', { class: 'connect' },
      el('h2', {}, 'Se connecter'),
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
        el('div', { class: 'head spread' }, el('h2', {}, 'Hashrate de la pool'), rangeTabs(['day', 'month'], key, pick)),
        el('div', { class: 'panel' },
          chart({ aria: 'Courbe du hashrate de la pool', range: key, wide: true,
            series: [{ label: 'Hashrate de la pool', cls: 's1', points: samplesOf(stats, 'poolHashrate'), format: fmtHashrate, area: true }] }),
          el('p', { class: 'muted small' }, RANGES[key].note))),
      el('section', {},
        el('div', { class: 'charts' },
          el('div', { class: 'panel' },
            el('h2', {}, 'Mineurs connectés'),
            chart({ aria: 'Courbe du nombre de mineurs connectés', range: key,
              series: [{ label: 'Mineurs connectés', cls: 's2', points: samplesOf(stats, 'connectedMiners'), format: (v) => fmtNumber(v, 1), whole: true }] })),
          el('div', { class: 'panel' },
            el('h2', {}, 'Réseau ' + coin.label),
            chart({ aria: 'Courbes du hashrate et de la difficulté du réseau', range: key,
              series: [
                { label: 'Hashrate du réseau (échelle de gauche)', cls: 's1', points: samplesOf(stats, 'networkHashrate'), format: fmtHashrate, gaps: 'break' },
                { label: 'Difficulté (échelle de droite)', cls: 's3', points: samplesOf(stats, 'networkDifficulty'), format: fmtCompact, gaps: 'break', axis: 'right' },
              ] })))),
    ];
  }

  async function renderCoin(coin) {
    if (!coin || coin.state !== 'on') {
      return [el('section', {},
        el('h1', {}, 'Monnaie indisponible'),
        el('p', {}, 'Cette monnaie n\'est pas ouverte au minage. Si vous y avez miné, vos paiements restent consultables dans « Mon mineur ».'),
        el('div', {}, el('a', { class: 'btn', href: '#' }, 'Voir les monnaies')))];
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

    const tabs = coin.pools.length > 1 ? el('div', { class: 'tabs', role: 'tablist', 'aria-label': 'Mode de rémunération' },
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
      tile('Hashrate de la pool', fmtHashrate(poolRate, api), netRate > 0 ? fmtPercent(poolRate / netRate) + ' du réseau' : null),
      tile('Mineurs connectés', fmtNumber(stats.connectedMiners, 0), fmtNumber(stats.sharesPerSecond, 3) + ' part(s) par seconde'),
      tile('Effort du tour en cours', effort === null ? '—' : fmtPercent(effort), '100 % = un bloc attendu en moyenne'),
      tile('Dernier bloc trouvé', api.lastPoolBlockTime ? fmtAgo(api.lastPoolBlockTime) : 'aucun', api.lastPoolBlockTime ? fmtDate(api.lastPoolBlockTime) : null),
      tile('Hashrate du réseau', fmtHashrate(netRate, api), 'difficulté ' + fmtCompact(net.networkDifficulty)),
      tile('Hauteur de bloc', fmtNumber(net.blockHeight, 0), net.lastNetworkBlockTime ? 'dernier bloc du réseau ' + fmtAgo(net.lastNetworkBlockTime) : null),
      tile('Récompense d\'un bloc', reward > 0 ? fmtAmount(reward, symbol) : '—', reward > 0 ? 'dernier bloc confirmé de la pool' : 'connue après un premier bloc confirmé'),
      tile('Blocs trouvés', fmtNumber(api.totalBlocks, 0),
        fmtNumber(api.totalConfirmedBlocks, 0) + ' confirmé(s), ' + fmtNumber(api.totalPendingBlocks, 0) + ' en attente'
        + (pool.directSolo ? '' : ' · ' + fmtAmount(api.totalPaid, symbol) + ' payés')))
      : el('p', { class: 'banner bad' }, 'Les statistiques de cette pool sont indisponibles pour le moment.');
    const charts = api ? await poolCharts(coin, pool) : [];

    return [
      el('section', {},
        el('div', { class: 'head' },
          el('span', { class: 'dot ' + coin.coin }),
          el('h1', {}, coin.label),
          symbol ? el('span', { class: 'chip' }, symbol) : null,
          api && api.coin ? el('span', { class: 'chip' }, api.coin.algorithm) : null,
          api ? el('span', { class: 'chip' }, 'frais ' + fmtNumber(api.poolFeePercent, 2) + ' %') : null,
          api ? el('span', { class: 'chip' }, pool.directSolo ? 'payé dans le bloc' : 'paiement minimum ' + fmtAmount(pay.minimumPayment, symbol)) : null),
        tabs,
        tiles),
      charts,
      el('section', {}, connectBox(coin, pool, api)),
      el('section', {}, el('h2', {}, 'Derniers blocs'), blocksTable(blocks, () => symbol, false),
        el('p', { class: 'muted small' }, 'L\'effort compare le travail fourni au travail attendu en moyenne pour un bloc : moins de 100 % est un tour chanceux.')),
      pool.directSolo ? null
        : el('section', {}, el('h2', {}, 'Derniers paiements'), paymentsTable(payments, symbol, true)),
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
      return [el('p', { class: 'banner bad' }, 'Aucune donnée pour cette adresse sur cette pool (' + error.message + '). Vérifiez l\'adresse et la pool choisie.')];
    }
    // The API answers with zeros for an address it has never seen.
    const known = stats.performance || Number(stats.totalPaid) || Number(stats.pendingBalance) || Number(stats.pendingShares)
      || stats.totalConfirmedBlocks || stats.totalPendingBlocks;
    if (!known) {
      return [el('p', { class: 'banner' }, 'Aucune activité connue pour cette adresse sur cette pool. Vérifiez l\'adresse et la pool choisie.')];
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
      el('td', {}, name || '(sans nom)'),
      el('td', { class: 'r num' }, fmtHashrate(w.hashrate, api)),
      el('td', { class: 'r num' }, fmtNumber(w.sharesPerSecond, 3)),
      el('td', { class: 'r num' }, Number(w.bestShare) > 0 ? fmtCompact(w.bestShare) : '—')));

    // One line per machine while that stays readable, their sum beyond.
    const samples = Array.isArray(perf) ? perf : [];
    const names = [...new Set(samples.flatMap((s) => Object.keys(s.workers || {})))].sort();
    const valueOf = (s, name) => Number(s.workers && s.workers[name] && s.workers[name].hashrate) || 0;
    const classes = ['s1', 's2', 's3', 's4', 's5'];
    const series = names.length <= classes.length
      ? names.map((name, i) => ({ label: name || '(sans nom)', cls: classes[i], format: fmtHashrate,
        points: samples.map((s) => ({ t: Date.parse(s.created), v: valueOf(s, name) })) }))
      : [{ label: 'Total des ' + names.length + ' machines', cls: 's1', format: fmtHashrate, area: true,
        points: samples.map((s) => ({ t: Date.parse(s.created), v: names.reduce((sum, name) => sum + valueOf(s, name), 0) })) }];
    const pick = (next) => { S.range.miner = next; store('xp-range-miner', next); render(); };

    const dailyRows = (Array.isArray(daily) ? daily : []).map((d) => el('tr', {},
      el('td', {}, new Date(d.date).toLocaleDateString('fr-FR')),
      el('td', { class: 'r num' }, fmtAmount(d.amount, symbol))));
    const changeRows = (Array.isArray(changes) ? changes : []).map((c) => el('tr', {},
      el('td', { title: fmtDate(c.created) }, fmtDate(c.created)),
      el('td', { class: 'wrap' }, c.usage || '—'),
      el('td', { class: 'r num' }, (Number(c.amount) > 0 ? '+' : '') + fmtAmount(c.amount, symbol))));

    return [
      el('div', { class: 'tiles' },
        tile('Hashrate actuel', fmtHashrate(rate, api), poolRate > 0 && rate > 0 && rate <= poolRate ? fmtPercent(rate / poolRate) + ' de la pool' : null),
        tile('Machines en ligne', fmtNumber(workers.length, 0)),
        pool.directSolo
          ? tile('Solde en attente', 'sans objet', 'le bloc paie directement votre adresse')
          : tile('Solde en attente', fmtAmount(stats.pendingBalance, symbol), 'versé au-delà du paiement minimum'),
        pool.directSolo ? null : tile('Total payé', fmtAmount(stats.totalPaid, symbol), stats.lastPayment ? 'dernier paiement ' + fmtAgo(stats.lastPayment) : null),
        pool.directSolo ? null : tile('Payé aujourd\'hui', fmtAmount(stats.todayPaid, symbol)),
        tile('Meilleure part', Number(stats.bestShare) > 0 ? fmtCompact(stats.bestShare) : '—',
          net.networkDifficulty ? 'difficulté du réseau : ' + fmtCompact(net.networkDifficulty) : null),
        tile('Effort du mineur', Number.isFinite(effort) && effort > 0 ? fmtPercent(effort) : '—', 'depuis le dernier bloc de la pool'),
        tile('Blocs trouvés', fmtNumber((stats.totalConfirmedBlocks || 0) + (stats.totalPendingBlocks || 0), 0),
          fmtNumber(stats.totalConfirmedBlocks, 0) + ' confirmé(s), ' + fmtNumber(stats.totalPendingBlocks, 0) + ' en attente')),
      el('div', { class: 'head spread' }, el('h2', {}, 'Hashrate par machine'), rangeTabs(['hour', 'day', 'month'], key, pick)),
      el('div', { class: 'panel' },
        chart({ aria: 'Courbes du hashrate de chaque machine', range: key, wide: true, series }),
        el('p', { class: 'muted small' }, RANGES[key].note + ' ' + RANGES[key].stop)),
      el('h2', {}, 'Machines'),
      table([{ label: 'Nom' }, { label: 'Hashrate', right: true }, { label: 'Parts par seconde', right: true }, { label: 'Meilleure part', right: true }], workerRows,
        'Aucune machine active en ce moment.'),
      pool.directSolo ? null : el('h2', {}, 'Paiements reçus'),
      pool.directSolo ? null : paymentsTable(payments, symbol, false),
      pool.directSolo ? null : el('h2', {}, 'Versements par jour'),
      pool.directSolo ? null : table([{ label: 'Jour' }, { label: 'Montant', right: true }], dailyRows, 'Aucun versement pour le moment.'),
      pool.directSolo ? null : el('h2', {}, 'Mouvements du solde'),
      pool.directSolo ? null : table([{ label: 'Date' }, { label: 'Motif' }, { label: 'Montant', right: true }], changeRows, 'Aucun mouvement pour le moment.'),
    ];
  }

  async function renderMiner() {
    // Coins being switched off stay listed here so miners can follow their last payouts.
    const coins = S.site.coins.filter((c) => c.state !== 'off');
    const options = coins.flatMap((coin) => coin.pools
      .filter((p) => S.pools.has(p.id))
      .map((p) => ({ id: p.id, label: coin.label + ' — ' + schemeLabel(p.scheme) + (coin.state === 'drain' ? ' (minage arrêté, paiements en cours)' : '') })));
    if (!S.lookup.pool || !options.some((o) => o.id === S.lookup.pool)) {
      const remembered = store('xp-lookup-pool');
      S.lookup.pool = options.some((o) => o.id === remembered) ? remembered : (options[0] ? options[0].id : '');
    }
    if (!S.lookup.address) {
      S.lookup.address = store('xp-lookup-address-' + S.lookup.pool) || '';
      if (!S.lookup.address && DEMO && DEMO.demoMiner) {
        const coin = coinOfPool(S.lookup.pool);
        S.lookup.address = (coin && DEMO.demoMiner[coin.coin]) || '';
      }
    }

    const select = el('select', { id: 'lookup-pool' },
      options.map((o) => el('option', { value: o.id, selected: o.id === S.lookup.pool }, o.label)));
    const input = el('input', { id: 'lookup-address', type: 'text', value: S.lookup.address, placeholder: 'Votre adresse de portefeuille', autocomplete: 'off', spellcheck: 'false', maxlength: '120' });
    select.addEventListener('change', () => { S.lookup.pool = select.value; S.lookup.address = ''; render(); });
    const form = el('form', { class: 'lookup' },
      el('label', {}, 'Pool', select),
      el('label', { class: 'grow' }, 'Adresse', input),
      el('button', { type: 'submit', class: 'btn' }, 'Afficher'));
    form.addEventListener('submit', (event) => {
      event.preventDefault();
      S.lookup.pool = select.value;
      S.lookup.address = input.value.trim();
      store('xp-lookup-pool', S.lookup.pool);
      store('xp-lookup-address-' + S.lookup.pool, S.lookup.address);
      render();
    });

    const result = S.lookup.address && S.lookup.pool ? await minerResult(S.lookup.pool, S.lookup.address) : [];
    return [el('section', {},
      el('h1', {}, 'Mon mineur'),
      el('p', { class: 'muted' }, 'Entrez l\'adresse de portefeuille utilisée comme identifiant de votre mineur.'),
      options.length ? form : el('p', { class: 'banner' }, 'Aucune pool disponible.'),
      result)];
  }

  // ------------------------------------------------------------ calculator

  const HASH_UNITS = ['H/s', 'kH/s', 'MH/s', 'GH/s', 'TH/s', 'PH/s', 'EH/s'];

  /**
   * Hashes that a difficulty of 1 stands for, on average, per family of Miningcore coins:
   * 2^32 for the Bitcoin family and for the progpow family (Ravencoin), 1 for the Monero
   * family (its difficulty is the number of hashes itself) and for the Kaspa family (the
   * difficulty Miningcore publishes for it is 2^256 / target, the average number of hashes
   * per block). The blocks a miner finds per day are hashrate x 86400 / (difficulty x that
   * number). Other families are not offered.
   */
  const HASHES_PER_DIFFICULTY = { bitcoin: 4294967296, progpow: 4294967296, cryptonote: 1, kaspa: 1 };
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
        el('h1', {}, 'Calculateur de gains'),
        el('p', { class: 'banner' }, 'Aucune pool ouverte ne permet ce calcul pour le moment.'))];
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
    if (C.reward === '' && known > 0) C.reward = String(known).replace('.', ',');
    if (C.unit === null) {
      // A starting unit in keeping with the network: one ten-millionth of its hashrate.
      C.unit = Math.min(HASH_UNITS.length - 1, Math.max(0, Math.floor(Math.log10(Math.max(1, netRate / 1e7)) / 3)));
    }

    const select = el('select', { id: 'calc-pool' }, options.map((o) => el('option', { value: o.id, selected: o.id === C.pool }, o.label)));
    const rate = el('input', { id: 'calc-rate', type: 'text', inputmode: 'decimal', value: C.rate, placeholder: 'par exemple 100', autocomplete: 'off', maxlength: '20' });
    const unit = el('select', { id: 'calc-unit' }, HASH_UNITS.map((u, i) => el('option', { value: String(i), selected: i === C.unit }, u)));
    const reward = el('input', { id: 'calc-reward', type: 'text', inputmode: 'decimal', value: C.reward, placeholder: 'récompense actuelle', autocomplete: 'off', maxlength: '20' });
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
        tile('Par jour, en moyenne', amount(perDay), 'frais de ' + fmtNumber(fee, 2) + ' % déduits'),
        tile('Par semaine', amount(perDay * 7)),
        tile('Par mois (30 jours)', amount(perDay * 30)),
        tile('Seul, un bloc en moyenne tous les', blocksPerDay > 0 ? fmtDuration(1 / blocksPerDay) : '—', 'avec ce hashrate'));
      if (!(hashes > 0 && netRate > 0)) note.textContent = '';
      else if (hashes > netRate) note.textContent = 'Ce hashrate dépasse le hashrate actuel du réseau : l\'estimation suppose une difficulté inchangée.';
      else note.textContent = 'Ce hashrate représente ' + fmtPercent(hashes / netRate) + ' du réseau.';
    };
    for (const input of [rate, unit, reward]) input.addEventListener('input', update);
    select.addEventListener('change', () => { C.pool = select.value; C.reward = ''; C.unit = null; render(); });
    const form = el('form', { class: 'lookup' },
      el('label', {}, 'Pool', select),
      el('label', { class: 'grow' }, 'Votre hashrate', rate),
      el('label', {}, 'Unité', unit),
      el('label', {}, 'Récompense d\'un bloc (' + (symbol || 'monnaie') + ')', reward));
    form.addEventListener('submit', (event) => event.preventDefault());
    update();

    return [el('section', {},
      el('h1', {}, 'Calculateur de gains'),
      el('p', { class: 'muted' }, 'Estimation en monnaie, à partir de la difficulté du réseau et de la récompense d\'un bloc. Aucun prix n\'est utilisé.'),
      form,
      known > 0 ? null : el('p', { class: 'banner' }, 'La pool n\'a pas encore de bloc confirmé pour cette monnaie : saisissez la récompense actuelle d\'un bloc.'),
      out,
      note,
      el('div', { class: 'panel' },
        el('p', {}, 'Calcul : votre hashrate × 86 400 secondes ÷ ' + (perDifficulty === 1 ? 'difficulté' : '(difficulté × 2³²)') + ' donne le nombre moyen de blocs par jour ; il est multiplié par la récompense, moins les frais de la pool.'),
        el('p', { class: 'muted' }, 'Difficulté utilisée : ' + fmtCompact(difficulty) + ' (hashrate du réseau : ' + fmtHashrate(netRate) + '). Ces valeurs viennent du nœud et changent avec le réseau.'),
        el('p', { class: 'muted' }, 'C\'est une moyenne sur une longue durée. Les gains réels dépendent des blocs trouvés, donc de la chance.')))];
  }

  // ------------------------------------------------------------ routing and refresh

  let renderSeq = 0;

  async function render() {
    const seq = ++renderSeq;
    const route = decodeURIComponent(location.hash.replace(/^#/, ''));
    let nodes;
    try {
      if (!S.site) await loadCore();
      if (route === '') nodes = await renderHome();
      else if (route === 'mineur') nodes = await renderMiner();
      else if (route === 'calculateur') nodes = renderCalculator();
      else nodes = await renderCoin(coinByKey(route));
      S.error = '';
    } catch (error) {
      S.error = error.message || String(error);
      nodes = S.site ? null : [el('section', {},
        el('h1', {}, 'Pool momentanément indisponible'),
        el('p', {}, 'Les statistiques ne répondent pas. La page réessaie automatiquement.'))];
    }
    if (seq !== renderSeq) return;            // a newer render started meanwhile
    if (nodes) view.replaceChildren(...nodes.flat().filter(Boolean));

    for (const link of document.querySelectorAll('[data-nav]')) {
      const section = route === 'mineur' || route === 'calculateur' ? route : 'home';
      const current = link.dataset.nav === section;
      if (current) link.setAttribute('aria-current', 'page'); else link.removeAttribute('aria-current');
    }
    const notes = [];
    if (DEMO) notes.push('Démonstration : données enregistrées sur le laboratoire de test. Monnaies de test, sans valeur.');
    const problem = S.coreError || S.error;
    if (problem) notes.push('Mise à jour impossible (' + problem + '). Dernières données affichées.');
    banner.hidden = notes.length === 0;
    banner.className = 'banner' + (problem ? ' bad' : '');
    banner.textContent = notes.join(' ');
    updated.textContent = S.loadedAt ? 'Données de ' + new Date(S.loadedAt).toLocaleTimeString('fr-FR') : '';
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

  window.addEventListener('hashchange', () => { window.scrollTo(0, 0); render(); });
  render();
  if (!DEMO) setInterval(refresh, REFRESH_MS);
})();
