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
  const S = { site: null, pools: new Map(), mode: {}, lookup: { pool: '', address: '' }, loadedAt: 0, error: '', coreError: '' };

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

  function fmtHashrate(value) {
    let n = Number(value);
    if (!Number.isFinite(n) || n <= 0) return '0 H/s';
    const units = ['H/s', 'kH/s', 'MH/s', 'GH/s', 'TH/s', 'PH/s', 'EH/s', 'ZH/s'];
    let i = 0;
    while (n >= 1000 && i < units.length - 1) { n /= 1000; i += 1; }
    return (n < 0.01 ? n.toExponential(2).replace('.', ',') : nf(2).format(n)) + ' ' + units[i];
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
      .concat([{ label: 'Trouvé par' }, { label: 'Récompense', right: true }, { label: 'Date' }]);
    const rows = blocks.map((b) => el('tr', {},
      el('td', { class: 'r num' }, fmtNumber(b.blockHeight, 0)),
      el('td', {}, statusPill(b)),
      withPool ? el('td', {}, b.poolId) : null,
      el('td', { class: 'num', title: b.miner || '' }, shorten(b.miner)),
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
          el('span', { class: 'num' }, minable ? fmtHashrate(stats.poolHashrate) : 'fermé'),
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
    const tiles = api ? el('div', { class: 'tiles' },
      tile('Hashrate de la pool', fmtHashrate(stats.poolHashrate), fmtNumber(stats.connectedMiners, 0) + ' mineur(s) connecté(s)'),
      tile('Hashrate du réseau', fmtHashrate(net.networkHashrate), 'difficulté ' + fmtNumber(net.networkDifficulty, 2)),
      tile('Hauteur du réseau', fmtNumber(net.blockHeight, 0), net.lastNetworkBlockTime ? 'dernier bloc ' + fmtAgo(net.lastNetworkBlockTime) : null),
      tile('Frais de la pool', fmtNumber(api.poolFeePercent, 2) + ' %', schemeLabel(pool.scheme)),
      pool.directSolo
        ? tile('Paiement', 'dans le bloc', 'aucun solde détenu par la pool')
        : tile('Paiement minimum', fmtAmount(pay.minimumPayment, symbol), 'versé après maturité'),
      tile('Blocs trouvés', fmtNumber(api.totalBlocks, 0), fmtNumber(api.totalConfirmedBlocks, 0) + ' confirmé(s), ' + fmtNumber(api.totalPendingBlocks, 0) + ' en attente'),
      pool.directSolo ? null : tile('Total payé', fmtAmount(api.totalPaid, symbol)),
      tile('Dernier bloc de la pool', api.lastPoolBlockTime ? fmtAgo(api.lastPoolBlockTime) : '—'))
      : el('p', { class: 'banner bad' }, 'Les statistiques de cette pool sont indisponibles pour le moment.');

    return [
      el('section', {},
        el('div', { class: 'head' },
          el('span', { class: 'dot ' + coin.coin }),
          el('h1', {}, coin.label),
          symbol ? el('span', { class: 'chip' }, symbol) : null,
          api && api.coin ? el('span', { class: 'chip' }, api.coin.algorithm) : null),
        tabs,
        tiles),
      el('section', {}, connectBox(coin, pool, api)),
      el('section', {}, el('h2', {}, 'Derniers blocs'), blocksTable(blocks, () => symbol, false)),
      pool.directSolo ? null
        : el('section', {}, el('h2', {}, 'Derniers paiements'), paymentsTable(payments, symbol, true)),
    ];
  }

  // ------------------------------------------------------------ miner page

  async function minerResult(poolId, address) {
    const coin = coinOfPool(poolId);
    const pool = sitePool(poolId);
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
    const payments = await getJSON(base + '/payments?page=0&pageSize=' + PAGE_SIZE).catch(() => []);
    const workers = Object.entries((stats.performance && stats.performance.workers) || {});
    const workerRows = workers.map(([name, w]) => el('tr', {},
      el('td', {}, name || '(sans nom)'),
      el('td', { class: 'r num' }, fmtHashrate(w.hashrate)),
      el('td', { class: 'r num' }, fmtNumber(w.sharesPerSecond, 3))));
    return [
      el('div', { class: 'tiles' },
        pool.directSolo
          ? tile('Solde en attente', 'sans objet', 'le bloc paie directement votre adresse')
          : tile('Solde en attente', fmtAmount(stats.pendingBalance, symbol), 'versé au-delà du paiement minimum'),
        pool.directSolo ? null : tile('Total payé', fmtAmount(stats.totalPaid, symbol), stats.lastPayment ? 'dernier paiement ' + fmtAgo(stats.lastPayment) : null),
        pool.directSolo ? null : tile('Payé aujourd\'hui', fmtAmount(stats.todayPaid, symbol)),
        tile('Blocs trouvés', fmtNumber((stats.totalConfirmedBlocks || 0) + (stats.totalPendingBlocks || 0), 0),
          fmtNumber(stats.totalConfirmedBlocks, 0) + ' confirmé(s), ' + fmtNumber(stats.totalPendingBlocks, 0) + ' en attente'),
        tile('Rigs actifs', fmtNumber(workers.length, 0))),
      el('h2', {}, 'Rigs'),
      table([{ label: 'Nom' }, { label: 'Hashrate', right: true }, { label: 'Parts par seconde', right: true }], workerRows,
        'Aucun rig actif en ce moment.'),
      pool.directSolo ? null : el('h2', {}, 'Paiements reçus'),
      pool.directSolo ? null : paymentsTable(payments, symbol, false),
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
      const current = (link.dataset.nav === 'mineur') === (route === 'mineur');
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
    // Do not redraw under someone typing an address.
    if (document.activeElement && document.activeElement.id === 'lookup-address') return;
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
