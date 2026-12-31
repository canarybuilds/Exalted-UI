(() => {
  'use strict';

  /* =========================================================================
   * Exalted-UI Redesign Workbench Engine (dev/ui-workbench/redesign.js)
   * Standard: ui-anti-slop v1.2.0 (Operate Mode — Wraeclast Appraisal Bench)
   *   - Client-side word-boundary longest-match Inline Wiki Hyperlink Engine
   *     across Database AND Market Results Inspector / Price Check (first-
   *     occurrence-per-block cap, anti-self-link, native <button> links)
   *   - Sleek In-App WikiNavHistory strip (<- Back, ->, breadcrumbs, and
   *     1-click <- Back to Market / <- Back to Price Check origin restore)
   *   - Expanded 10-Category PoE2 1.0 Database (Uniques, Gems, Mechanics,
   *     Socketables [Weapon vs Wand/Staff vs Armour], Crafting & 3-Emotion
   *     Anoints, Passives [Keystones & Ascendancies], Quests & Rewards,
   *     Bosses & Trials, Bases) + Sort + Tradeable filter
   *   - Upgraded Database Inspect: Build-Archetype Waystone Safety (Life, CI,
   *     MoM, HC, Crit + Lethal Combo cards) & <=248-Char Stash Regex Presets
   *   - Better-Than-PoE2-Trade Market Search & Price Check: Shorthand parser,
   *     Smart Weight Presets, AND/COUNT/WEIGHT/NOT modes, progressive
   *     Equippability/Offense/Defense filters, 0-HTTP Best Value (Score/ex) +
   *     Exalt-normalized currency sort, P1/S1 tiers, Open P/S, & Low outlier
   *     price-fixer detection
   * ========================================================================= */

  const ICONS = {
    scale:
      '<path d="m16 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="m2 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="M7 21h10"/><path d="M12 3v18"/><path d="M3 7h2c2 0 5-1 7-2 2 1 5 2 7 2h2"/>',
    database:
      '<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5V19A9 3 0 0 0 21 19V5"/><path d="M3 12A9 3 0 0 0 21 12"/>',
    swords:
      '<polyline points="14.5 17.5 3 6 3 3 6 3 17.5 14.5"/><line x1="13" y1="19" x2="19" y2="13"/><line x1="16" y1="16" x2="20" y2="20"/><line x1="19" y1="21" x2="21" y2="19"/><polyline points="14.5 6.5 18 3 21 3 21 6 17.5 9.5"/><line x1="5" y1="14" x2="9" y2="18"/><line x1="7" y1="17" x2="4" y2="20"/><line x1="3" y1="19" x2="5" y2="21"/>',
    funnel:
      '<polygon points="22 3 2 3 10 12.46 10 19 14 21 14 12.46 22 3"/>',
    notebookPen:
      '<path d="M13.4 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-7.4"/><path d="M2 6h4"/><path d="M2 10h4"/><path d="M2 14h4"/><path d="M2 18h4"/><path d="M21.378 5.626a1 1 0 1 0-3.004-3.004l-5.01 5.012a2 2 0 0 0-.506.854l-.837 2.87a.5.5 0 0 0 .62.62l2.87-.837a2 2 0 0 0 .854-.506z"/>',
    settings:
      '<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>',

    tag:
      '<path d="M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z"/><circle cx="7.5" cy="7.5" r="1"/>',
    search: '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
    listFilter: '<path d="M3 6h18"/><path d="M7 12h10"/><path d="M10 18h4"/>',
    history:
      '<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/>',
    barChart: '<line x1="18" y1="20" x2="18" y2="10"/><line x1="12" y1="20" x2="12" y2="4"/><line x1="6" y1="20" x2="6" y2="14"/>',
    scrollText:
      '<path d="M15 12h-5"/><path d="M15 8h-5"/><path d="M19 17V5a2 2 0 0 0-2-2H4"/><path d="M8 21h12a2 2 0 0 0 2-2v-1a1 1 0 0 0-1-1H11a1 1 0 0 0-1 1v1a2 2 0 1 1-4 0V5a2 2 0 1 0-4 0v2a1 1 0 0 0 1 1h3"/>',
    shield: '<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/>',
    skull:
      '<circle cx="9" cy="12" r="1"/><circle cx="15" cy="12" r="1"/><path d="M8 20v2h8v-2"/><path d="m12.5 17-.5-1-.5 1h1z"/><path d="M16 20a2 2 0 0 0 1.56-3.25 8 8 0 1 0-11.12 0A2 2 0 0 0 8 20"/>',
    award:
      '<path d="m15.477 12.89 1.515 8.526a.5.5 0 0 1-.81.47l-3.58-2.687a1 1 0 0 0-1.197 0l-3.586 2.686a.5.5 0 0 1-.81-.469l1.514-8.526"/><circle cx="12" cy="8" r="6"/>',
    scanSearch:
      '<path d="M3 7V5a2 2 0 0 1 2-2h2"/><path d="M17 3h2a2 2 0 0 1 2 2v2"/><path d="M21 17v2a2 2 0 0 1-2 2h-2"/><path d="M7 21H5a2 2 0 0 1-2-2v-2"/><circle cx="12" cy="12" r="3"/><path d="m16 16-1.9-1.9"/>',
    timer: '<line x1="10" y1="2" x2="14" y2="2"/><line x1="12" y1="14" x2="15" y2="11"/><circle cx="12" cy="14" r="8"/>',
    trophy:
      '<path d="M6 9H4.5a2.5 2.5 0 0 1 0-5H6"/><path d="M18 9h1.5a2.5 2.5 0 0 0 0-5H18"/><path d="M4 22h16"/><path d="M10 14.66V17c0 .55-.47.98-.97 1.21C7.85 18.75 7 20.24 7 22"/><path d="M14 14.66V17c0 .55.47.98.97 1.21C16.15 18.75 17 20.24 17 22"/><path d="M18 2H6v7a6 6 0 0 0 12 0V2Z"/>',
    gem: '<path d="M6 3h12l4 6-10 13L2 9Z"/><path d="M11 3 8 9l4 13 4-13-3-6"/><path d="M2 9h20"/>',
    flask:
      '<path d="M10 2v7.527a2 2 0 0 1-.211.896L4.72 20.55a1 1 0 0 0 .9 1.45h12.76a1 1 0 0 0 .9-1.45l-5.069-10.127A2 2 0 0 1 14 9.527V2"/><path d="M8.5 2h7"/><path d="M7 16h10"/>',
    bookOpen:
      '<path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z"/><path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z"/>',
    copy: '<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>',

    chevRight: '<path d="m9 18 6-6-6-6"/>',
    chevLeft: '<path d="m15 18-6-6 6-6"/>',
    chevDown: '<path d="m6 9 6 6 6-6"/>',
    arrowLeft: '<path d="M19 12H5"/><path d="m12 19-7-7 7-7"/>',
    arrowRight: '<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>',
    arrowUp: '<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>',
    arrowDown: '<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>',
    check: '<path d="M20 6 9 17l-5-5"/>',
    plus: '<path d="M12 5v14"/><path d="M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    alertTriangle: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
    rotateCcw: '<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/>',
    winMin: '<path d="M5 12h14"/>',
    winMax: '<rect x="5" y="5" width="14" height="14" rx="1.5"/>',
    winClose: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
    volume2: '<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>',
    volumeX: '<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><line x1="22" y1="9" x2="16" y2="15"/><line x1="16" y1="9" x2="22" y2="15"/>',
    cloud: '<path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z"/>',
    bell: '<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/>',
    folder: '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
    share2: '<circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><line x1="8.59" y1="13.51" x2="15.42" y2="17.49"/><line x1="15.41" y1="6.51" x2="8.59" y2="10.49"/>',
    download: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/>',
    sliders: '<line x1="4" y1="21" x2="4" y2="14"/><line x1="4" y1="10" x2="4" y2="3"/><line x1="12" y1="21" x2="12" y2="12"/><line x1="12" y1="8" x2="12" y2="3"/><line x1="20" y1="21" x2="20" y2="16"/><line x1="20" y1="12" x2="20" y2="3"/><line x1="2" y1="14" x2="6" y2="14"/><line x1="10" y1="8" x2="14" y2="8"/><line x1="18" y1="16" x2="22" y2="16"/>',
    pin: '<line x1="12" y1="17" x2="12" y2="22"/><path d="M5 17h14v-1.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6h1a2 2 0 0 0 0-4H8a2 2 0 0 0 0 4h1v4.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24Z"/>',
    grid: '<rect x="3" y="3" width="7" height="7"/><rect x="14" y="3" width="7" height="7"/><rect x="14" y="14" width="7" height="7"/><rect x="3" y="14" width="7" height="7"/>',
  };

  const WORKBENCH_VERSION = '0.0.20';

  function svg(name, cls = 'rd-svg') {
    return `<svg class="${cls}" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name] || ''}</svg>`;
  }

  function escapeAttr(s) {
    return String(s ?? '').replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');
  }

  function escapeHtml(s) {
    return String(s ?? '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  }

  function renderRollBadge(tier, rollPct) {
    if (!tier && rollPct == null) return '';
    if (tier === 'Anoint' || tier === 'Corrupted') {
      return `<span class="rd-roll-badge rd-roll-badge--special">${escapeHtml(tier)}</span>`;
    }
    if (tier === 'Implicit') {
      return '<span class="rd-roll-badge">Implicit</span>';
    }
    const isTop = tier === 'P1' || tier === 'S1' || (typeof rollPct === 'number' && rollPct >= 90);
    const label = typeof rollPct === 'number' ? `${tier} · ${rollPct}%` : tier;
    return `<span class="rd-roll-badge${isTop ? ' rd-roll-badge--top' : ''}">${escapeHtml(label)}</span>`;
  }

  function playFilterPreviewSound(pack) {
    try {
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (!AudioCtx || pack === 'Muted') return;
      const ctx = new AudioCtx();
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      const freq = pack === 'Voice Callouts' ? 660 : pack === 'Classic' ? 523.25 : pack === 'Subtle' ? 440 : 587.33;
      osc.type = pack === 'Subtle' ? 'sine' : 'triangle';
      osc.frequency.setValueAtTime(freq, ctx.currentTime);
      osc.frequency.exponentialRampToValueAtTime(freq * 1.25, ctx.currentTime + 0.14);
      gain.gain.setValueAtTime(0.08, ctx.currentTime);
      gain.gain.exponentialRampToValueAtTime(0.001, ctx.currentTime + 0.22);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start();
      osc.stop(ctx.currentTime + 0.23);
    } catch {
      /* Audio playback optional in headless or restricted contexts */
    }
  }

  const NAV_TREE = [
    {
      id: 'market',
      label: 'Market',
      shortcut: 'Ctrl+D / Ctrl+S',
      icon: 'scale',
      placement: 'top',
      navStyle: 'tree',
      tabs: [
        { id: 'price', label: 'Price Check', icon: 'tag' },
        { id: 'search', label: 'Search', icon: 'search' },
        { id: 'results', label: 'Results', icon: 'listFilter' },
        { id: 'history', label: 'History', icon: 'history' },
        { id: 'catalog', label: 'Catalog', icon: 'barChart' },
      ],
    },
    {
      id: 'database',
      label: 'Database',
      shortcut: 'Ctrl+W',
      icon: 'database',
      placement: 'top',
      navStyle: 'tree',
      tabs: [
        { id: 'search', label: 'Search', icon: 'search' },
        { id: 'inspect', label: 'Inspect', icon: 'scanSearch' },
        { id: 'history', label: 'History', icon: 'history' },
      ],
    },
    {
      id: 'dungeons',
      label: 'Dungeons',
      shortcut: 'F7 / F8',
      icon: 'swords',
      placement: 'top',
      navStyle: 'tree',
      tabs: [
        { id: 'live', label: 'Live Run', icon: 'timer' },
        { id: 'rankings', label: 'Rankings', icon: 'trophy' },
        { id: 'history', label: 'History', icon: 'history' },
      ],
    },
    {
      id: 'filters',
      label: 'Filters',
      shortcut: '',
      icon: 'funnel',
      placement: 'top',
      navStyle: 'tabs',
      tabs: [
        { id: 'templates', label: 'Templates' },
        { id: 'customize', label: 'Customize' },
        { id: 'style', label: 'Style & Sound' },
        { id: 'preview', label: 'Preview' },
      ],
    },
    {
      id: 'notebook',
      label: 'Notebook',
      shortcut: '',
      icon: 'notebookPen',
      placement: 'top',
      navStyle: 'single',
      tabs: [{ id: 'notes', label: 'My Notes', icon: 'notebookPen' }],
    },
    {
      id: 'settings',
      label: 'Settings',
      shortcut: '',
      icon: 'settings',
      placement: 'bottom',
      navStyle: 'tabs',
      tabs: [
        { id: 'general', label: 'General' },
        { id: 'customisations', label: 'Customisations' },
      ],
    },
  ];

  const ACCENTS = [
    { id: 'blue', label: 'Blue', hex: '#2c6fd6' },
    { id: 'champagne', label: 'Champagne', hex: '#c7bbae' },
    { id: 'violet', label: 'Violet', hex: '#7a44e6' },
    { id: 'rose', label: 'Rose', hex: '#d9264e' },
    { id: 'orange', label: 'Amber', hex: '#c54814' },
    { id: 'emerald', label: 'Emerald', hex: '#18a979' },
    { id: 'slate', label: 'Graphite', hex: '#475569' },
  ];

  const TRADE_MODES = [
    { id: 'both', label: 'Instant Buyout & In Person', short: 'Buyout + Live', desc: 'Merchant tabs plus live whispers' },
    { id: 'buyout', label: 'Instant Buyout only', short: 'Instant Buyout', desc: 'Direct hideout purchase without waiting' },
    { id: 'league', label: 'In Person (Online in League)', short: 'Online League', desc: 'Active sellers currently in league' },
    { id: 'online', label: 'In Person (Online)', short: 'Online Any', desc: 'Any online seller across realms' },
    { id: 'any', label: 'Any (include offline)', short: 'Any listing', desc: 'Historical and offline listings' },
  ];

  /* ---------- Economy Normalization & 0-HTTP Multi-Sort ---------- */
  // Verified PoE2 1.0 Economy Rates: 1 div ≈ 24.4 chaos ≈ 327 ex (1 chaos ≈ 13.4 ex)
  const DIV_TO_EX = 327;
  const CHAOS_TO_EX = 13.4;

  const MARKET_SORT_MODES = [
    { id: 'Best Value', label: 'Best Value (Score/ex)', short: 'Best Value (/ex)' },
    { id: 'Score', label: 'Score (High to low)', short: 'Score' },
    { id: 'PriceAsc', label: 'Price (Ex-equiv low)', short: 'Price (Ex-equiv)' },
    { id: 'PriceDesc', label: 'Price (Ex-equiv high)', short: 'Price (High)' },
    { id: 'DPS', label: 'Total DPS', short: 'Total DPS' },
    { id: 'Defense', label: 'Defense (EHP)', short: 'Defense' },
    { id: 'Newest', label: 'Newest listed', short: 'Newest' },
  ];

  const SMART_WEIGHT_PRESETS = [
    {
      id: 'effective_life',
      label: 'Eff. Life',
      minSum: 110,
      category: 'Belt',
      weights: [
        { name: '+# to maximum Life', weight: '1.0×', min: 80 },
        { name: '+# to Strength (2 Life / 1 Str)', weight: '2.0×', min: 35 },
        { name: '+# to maximum Energy Shield', weight: '0.6×', min: 0 },
      ],
    },
    {
      id: 'total_ele_res',
      label: 'Ele Res',
      minSum: 75,
      category: 'Belt',
      weights: [
        { name: '+#% to Fire Resistance', weight: '1.0×', min: 25 },
        { name: '+#% to Cold Resistance', weight: '1.0×', min: 25 },
        { name: '+#% to Lightning Resistance', weight: '1.0×', min: 25 },
      ],
    },
    {
      id: 'all_res_plus_chaos',
      label: 'All + Chaos',
      minSum: 90,
      category: 'Belt',
      weights: [
        { name: '+#% Total Elemental Resistance', weight: '1.0×', min: 45 },
        { name: '+#% to Chaos Resistance', weight: '1.8×', min: 19 },
      ],
    },
    {
      id: 'move_speed_res_boots',
      label: 'Boots MS+Res',
      minSum: 120,
      category: 'Boots',
      weights: [
        { name: '#% increased Movement Speed', weight: '2.5×', min: 25 },
        { name: '+#% Total Elemental Resistance', weight: '1.0×', min: 40 },
        { name: '+# to maximum Life', weight: '0.8×', min: 65 },
      ],
    },
    {
      id: 'caster_gem_levels_cast_speed',
      label: 'Caster Gems',
      minSum: 85,
      category: 'Focus / Wand',
      weights: [
        { name: '+# to Level of all Spell Skills', weight: '35×', min: 2 },
        { name: '#% increased Cast Speed', weight: '1.6×', min: 14 },
        { name: '+# to Spirit', weight: '1.2×', min: 25 },
      ],
    },
  ];

  const STAT_GROUP_MODES = [
    { id: 'AND', label: 'AND', desc: 'All modifiers required' },
    { id: 'COUNT', label: 'COUNT', desc: 'Min 2 of 3 matching modifiers' },
    { id: 'WEIGHT', label: 'WEIGHT', desc: 'Anonymous-safe COUNT wire + <0.1ms local weighted sum' },
    { id: 'NOT', label: 'NOT', desc: 'Exclude brick or corrupted modifiers' },
  ];

  const LISTED_AGES = ['Any', '1h', '1d', '3d', '7d'];

  const MARKET_RESULTS_DATA = [
    {
      id: 'pyre_buckle',
      name: 'Pyre Buckle',
      base: 'Linen Belt',
      price: '85 ex',
      amount: 85,
      currency: 'ex',
      score: 156,
      dps: 0,
      defense: 248,
      ageMinutes: 18,
      seller: 'EmberKeep',
      age: '18m',
      ilvl: 78,
      reqLv: 62,
      reqStr: 34,
      quality: 'Q+20%',
      openPrefixes: 1,
      openSuffixes: 0,
      socketable: null,
      buyout: 'Instant buyout',
      isOutlier: false,
      mods: [
        ['Charm Slots: 2', 'Implicit', null],
        ['Allocates Open Mind', 'Anoint', null],
        ['+108 to maximum Life', 'P1', 94],
        ['+34 to Spirit', 'P1', 100],
        ['+46% to Fire Resistance', 'S1', 96],
        ['26% increased Ignite Magnitude', 'S2', 81],
      ],
      gains: '+90 Eff. Life, +34 Spirit, Open Mind anoint',
      losses: 'No stat losses',
    },
    {
      id: 'wraeclast_coil',
      name: 'Wraeclast Coil',
      base: 'Utility Belt',
      price: '7 chaos',
      amount: 7,
      currency: 'chaos',
      score: 164,
      dps: 0,
      defense: 310,
      ageMinutes: 120,
      seller: 'WraeclastShop',
      age: '2h',
      ilvl: 79,
      reqLv: 64,
      reqStr: 40,
      quality: 'Q+16%',
      openPrefixes: 1,
      openSuffixes: 1,
      socketable: 'Soul Core of Azcapa',
      buyout: 'Instant buyout',
      isOutlier: false,
      mods: [
        ['20% of Flask Recovery applied Instantly', 'Implicit', null],
        ['+104 to maximum Life', 'P1', 91],
        ['Allies in your Presence have +18% to Elemental Resistances', 'S1', 100],
        ['+27% to Chaos Resistance', 'S1', 92],
        ['28% increased Stun Threshold against Heavy Stun', 'S2', 78],
      ],
      gains: '+86 Eff. Life, +27% Chaos Res, Soul Core of Azcapa',
      losses: '-10% Fire Res',
    },
    {
      id: 'azcapa_girdle',
      name: 'Solstice Harness',
      base: 'Heroic Armour',
      price: '0.35 div',
      amount: 0.35,
      currency: 'div',
      score: 178,
      dps: 0,
      defense: 492,
      ageMinutes: 300,
      seller: 'VaalArmoury',
      age: '5h',
      ilvl: 80,
      reqLv: 65,
      reqStr: 95,
      quality: 'Q+20%',
      openPrefixes: 0,
      openSuffixes: 1,
      socketable: 'Greater Iron Rune',
      buyout: 'Instant buyout',
      isOutlier: false,
      mods: [
        ['Grants Level 16 Herald of Ash', 'Corrupted', null],
        ['+118 to maximum Life', 'P1', 95],
        ['+42 to Spirit', 'P1', 90],
        ['Inflicts Armour Break on Heavy Stun', 'S1', 100],
        ['+44% to Fire Resistance', 'S2', 81],
      ],
      gains: '+492 AR/EV, Lv 16 Herald of Ash, +42 Spirit',
      losses: 'Corrupted (no further Omen of Whittling crafts)',
    },
    {
      id: 'dusk_tether',
      name: 'Dusk Tether',
      base: 'Linen Belt',
      price: '20 ex',
      amount: 20,
      currency: 'ex',
      score: 148,
      dps: 0,
      defense: 195,
      ageMinutes: 5760,
      seller: 'FixerVault',
      age: '4d',
      ilvl: 75,
      reqLv: 60,
      reqStr: 30,
      quality: 'Q+0%',
      openPrefixes: 0,
      openSuffixes: 0,
      socketable: null,
      buyout: 'In person',
      isOutlier: true,
      clusterNote: '3× lowball listings from 1 acct',
      outlierReason:
        'Listed 76% below the 85 ex Instant-Buyout floor and sitting whisper-only for 4 days without selling. Deprioritized in Best Value ranking and excluded from fair-value estimate.',
      mods: [
        ['Charm Slots: 1', 'Implicit', null],
        ['+98 to maximum Life', 'P2', 81],
        ['+52 to Strength', 'S1', 100],
        ['+39% to Fire Resistance', 'S2', 76],
        ['18% increased Poison Duration on Enemies', 'S3', 62],
      ],
      gains: '+68 Eff. Life, +19% Fire Res',
      losses: '1 fewer Charm Slot, whisper-only stale listing',
    },
  ];

  const ALVA_STACK_TIERS = [
    {
      id: '1x',
      label: '1×',
      qty: 1,
      unitRate: '13.4 ex/ea',
      totalPrice: '13.4 ex',
      goldFee: '250 Gold',
      liquidity: 'High · 4,820/hr',
      liquidityTone: 'good',
      delta: '+2.4% vs 7d',
      orders: [
        { ratio: '1 : 13.4 ex', stock: '1,420 avail', desk: 'Alva Instant Fill', fee: '250 Gold' },
        { ratio: '1 : 13.5 ex', stock: '2,890 avail', desk: 'Alva Depth #2', fee: '250 Gold' },
        { ratio: '1 : 13.6 ex', stock: '940 avail', desk: 'Alva Depth #3', fee: '250 Gold' },
      ],
    },
    {
      id: '10x',
      label: '10×',
      qty: 10,
      unitRate: '13.6 ex/ea',
      totalPrice: '136 ex',
      goldFee: '2,500 Gold',
      liquidity: 'High · 1,940/hr',
      liquidityTone: 'good',
      delta: '+3.1% vs 7d',
      orders: [
        { ratio: '10 : 136 ex', stock: '184 lots', desk: 'Alva Instant Fill', fee: '2,500 Gold' },
        { ratio: '10 : 137 ex', stock: '312 lots', desk: 'Alva Depth #2', fee: '2,500 Gold' },
        { ratio: '10 : 139 ex', stock: '95 lots', desk: 'Alva Depth #3', fee: '2,500 Gold' },
      ],
    },
    {
      id: '20x',
      label: '20×',
      qty: 20,
      unitRate: '13.8 ex/ea',
      totalPrice: '276 ex',
      goldFee: '5,000 Gold',
      liquidity: 'Medium-High · 860/hr',
      liquidityTone: 'good',
      delta: '+3.8% vs 7d',
      orders: [
        { ratio: '20 : 276 ex', stock: '62 lots', desk: 'Alva Instant Fill', fee: '5,000 Gold' },
        { ratio: '20 : 280 ex', stock: '104 lots', desk: 'Alva Depth #2', fee: '5,000 Gold' },
        { ratio: '20 : 284 ex', stock: '41 lots', desk: 'Alva Depth #3', fee: '5,000 Gold' },
      ],
    },
    {
      id: 'stack',
      label: 'Stack',
      qty: 50,
      unitRate: '14.0 ex/ea',
      totalPrice: '700 ex (2.14 div)',
      goldFee: '12,500 Gold',
      liquidity: 'Medium · 310/hr',
      liquidityTone: 'warn',
      delta: '+4.6% vs 7d',
      orders: [
        { ratio: '50 : 700 ex', stock: '18 lots', desk: 'Alva Bulk Fill', fee: '12,500 Gold' },
        { ratio: '50 : 710 ex', stock: '27 lots', desk: 'Alva Depth #2', fee: '12,500 Gold' },
        { ratio: '50 : 725 ex', stock: '12 lots', desk: 'Alva Depth #3', fee: '12,500 Gold' },
      ],
    },
  ];

  const POB2_SAMPLE_BUILD = {
    name: 'Deadeye Lv 88',
    summary: 'EV+ES · Bows · 212 Dex / 118 Int · 75/75/75 Res',
    defense: 'EV+ES',
    weapon: 'Bows',
    slots: [
      {
        id: 'weapon',
        slot: 'Weapon',
        current: '320 DPS Dualstring Bow',
        chipLabel: 'Shop Weapon Upgrade',
        query: 'bow pdps 420 <=3div !corrupted ilvl:78+',
        preset: 'effective_life',
        eq: { pdps: '420', totalDps: '460', ar: '', spirit: '', maxLv: '88', maxStr: '96', maxDex: '212', openP: '1' },
      },
      {
        id: 'armour',
        slot: 'Body Armour',
        current: '486 AR Ornate Plate',
        chipLabel: 'Shop Armour Upgrade',
        query: 'armour life 110 res 65 spirit 35 <=1div !corrupted ilvl:79+',
        preset: 'effective_life',
        eq: { pdps: '', totalDps: '', ar: '650', spirit: '35', maxLv: '88', maxStr: '96', maxDex: '212', openP: '1' },
      },
      {
        id: 'belt',
        slot: 'Belt',
        current: '78 Life Linen Belt',
        chipLabel: 'Shop Belt Upgrade',
        query: 'belt life 95 res 65 spirit 30 <=100ex !corrupted ilvl:78+',
        preset: 'effective_life',
        eq: { pdps: '', totalDps: '', ar: '', spirit: '30', maxLv: '88', maxStr: '96', maxDex: '212', openP: '1' },
      },
      {
        id: 'boots',
        slot: 'Boots',
        current: '20% MS Tri-Res Boots',
        chipLabel: 'Shop Boots Upgrade',
        query: 'boots ms 30 res 60 life 70 <=1.5div !corrupted',
        preset: 'move_speed_res_boots',
        eq: { pdps: '', totalDps: '', ar: '', spirit: '', maxLv: '88', maxStr: '96', maxDex: '212', openP: '' },
      },
      {
        id: 'amulet',
        slot: 'Amulet',
        current: '+1 Proj Solar Amulet',
        chipLabel: 'Shop Amulet Upgrade',
        query: 'amulet spirit 40 res 50 <=2div !corrupted',
        preset: 'caster_gem_levels_cast_speed',
        eq: { pdps: '', totalDps: '', ar: '', spirit: '40', maxLv: '88', maxStr: '96', maxDex: '212', openP: '' },
      },
    ],
  };

  const SAVED_SEARCH_FOLDERS = ['All', 'Leveling', 'Early Maps', 'Endgame'];

  const FILTER_TEMPLATE_DEFAULTS = {
    campaign: {
      filterGold: 'All',
      filterAutoUpdatePrice: true,
      filterChancing: 'Off',
      filterRitualOmens: 'Highlight',
      filterDeliriumEmotions: 'Show',
      filterBreach: 'Show',
      filterExpedition: 'Show',
      filterRareTier: 'All',
      filterSalvage: '1S/10%+',
      filterWaystoneMin: 1,
      filterWaystoneDynamic: false,
    },
    early_waystones: {
      filterGold: '100+',
      filterAutoUpdatePrice: true,
      filterChancing: 'Off',
      filterRitualOmens: 'Highlight',
      filterDeliriumEmotions: 'Highlight',
      filterBreach: 'Show',
      filterExpedition: 'Show',
      filterRareTier: 'Tier 3–5',
      filterSalvage: '1S/10%+',
      filterWaystoneMin: 5,
      filterWaystoneDynamic: true,
    },
    endgame_mapper: {
      filterGold: '500+',
      filterAutoUpdatePrice: true,
      filterChancing: 'Off',
      filterRitualOmens: 'Highlight',
      filterDeliriumEmotions: 'Highlight',
      filterBreach: 'Show',
      filterExpedition: 'Highlight',
      filterRareTier: 'Tier 4–5',
      filterSalvage: '2S/18%+',
      filterWaystoneMin: 11,
      filterWaystoneDynamic: true,
    },
    uber_juice: {
      filterGold: '1,000+',
      filterAutoUpdatePrice: true,
      filterChancing: 'Top Chase',
      filterRitualOmens: 'Jackpot',
      filterDeliriumEmotions: 'Highlight',
      filterBreach: 'Show',
      filterExpedition: 'Highlight',
      filterRareTier: 'Tier 5',
      filterSalvage: 'Off',
      filterWaystoneMin: 14,
      filterWaystoneDynamic: true,
    },
    ssf_crafter: {
      filterGold: '100+',
      filterAutoUpdatePrice: false,
      filterChancing: 'All Profitable',
      filterRitualOmens: 'Jackpot',
      filterDeliriumEmotions: 'Highlight',
      filterBreach: 'Highlight',
      filterExpedition: 'Highlight',
      filterRareTier: 'Tier 3–5',
      filterSalvage: '1S/10%+',
      filterWaystoneMin: 8,
      filterWaystoneDynamic: true,
    },
  };

  const CHANCING_PREVIEWS = {
    Off: 'Chancing bases disabled — normal bases follow standard strictness',
    'Top Chase': 'Stellar Amulet → Astramentis ~142 div · Heavy Belt → Headhunter ~68 div',
    'All Profitable': 'Stellar Amulet → Astramentis ~142 div · Heavy Belt → Headhunter ~68 div · Sapphire Ring → Dream Fragments ~34 div',
  };

  const DUNGEON_STASH_REGEX_CHIPS = [
    {
      id: 'hc_safe',
      label: 'HC Safe T15',
      regex: '!"max.*res|penetr|recov|regen|leech|extra ch|crit.*hit"',
    },
    {
      id: 'juiced_rarity',
      label: 'Juiced +Rarity',
      regex: '"tier: 1[56]" "rarity.*\\+[7-9]\\d|pack size: \\+[2-9]\\d" !"max.*res|penetr"',
    },
    {
      id: 'salvage_bench',
      label: 'Salvage Bench',
      regex: '"sockets: s|quality: \\+"',
    },
    {
      id: 'omens_cores',
      label: 'Omens & Cores',
      regex: '"omen of|soul core of|distilled"',
    },
    {
      id: 'ms_boots',
      label: '20%+ MS Boots',
      regex: '"(2[05]|3[05])% i.*mov.*spe"',
    },
  ];

  function normalizedExaltPrice(item) {
    if (item.currency === 'div') return Math.round(item.amount * DIV_TO_EX);
    if (item.currency === 'chaos') return Math.round(item.amount * CHAOS_TO_EX);
    return Math.round(item.amount);
  }

  function sortMarketListings(items, sortMode) {
    const copy = items.map((it) => {
      const normEx = normalizedExaltPrice(it);
      const valuePerEx = it.score / Math.max(normEx, 1);
      return Object.assign({}, it, { normEx, valuePerEx });
    });

    copy.sort((a, b) => {
      if (sortMode === 'Best Value') {
        // Prevent whisper-bait outliers from hijacking #1 in Best Value
        if (a.isOutlier !== b.isOutlier) return a.isOutlier ? 1 : -1;
        return b.valuePerEx - a.valuePerEx;
      }
      if (sortMode === 'Score') return b.score - a.score;
      if (sortMode === 'PriceAsc') return a.normEx - b.normEx;
      if (sortMode === 'PriceDesc') return b.normEx - a.normEx;
      if (sortMode === 'DPS') return b.dps - a.dps || b.score - a.score;
      if (sortMode === 'Defense') return b.defense - a.defense || b.score - a.score;
      if (sortMode === 'Newest') return a.ageMinutes - b.ageMinutes;
      return b.valuePerEx - a.valuePerEx;
    });

    return copy;
  }

  /* ---------- Shorthand Search Parser ---------- */

  function parseMarketShorthand(raw) {
    const text = String(raw || '').trim();
    if (!text) return [];
    const low = text.toLowerCase();
    const chips = [];

    if (/\bbelt\b/.test(low)) chips.push({ label: 'Category: Belt', tone: 'accent' });
    else if (/\bboots\b/.test(low)) chips.push({ label: 'Category: Boots', tone: 'accent' });
    else if (/\b(armour|body)\b/.test(low)) chips.push({ label: 'Category: Body Armour', tone: 'accent' });
    else if (/\bbow\b/.test(low)) chips.push({ label: 'Category: Bow', tone: 'accent' });
    else if (/\bamulet\b/.test(low)) chips.push({ label: 'Category: Amulet', tone: 'accent' });

    const lifeM = low.match(/\blife\s*:?\s*(\d+)/);
    if (lifeM) chips.push({ label: `Max Life >= ${lifeM[1]}`, tone: 'good' });

    const resM = low.match(/\bres\s*:?\s*(\d+)/);
    if (resM) chips.push({ label: `Total Ele Res >= ${resM[1]}%`, tone: 'good' });

    const spiritM = low.match(/\bspirit\s*:?\s*(\d+)/);
    if (spiritM) chips.push({ label: `Spirit >= ${spiritM[1]}`, tone: 'good' });

    const msM = low.match(/\bms\s*:?\s*(\d+)/);
    if (msM) chips.push({ label: `Move Speed >= ${msM[1]}%`, tone: 'good' });

    const pdpsM = low.match(/\bpdps\s*:?\s*(\d+)/);
    if (pdpsM) chips.push({ label: `pDPS >= ${pdpsM[1]}`, tone: 'good' });

    const priceM = low.match(/<=\s*(\d+(?:\.\d+)?)\s*(ex|div|chaos|c)\b/);
    if (priceM) {
      const unit = priceM[2] === 'c' ? 'chaos' : priceM[2];
      chips.push({ label: `Max <= ${priceM[1]} ${unit}`, tone: 'warn' });
    }

    if (/!corrupted\b/.test(low)) {
      chips.push({ label: 'NOT Corrupted', tone: 'bad' });
    }

    const ilvlM = low.match(/\bilvl\s*:?\s*(\d+)\+?/);
    if (ilvlM) chips.push({ label: `iLvl ${ilvlM[1]}+`, tone: 'neutral' });

    const maxLvM = low.match(/\bmaxlvl\s*:?\s*(\d+)/);
    if (maxLvM) chips.push({ label: `Max Req Lv ${maxLvM[1]}`, tone: 'neutral' });

    return chips;
  }

  /* ---------- 10-Category PoE2 1.0 Self-Contained Database ---------- */

  const DB_FILTERS = [
    { id: 'all', label: 'All' },
    { id: 'unique', label: 'Uniques' },
    { id: 'gem', label: 'Gems' },
    { id: 'mechanic', label: 'Mechanics' },
    { id: 'socketable', label: 'Socketables' },
    { id: 'crafting', label: 'Crafting' },
    { id: 'passive', label: 'Passives' },
    { id: 'quest', label: 'Quests & Rewards' },
    { id: 'boss', label: 'Bosses & Trials' },
    { id: 'base', label: 'Bases' },
  ];

  const DB_SORT_MODES = [
    { id: 'relevance', label: 'Relevance' },
    { id: 'level', label: 'Level' },
    { id: 'tier', label: 'Tier' },
    { id: 'name', label: 'Name' },
  ];

  const ANOINT_RECIPES = [
    {
      id: 'open_mind',
      notable: 'Open Mind',
      emotions: ['Distilled Greed', 'Distilled Paranoia', 'Distilled Paranoia'],
      stat: '25% increased Mana Regeneration Rate',
      archetype: 'Archmage / Mind Over Matter',
    },
    {
      id: 'stormcharged',
      notable: 'Stormcharged',
      emotions: ['Distilled Fear', 'Distilled Fear', 'Distilled Paranoia'],
      stat: '40% increased Elemental Damage if Critical Hit Recently, +20% Crit Chance',
      archetype: 'Elemental Crit / Stormweaver',
    },
    {
      id: 'acceleration',
      notable: 'Acceleration',
      emotions: ['Distilled Greed', 'Distilled Guilt', 'Distilled Paranoia'],
      stat: '10% increased Skill Speed, 4% increased Movement Speed',
      archetype: 'Attack & Caster Speed',
    },
    {
      id: 'patient_barrier',
      notable: 'Patient Barrier',
      emotions: ['Distilled Paranoia', 'Distilled Fear', 'Distilled Greed'],
      stat: '60% increased Maximum Energy Shield, 20% slower start of ES Recharge',
      archetype: 'Chaos Inoculation / ES Tank',
    },
  ];

  const DB_CATALOG = [
    /* 1. UNIQUES */
    {
      id: 'coming_calamity',
      kind: 'item',
      filterKey: 'unique',
      catBadge: 'Unique',
      tag: 'World drop',
      tagTone: 'good',
      tone: 'orange',
      txtTone: 'unique',
      name: 'The Coming Calamity',
      baseItem: 'Heroic Armour',
      level: 52,
      tier: 2,
      buyable: true,
      aliases: ['calamity'],
      reason: 'Heroic Armour — Grants Lv 14–20 Herald of Ash, Ice & Thunder',
      specsInline: ['Body Armour', 'Heroic Armour', 'Req Lv 52', 'Drop Lv 52+'],
      art: '/renders/icons/wiki_coming_calamity.png',
      defences: 'Armour 257, Evasion 234, Movement -4% (Heroic Armour)',
      grants: [
        'Grants Skill: Level (14–20) Herald of Ash (zero Spirit reservation)',
        'Grants Skill: Level (14–20) Herald of Ice',
        'Grants Skill: Level (14–20) Herald of Thunder',
      ],
      mods: [
        '+(30–40)% to all Elemental Resistances',
        'Enemies in your Presence have no Elemental Resistance against Herald hits',
        'Herald Skills deal (50–100)% increased Damage and Ignite or Electrocute more reliably',
      ],
      whereTitle: 'Where to find — World drop (Area Lv 52+)',
      whereTone: 'good',
      whereLines: [
        'Drops globally from monsters and bosses in Area Level 52+, or via Orb of Chance on a Heroic Armour base.',
      ],
      related: ['herald_of_ash', 'heroic_armour', 'spirit', 'presence'],
    },
    {
      id: 'ingenuity',
      kind: 'item',
      filterKey: 'unique',
      catBadge: 'Unique',
      tag: 'Boss drop',
      tagTone: 'orange',
      tone: 'orange',
      txtTone: 'unique',
      name: 'Ingenuity',
      baseItem: 'Utility Belt',
      level: 64,
      tier: 1,
      buyable: true,
      aliases: ['ring belt'],
      reason: 'Utility Belt — (20–30)% Ring bonuses (The King in the Mists)',
      specsInline: ['Belt', 'Utility Belt', '2 Charm Slots', 'Req Lv 64'],
      art: '/renders/icons/wiki_ingenuity.png',
      defences: 'Utility Belt — 2 Charm Slots, Market approx. 12.5 div',
      grants: [
        '(20–30)% increased bonuses gained from Left Equipped Ring',
        '(20–30)% increased bonuses gained from Right Equipped Ring',
      ],
      mods: [
        '20% of Flask Recovery applied Instantly',
        '(-20 to +20)% increased Charm Charges gained (pairs with Adaptive Catalyst rings)',
      ],
      whereTitle: 'Where to find — Ritual Pinnacle Boss',
      whereTone: 'good',
      whereLines: [
        'Exclusive drop from The King in the Mists inside Crux of Nothingness.',
      ],
      related: ['king_mists', 'utility_belt', 'adaptive_catalyst'],
    },
    {
      id: 'temporalis',
      kind: 'item',
      filterKey: 'unique',
      catBadge: 'Unique',
      tag: 'No-Hit Relic',
      tagTone: 'orange',
      tone: 'orange',
      txtTone: 'unique',
      name: 'Temporalis',
      baseItem: 'Silk Robe',
      level: 64,
      tier: 1,
      buyable: true,
      aliases: ['cooldown robe'],
      reason: 'Silk Robe — -(2–1)s Skill Cooldowns (Trial of the Sekhemas)',
      specsInline: ['Body Armour', 'Silk Robe', 'Energy Shield 184', 'Req Lv 64'],
      icon: 'shield',
      defences: 'Energy Shield 184, 2 Augment Sockets',
      grants: [
        'Skills have -(2–1) seconds to Cooldown (1.0 Conquerors of Wraeclast balance)',
      ],
      mods: [
        '+(100–150) to maximum Energy Shield (premier for Chaos Inoculation)',
        '+(10–20)% to all Elemental Resistances',
        '(15–25)% of Damage taken Recouped as Life and Mana',
      ],
      whereTitle: 'Where to find — Trial of the Sekhemas (1 Honour)',
      whereTone: 'warn',
      whereLines: [
        'Guaranteed drop from Zarokh in Trial of the Sekhemas when completed with The Last Flame Unique Relic (sets Maximum Honour to 1).',
      ],
      related: ['trial_sekhemas', 'honour', 'chaos_inoculation'],
    },
    {
      id: 'megalomaniac',
      kind: 'item',
      filterKey: 'unique',
      catBadge: 'Unique',
      tag: 'Simulacrum',
      tagTone: 'violet',
      tone: 'violet',
      txtTone: 'violet',
      name: 'Megalomaniac',
      baseItem: 'Diamond Jewel',
      level: 60,
      tier: 1,
      buyable: true,
      aliases: ['diamond jewel'],
      reason: 'Diamond Jewel — Allocates 2–3 random Notables (Simulacrum)',
      specsInline: ['Jewel', 'Diamond Jewel', 'Corrupted', 'Wave 15 Drop'],
      icon: 'gem',
      defences: 'Radius: Passives Allocated Without Tree Connection',
      grants: [
        'Allocates 2 to 3 random Notable Passive Skills (such as Open Mind or Patient Barrier)',
      ],
      mods: [
        'Corrupted (cannot be modified with Omen of Whittling or Vaal Orbs)',
      ],
      whereTitle: 'Where to find — Simulacrum Wave 15',
      whereTone: 'good',
      whereLines: [
        'Exclusive pinnacle drop from Kosis & Omniphobia in Simulacrum.',
      ],
      related: ['simulacrum', 'open_mind', 'distilled_greed'],
    },

    /* 2. GEMS & SKILLS */
    {
      id: 'herald_of_ash',
      kind: 'gem',
      filterKey: 'gem',
      catBadge: 'Spirit Gem',
      tag: '30 Spirit',
      tagTone: 'accent',
      tone: 'orange',
      txtTone: 'unique',
      name: 'Herald of Ash',
      level: 26,
      tier: 8,
      buyable: true,
      aliases: ['hoa'],
      reason: 'Uncut Spirit Gem Lv 8+ — Overkill Fire explosion & Ignite',
      specsInline: ['Persistent Buff', '30 Spirit', 'Req Lv 26', 'Attack / Fire'],
      icon: 'gem',
      specs: [
        ['Cut gem', 'Uncut Spirit Gem — Level 8+ (Char Lv 26+)'],
        ['Reservation', '30 Spirit (0 Spirit when granted by The Coming Calamity)'],
        ['Mechanics', 'Overkill ≥ 20% monster threshold triggers AoE Fire blast'],
        ['Tags', 'Persistent, Buff, Attack, AoE, Fire, Herald'],
      ],
      desc: 'While active, Melee or Projectile Attack kills with sufficient Overkill damage detonate the corpse in a fiery burst that inflicts Ignite on nearby enemies.',
      mods: [
        'Explosion inflicts Ignite based on 100% of Overkill Physical and Fire damage',
        'Scales with Presence radius and Fire / Ailment Magnitude modifiers',
      ],
      whereTitle: 'Where to find — Uncut Spirit Gem Lv 8+',
      whereTone: 'accent',
      whereLines: [
        'Engrave from any Uncut Spirit Gem Level 8+, or equip The Coming Calamity on Heroic Armour.',
      ],
      related: ['spirit', 'ignite', 'coming_calamity', 'herald_of_ice', 'herald_of_thunder'],
    },
    {
      id: 'herald_of_ice',
      kind: 'gem',
      filterKey: 'gem',
      catBadge: 'Spirit Gem',
      tag: '30 Spirit',
      tagTone: 'accent',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Herald of Ice',
      level: 26,
      tier: 8,
      buyable: true,
      aliases: ['hoi'],
      reason: 'Uncut Spirit Gem Lv 8+ — Shatter Cold AoE explosion',
      specsInline: ['Persistent Buff', '30 Spirit', 'Req Lv 26', 'Attack / Cold'],
      icon: 'gem',
      specs: [
        ['Cut gem', 'Uncut Spirit Gem — Level 8+ (Char Lv 26+)'],
        ['Reservation', '30 Spirit'],
        ['Trigger', 'Shattering a Frozen enemy with an Attack hit'],
        ['Tags', 'Persistent, Buff, Attack, AoE, Cold, Herald'],
      ],
      desc: 'Shattering Frozen enemies unleashes an icy blast dealing Attack Cold damage to surrounding packs.',
      mods: [
        'Deals Cold Attack explosion damage around shattered monsters',
        'Granted free of Spirit cost by The Coming Calamity',
      ],
      whereTitle: 'Where to find — Uncut Spirit Gem Lv 8+',
      whereTone: 'accent',
      whereLines: ['Engrave from an Uncut Spirit Gem Level 8+ or equip The Coming Calamity.'],
      related: ['spirit', 'coming_calamity', 'herald_of_ash', 'herald_of_thunder'],
    },
    {
      id: 'herald_of_thunder',
      kind: 'gem',
      filterKey: 'gem',
      catBadge: 'Spirit Gem',
      tag: '30 Spirit',
      tagTone: 'accent',
      tone: 'violet',
      txtTone: 'violet',
      name: 'Herald of Thunder',
      level: 26,
      tier: 8,
      buyable: true,
      aliases: ['hot'],
      reason: 'Uncut Spirit Gem Lv 8+ — Lightning bolts after Shock/Electrocute kills',
      specsInline: ['Persistent Buff', '30 Spirit', 'Req Lv 26', 'Attack / Lightning'],
      icon: 'gem',
      specs: [
        ['Cut gem', 'Uncut Spirit Gem — Level 8+ (Char Lv 26+)'],
        ['Reservation', '30 Spirit'],
        ['Trigger', 'Killing a Shocked or Electrocute-afflicted enemy'],
        ['Tags', 'Persistent, Buff, Attack, Lightning, Herald'],
      ],
      desc: 'Killing a Shocked or Electrocuted monster charges you with storm energy, causing subsequent Attack hits to call down Lightning bolts.',
      mods: [
        'Bolts strike targets hit by your Attacks for 6 seconds after kill',
        'Synergizes with Electrocute buildup and Critical Weakness',
      ],
      whereTitle: 'Where to find — Uncut Spirit Gem Lv 8+',
      whereTone: 'accent',
      whereLines: ['Engrave from an Uncut Spirit Gem Level 8+ or equip The Coming Calamity.'],
      related: ['spirit', 'electrocute', 'coming_calamity', 'herald_of_ash'],
    },
    {
      id: 'hammer_gods',
      kind: 'gem',
      filterKey: 'gem',
      catBadge: 'Skill Gem',
      tag: 'Gemcutting',
      tagTone: 'good',
      tone: 'good',
      txtTone: 'good',
      name: 'Hammer of the Gods',
      level: 52,
      tier: 13,
      buyable: true,
      aliases: ['hotg'],
      reason: 'Uncut Skill Gem Lv 13+ — 580% Slam consuming Max Glory',
      specsInline: ['Skill Gem', 'Strength', 'Req Lv 52', 'Payoff / Slam'],
      art: '/renders/icons/wiki_hotg.png',
      specs: [
        ['Cut gem', 'Uncut Skill Gem — Level 13+'],
        ['Level', 'Min Gem Lv 13, Char Lv 52+, Max Lv 20'],
        ['Mechanics', 'Consumes 100% Glory built via Heavy Stun'],
        ['Requires', 'One Hand Mace or Two Hand Mace'],
      ],
      desc: 'Manifest a massive celestial hammer that slams the ground after a short delay, dealing immense Physical Attack damage and massive Ignite potential.',
      mods: [
        'Attack Damage: 580% of base weapon damage',
        'Requires Maximum Glory accumulated by inflicting Heavy Stun on bosses and rares',
        '+200% damage against enemies with Fully Broken Armour from Armour Break',
      ],
      whereTitle: 'Where to find — Gemcutting',
      whereTone: 'accent',
      whereLines: [
        'Cut from an Uncut Skill Gem Level 13+ (Character Level 52+).',
      ],
      related: ['glory', 'heavy_stun', 'armour_break', 'ignite'],
    },
    {
      id: 'decompose',
      kind: 'gem',
      filterKey: 'gem',
      catBadge: 'Granted',
      tag: 'Granted',
      tagTone: 'warn',
      tone: 'violet',
      txtTone: 'violet',
      name: 'Decompose',
      level: 22,
      tier: 7,
      buyable: true,
      aliases: ['corpsewade'],
      reason: 'Corpsewade Unique Boots — Corpse Poison gas clouds on step',
      specsInline: ['Granted Skill', 'Chaos', 'Triggered on step'],
      art: '/renders/icons/wiki_decompose.png',
      specs: [
        ['Source', 'Granted by Corpsewade (Unique Boots)'],
        ['Mechanics', 'Triggers automatically while walking over corpses'],
        ['Damage', 'Chaos Poison cloud scaling with Corpse Maximum Life'],
      ],
      desc: 'Detonates nearby corpses underfoot into lingering toxic gas clouds that inflict Poison on enemies.',
      mods: [
        'Inflicts Poison dealing Chaos Damage based on 10% of Corpse Maximum Life',
        'Toxic clouds detonate in a fiery blast when hit by Ignite skills',
      ],
      whereTitle: 'Where to find — Granted by item',
      whereTone: 'warn',
      whereLines: [
        'Cannot be cut from an Uncut Gem. Equip Corpsewade Unique Boots to gain Decompose.',
      ],
      related: ['poison', 'ignite'],
    },

    /* 3. MECHANICS GLOSSARY (PoE2 1.0 Verified — Zero PoE1 Rules) */
    {
      id: 'heavy_stun',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'PoE2 Core',
      tagTone: 'accent',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Heavy Stun',
      level: 1,
      tier: 1,
      buyable: false,
      aliases: ['Heavy Stuns', 'Heavy Stunned', 'Crushing Blow'],
      reason: '100% Stun Bar -> 3s incapacitation, Crushing Blow & Glory',
      specsInline: ['Mechanic', 'Stun Bar 100%', '3s Incapacitate', 'Builds Glory'],
      icon: 'bookOpen',
      specs: [
        ['Buildup', 'Every Hit adds Stun buildup; Physical & Melee gain +50% bonus'],
        ['Threshold', 'Reaching 100% triggers Heavy Stun for 3s (2s on Pinnacle Bosses)'],
        ['Crushing Blow', 'Instantly triggers Heavy Stun on primed enemies (>=40–80% bar)'],
      ],
      desc: 'In Path of Exile 2, monsters accumulate a visible Stun Bar below their life bar. Filling it triggers Heavy Stun, completely interrupting boss actions and opening payoff windows.',
      mods: [
        'Heavy Stunned enemies cannot act and count as Immobilized',
        'Inflicting Heavy Stun generates Glory for payoff skills like Hammer of the Gods',
        'Many Warbringer and Mace passives trigger Armour Break upon Heavy Stun',
      ],
      whereTitle: 'Player defense against Heavy Stun',
      whereTone: 'warn',
      whereLines: [
        'Scale Stun Threshold from Maximum Life, Energy Shield passives, Linen Belt mods, or Venom Crypts Draught (+25% Stun Threshold).',
      ],
      related: ['glory', 'armour_break', 'hammer_gods', 'venom_reward'],
    },
    {
      id: 'spirit',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'Resource',
      tagTone: 'good',
      tone: 'good',
      txtTone: 'good',
      name: 'Spirit',
      level: 1,
      tier: 1,
      buyable: false,
      aliases: ['Maximum Spirit'],
      reason: 'Persistent reservation pool (+100 permanent from campaign)',
      specsInline: ['Mechanic', '0 Base + 100 Campaign', 'Heralds & Minions'],
      icon: 'bookOpen',
      specs: [
        ['Campaign total', '+100 permanent Spirit (Act 1 +30, Act 3 +30, Cruel/Act 6 +40)'],
        ['Reserved by', 'Herald of Ash (30), Meta Gems (60), Persistent Minions, Auras'],
        ['Gear sources', 'Sceptres (100 base), Solar Amulets, Body Armours, Soul Core of Azcapa'],
      ],
      desc: 'Spirit replaces PoE1 Mana reservation for persistent buffs, Heralds, Meta triggers, and permanent Minions, leaving your Mana globe dedicated to active skill costs and Mind Over Matter.',
      mods: [
        'Act 1 Ominous Altars (The King in the Mists): +30 Maximum Spirit',
        'Act 3 Azak Bog (Ignagduk, the Bog Witch): +30 Maximum Spirit',
        'Golden Tomb / Interlude Boss: +40 Maximum Spirit (100 total permanent)',
      ],
      whereTitle: 'Equipment & Socketable Spirit scaling',
      whereTone: 'good',
      whereLines: [
        'Socket Soul Core of Azcapa in Martial Weapons (+15 Spirit) or wear The Coming Calamity for 0-Spirit Heralds.',
      ],
      related: ['ominous_altars', 'herald_of_ash', 'soul_core_azcapa', 'coming_calamity'],
    },
    {
      id: 'armour_break',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'Debuff',
      tagTone: 'warn',
      tone: 'warn',
      txtTone: 'warn',
      name: 'Armour Break',
      level: 1,
      tier: 1,
      buyable: false,
      aliases: ['Fully Broken Armour', 'Broken Armour'],
      reason: '12s Armour shred; Fully Broken Armour adds +20% Phys Damage taken',
      specsInline: ['Mechanic', '12s Duration', 'Fully Broken: +20% Phys Taken'],
      icon: 'bookOpen',
      specs: [
        ['Duration', '12 seconds, refreshed each time additional Armour is broken'],
        ['Fully Broken', 'Enemy Armour hits 0 AND enemy takes 20% increased Physical Hit Damage'],
        ['Payoffs', 'Consumed by Sunder, High Velocity Rounds, or Hammer of the Gods'],
      ],
      desc: 'Armour Break strips flat Armour from monsters per hit. Once stripped to zero, the monster enters Fully Broken Armour, multiplying Physical hit damage across your entire party.',
      mods: [
        'Fully Broken Armour grants 20% increased Physical Damage taken from all Hits',
        'Stacks multiplicatively with Heavy Stun payoff multipliers',
      ],
      whereTitle: 'Waystone hazard note',
      whereTone: 'bad',
      whereLines: [
        'Monsters Break Armour on Hit waystone mods strip player physical mitigation rapidly on Melee builds.',
      ],
      related: ['heavy_stun', 'hammer_gods', 'iron_rune'],
    },
    {
      id: 'presence',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: '4m Radius',
      tagTone: 'accent',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Presence',
      level: 1,
      tier: 2,
      buyable: false,
      aliases: ['In your Presence'],
      reason: '4-metre base radius governing Sceptre auras, allies & debuffs',
      specsInline: ['Mechanic', '4.0m Base Radius', 'Scales with Presence Area'],
      icon: 'bookOpen',
      specs: [
        ['Base radius', '4 metres around character (tighter than PoE1 6m "Nearby")'],
        ['Applies to', 'Sceptre Ally buffs, Minion command auras, The Coming Calamity res ignore'],
        ['Scaling', 'Increased Presence Area of Effect on Sceptres, Jewels & Passives'],
      ],
      desc: 'Presence is Path of Exile 2’s unified radius keyword (4m base). Any modifier stating "Allies in your Presence" or "Enemies in your Presence" uses your exact Presence circle.',
      mods: [
        'Allies in your Presence modifiers do not affect yourself unless explicitly stated',
        'Increased Area of Effect of Skills does not scale Presence unless it specifies Presence Area',
      ],
      whereTitle: 'Trade search tip',
      whereTone: 'accent',
      whereLines: [
        'Filter Sceptres and Utility Belt mods by Presence resist or Spirit to buff minions and co-op allies.',
      ],
      related: ['spirit', 'coming_calamity', 'utility_belt'],
    },
    {
      id: 'ignite',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'Ailment',
      tagTone: 'orange',
      tone: 'orange',
      txtTone: 'unique',
      name: 'Ignite',
      level: 1,
      tier: 1,
      buyable: false,
      aliases: ['Ignited', 'Flammability'],
      reason: 'Flammability buildup -> 4s Fire DoT (20% base hit Fire dmg/sec)',
      specsInline: ['Elemental Ailment', '4s Base Duration', '20% Hit Fire/sec'],
      icon: 'bookOpen',
      specs: [
        ['Application', 'Flammability buildup proportional to Fire Hit vs Ailment Threshold'],
        ['Base damage', '20% of the inflicting Hit’s Fire damage per second for 4 seconds'],
        ['Scaling', 'Ignite Magnitude (replaces PoE1 DoT Multiplier), Enemy Fire Res'],
      ],
      desc: 'PoE2 replaces flat PoE1 Ignite chance with Flammability buildup: larger single Fire hits (like Hammer of the Gods or Herald of Ash overkill blasts) reliably cross the monster Ailment Threshold.',
      mods: [
        'Ignite Magnitude directly multiplies the 20%/sec burn rate',
        'Burning Ground on Waystones inflicts continuous Ignite that blocks Energy Shield Recharge on Chaos Inoculation',
      ],
      whereTitle: 'Key synergies',
      whereTone: 'good',
      whereLines: [
        'Herald of Ash, Hammer of the Gods, and Decompose gas cloud detonations.',
      ],
      related: ['herald_of_ash', 'hammer_gods', 'decompose', 'chaos_inoculation'],
    },
    {
      id: 'glory',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'Payoff',
      tagTone: 'warn',
      tone: 'warn',
      txtTone: 'warn',
      name: 'Glory',
      level: 1,
      tier: 2,
      buyable: false,
      aliases: ['Maximum Glory'],
      reason: 'Ultimate skill charge earned via Heavy Stun, Freeze & Electrocute',
      specsInline: ['Mechanic', '0–100% Charge', 'Payoff Resource'],
      icon: 'bookOpen',
      specs: [
        ['Generated by', 'Inflicting Heavy Stun, Freeze, Pin, or Electrocute on monsters'],
        ['Consumed by', 'Hammer of the Gods, Ancestral Cry, Spear of Solaris'],
      ],
      desc: 'Glory replaces flat cooldown timers on PoE2 signature ultimate skills: you fill your Glory ring through active combat crowd-control and spend 100% Glory for massive burst payoffs.',
      mods: ['Bosses yield bonus Glory when Heavy Stunned or Electrocuted'],
      whereTitle: 'Related skills',
      whereTone: 'accent',
      whereLines: ['Required to unleash Hammer of the Gods.'],
      related: ['heavy_stun', 'electrocute', 'hammer_gods'],
    },
    {
      id: 'honour',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'Sekhemas',
      tagTone: 'warn',
      tone: 'warn',
      txtTone: 'warn',
      name: 'Honour',
      level: 22,
      tier: 2,
      buyable: false,
      aliases: ['Honour Resistance'],
      reason: 'Trial of the Sekhemas Life + ES buffer (75% Honour Res cap)',
      specsInline: ['Mechanic', 'Pool = Max Life + ES', 'Cap 75% Honour Res'],
      icon: 'shield',
      specs: [
        ['Max Honour', 'Scales 1:1 with Maximum Life + Maximum Energy Shield'],
        ['Mitigation', 'Armour, Evasion/Deflection, Resists + up to 75% Honour Resistance'],
        ['Chaos Inoculation', 'CI builds have 1 Life + full ES pool; cap Honour Res via Relics'],
      ],
      desc: 'In Trial of the Sekhemas, every hit taken also subtracts from your Honour bar. Reaching 0 Honour ends the Trial immediately even if your Life or Energy Shield remains full.',
      mods: [
        'Stack Honour Resistance on Sekhemas Relics to reach the 75% mitigation cap',
        'The Last Flame Unique Relic sets Max Honour to 1 to unlock Temporalis',
      ],
      whereTitle: 'Stash regex tip',
      whereTone: 'good',
      whereLines: ['Use Database › Inspect › Sekhemas Relics regex to filter 75% Honour Res relics.'],
      related: ['trial_sekhemas', 'temporalis', 'chaos_inoculation'],
    },
    {
      id: 'deflection',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'Defense',
      tagTone: 'good',
      tone: 'good',
      txtTone: 'good',
      name: 'Deflection',
      level: 1,
      tier: 2,
      buyable: false,
      aliases: ['Deflect'],
      reason: '40% base hit damage mitigation derived from Evasion (works on AoE)',
      specsInline: ['Mechanic', '40% Base Mitigation', 'Derived from Evasion'],
      icon: 'shield',
      specs: [
        ['Base mitigation', 'Deflected Hits deal 40% less Damage (works against Attacks, Spells & AoE)'],
        ['Scaling', 'Deflection Rating scales directly from Evasion Rating & Dexterity gear'],
      ],
      desc: 'Deflection smooths Evasion entropy in Path of Exile 2 (replacing legacy Acrobatics penalties), mitigating 40% of hit damage even on unavoidable area slams.',
      mods: ['Pairs with Heroic Armour or Expert Dualstring Bow Evasion/Crit builds'],
      whereTitle: 'Build synergy',
      whereTone: 'good',
      whereLines: ['Core defensive layer for Amazon and Evasion/ES rangers.'],
      related: ['amazon', 'heroic_armour', 'expert_dualstring_bow'],
    },
    {
      id: 'electrocute',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'Ailment',
      tagTone: 'violet',
      tone: 'violet',
      txtTone: 'violet',
      name: 'Electrocute',
      level: 1,
      tier: 2,
      buyable: false,
      aliases: ['Electrocuted'],
      reason: '5s Lightning immobilization interrupting bosses & building Glory',
      specsInline: ['Lightning Ailment', '5s Immobilize', 'Builds Glory'],
      icon: 'bookOpen',
      specs: [
        ['Duration', '5 seconds full action lock (counts as Immobilized)'],
        ['Triggers', 'Lightning skills with Electrocute Support, Kitoko’s Current, Herald chains'],
      ],
      desc: 'Electrocute builds separately from Shock: at 100% buildup the target is stunned in electric arcs for 5 seconds, triggering Herald of Thunder and generating Glory.',
      mods: ['Counts as Immobilized for +50% Heavy Stun buildup and Frenzy generation'],
      whereTitle: 'Related entries',
      whereTone: 'accent',
      whereLines: ['Triggers Herald of Thunder storm bolts on kill.'],
      related: ['herald_of_thunder', 'glory', 'heavy_stun'],
    },
    {
      id: 'poison',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'Ailment',
      tagTone: 'good',
      tone: 'good',
      txtTone: 'good',
      name: 'Poison',
      level: 1,
      tier: 2,
      buyable: false,
      aliases: ['Poisons', 'Poisoned'],
      reason: '2s Chaos DoT (20% Phys+Chaos hit/sec, 1-stack base cap in PoE2)',
      specsInline: ['Chaos Ailment', '2s Base Duration', '1-Stack Base Cap'],
      icon: 'flask',
      specs: [
        ['Base damage', '20% of combined Physical + Chaos Hit damage per second for 2s'],
        ['Stack cap', '1 active Poison stack by default (raise via Passives & Comorbidity)'],
        ['Immunity', 'Chaos Inoculation grants 100% immunity to Poison and Chaos Damage'],
      ],
      desc: 'Unlike PoE1 infinite stacking, PoE2 Poison defaults to 1 potent stack (up to 4–8 with investment), rewarding large single hits or Decompose corpse clouds.',
      mods: ['Bypassed Energy Shield on players unless using Chaos Inoculation'],
      whereTitle: 'Waystone interaction',
      whereTone: 'good',
      whereLines: ['Monsters Poison on Hit waystones are 100% free on Chaos Inoculation builds.'],
      related: ['chaos_inoculation', 'decompose'],
    },
    {
      id: 'critical_weakness',
      kind: 'mechanic',
      filterKey: 'mechanic',
      catBadge: 'Mechanic',
      tag: 'Crit Debuff',
      tagTone: 'bad',
      tone: 'bad',
      txtTone: 'bad',
      name: 'Critical Weakness',
      level: 1,
      tier: 2,
      buyable: false,
      aliases: [],
      reason: '+0.5% flat base Critical Hit Chance per stack against target',
      specsInline: ['Mechanic', '+0.5% Base Crit / Stack', 'Up to 10 Stacks'],
      icon: 'bookOpen',
      specs: [
        ['Per stack', '+0.5% added directly to base weapon/spell Critical Hit Chance'],
        ['Danger', 'Monster Critical Weakness + Waystone Crit creates One-Shot Triangle'],
      ],
      desc: 'Critical Weakness adds flat base Critical Hit Chance before all increased Critical Chance multipliers, dramatically amplifying Amazon and Stormcharged crit scaling — and making Monster Crit Waystones lethal.',
      mods: ['Up to +5.0% flat base Critical Hit Chance at 10 stacks'],
      whereTitle: 'Waystone safety check',
      whereTone: 'bad',
      whereLines: ['Inspect Waystones in Database › Inspect for One-Shot Triangle crit combos.'],
      related: ['amazon', 'open_mind'],
    },

    /* 4. SOCKETABLES (Runes & Vaal Soul Cores — Weapon vs Wand/Staff vs Armour) */
    {
      id: 'soul_core_azcapa',
      kind: 'socketable',
      filterKey: 'socketable',
      catBadge: 'Soul Core',
      tag: '+15 Spirit / +10% IIR',
      tagTone: 'good',
      tone: 'good',
      txtTone: 'good',
      name: 'Soul Core of Azcapa',
      level: 45,
      tier: 1,
      buyable: true,
      aliases: ['Azcapa'],
      reason: 'Martial Weapon: +15 to Spirit | Armour: +10% Item Rarity',
      specsInline: ['Socketable Augment', 'Vaal Soul Core', 'Req Lv 45', 'Replaceable'],
      icon: 'gem',
      slotStats: [
        ['Martial Weapon', '+15 to Spirit'],
        ['Armour / Shield', '10% increased Rarity of Items found'],
      ],
      mods: [
        'Can be replaced in equipment sockets in PoE2 1.0+ without destroying the base item',
        '3-to-1 upgradeable at the Molten Vault Reforging Bench',
      ],
      whereTitle: 'Where to find — Trial of Chaos (Temple of Chaos)',
      whereTone: 'good',
      whereLines: [
        'Drops from Ultimatum encounters and Trialmaster rewards in the Temple of Chaos.',
      ],
      related: ['spirit', 'molten_vault_bench', 'iron_rune'],
    },
    {
      id: 'iron_rune',
      kind: 'socketable',
      filterKey: 'socketable',
      catBadge: 'Rune',
      tag: 'Phys / Spell / Def',
      tagTone: 'accent',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Greater Iron Rune',
      level: 45,
      tier: 2,
      buyable: true,
      aliases: ['Iron Rune', 'Perfect Iron Rune'],
      reason: 'Weapon: 18% Phys | Wand/Staff: 25% Spell | Armour: 18% AR/EV/ES',
      specsInline: ['Socketable Rune', 'Req Lv 45', 'Lesser / Normal / Greater / Perfect'],
      icon: 'gem',
      slotStats: [
        ['Martial Weapon', '18% increased Physical Damage (local weapon multiplier)'],
        ['Wand or Staff', '25% increased Spell Damage'],
        ['Armour', '18% increased Armour, Evasion and Energy Shield (local defense)'],
      ],
      mods: [
        'Multiplies local weapon pDPS on Expert Dualstring Bow or local defenses on Heroic Armour',
        'Reforge 3 Greater Runes at the Reforging Bench via Treasures of Utzaal',
      ],
      whereTitle: 'Where to find — Global Drop (Area Lv 45+)',
      whereTone: 'accent',
      whereLines: ['World drop across late campaign and Endgame Waystones; tradeable on Currency Exchange.'],
      related: ['expert_dualstring_bow', 'heroic_armour', 'molten_vault_bench'],
    },

    /* 5. CRAFTING & CURRENCY (Currency, Distilled/Liquid Emotions, 3-Emotion Anoints, Omens, Catalysts) */
    {
      id: 'divine_orb',
      kind: 'crafting',
      filterKey: 'crafting',
      catBadge: 'Currency',
      tag: 'Core Benchmark',
      tagTone: 'orange',
      tone: 'orange',
      txtTone: 'unique',
      name: 'Divine Orb',
      level: 35,
      tier: 1,
      buyable: true,
      smartPrice: '327 ex',
      aliases: ['Divine'],
      reason: 'Core High-Tier Currency — Rerolls explicit modifier numeric values (1 div ≈ 327 ex)',
      specsInline: ['Stackable Currency', 'Stack 10', 'Currency Exchange', '1 div ≈ 327 ex'],
      icon: 'gem',
      specs: [
        ['Effect', 'Randomises the numeric values of random modifiers on an item within their affix tiers'],
        ['Exchange rate', '1 Divine Orb ≈ 24.4 Chaos Orbs ≈ 327 Exalted Orbs'],
      ],
      mods: [
        'Primary high-value trade benchmark for pinnacle Uniques (Ingenuity, Temporalis, Megalomaniac) and T1 gear',
        'Does not change modifier tiers — combine with Omen of Whittling first to finish affix tiers',
      ],
      whereTitle: 'Where to find — Global World Drop & Currency Exchange',
      whereTone: 'good',
      whereLines: ['Drops globally from monsters, chests, and Endgame Waystones; instant ratio swap via Alva Currency Exchange.'],
      related: ['omen_whittling', 'ingenuity', 'temporalis'],
    },
    {
      id: 'distilled_greed',
      kind: 'crafting',
      filterKey: 'crafting',
      catBadge: 'Emotion',
      tag: 'Anoint & Delirium',
      tagTone: 'warn',
      tone: 'warn',
      txtTone: 'warn',
      name: 'Distilled Greed',
      level: 65,
      tier: 3,
      buyable: true,
      aliases: ['Liquid Greed'],
      reason: 'Tier 3 Delirium Emotion — Waystone +8% Rarity & Open Mind Anoint',
      specsInline: ['Delirium Crafting', 'Tier 3 Emotion', 'Stack 10', 'Currency Exchange'],
      icon: 'flask',
      specs: [
        ['Waystone Instil', '+8% increased Rarity of Items found (+Delirium fog reward layer)'],
        ['Amulet Anoint', 'Combine 3 ordered Emotions (e.g. Greed + Paranoia + Paranoia -> Open Mind)'],
        ['Reforging', '3× Distilled Greed -> 1× Distilled Paranoia at Reforging Bench'],
      ],
      mods: [
        'Used in Open Mind, Acceleration, and Patient Barrier 3-Emotion Amulet Anoints',
        'Drops from Delirium Mirrors and Simulacrum waves',
      ],
      whereTitle: 'Where to find — Delirium & Simulacrum',
      whereTone: 'good',
      whereLines: ['Farm Delirium Precursor Tablets or Simulacrum (Kosis & Omniphobia).'],
      related: ['open_mind', 'distilled_paranoia', 'simulacrum', 'molten_vault_bench'],
    },
    {
      id: 'distilled_paranoia',
      kind: 'crafting',
      filterKey: 'crafting',
      catBadge: 'Emotion',
      tag: 'Anoint & Delirium',
      tagTone: 'warn',
      tone: 'warn',
      txtTone: 'warn',
      name: 'Distilled Paranoia',
      level: 68,
      tier: 5,
      buyable: true,
      aliases: ['Distilled Fear', 'Distilled Guilt'],
      reason: 'Tier 5 Delirium Emotion — Waystone +Rare Monsters & Top Anoints',
      specsInline: ['Delirium Crafting', 'Tier 5 Emotion', 'Currency Exchange'],
      icon: 'flask',
      specs: [
        ['Waystone Instil', '+12% increased number of Rare Monsters (+Delirium density)'],
        ['Amulet Anoint', 'Core ingredient in Open Mind, Stormcharged, and Patient Barrier'],
      ],
      mods: ['Strict Decanter order determines the allocated Notable Passive on Amulets'],
      whereTitle: 'Where to find — Delirium & Simulacrum',
      whereTone: 'good',
      whereLines: ['Drops in T10+ Delirium maps and Simulacrum; upgradeable 3:1 from Distilled Greed.'],
      related: ['distilled_greed', 'open_mind', 'simulacrum'],
    },
    {
      id: 'open_mind',
      kind: 'crafting',
      filterKey: 'crafting',
      catBadge: 'Anoint',
      tag: '3-Emotion Recipe',
      tagTone: 'violet',
      tone: 'violet',
      txtTone: 'violet',
      name: 'Open Mind',
      level: 65,
      tier: 2,
      buyable: false,
      aliases: ['Stormcharged', 'Patient Barrier', 'Acceleration'],
      reason: 'Amulet Anoint: Greed -> Paranoia -> Paranoia (+25% Mana Regen)',
      specsInline: ['Amulet Instilment', 'Strict 3-Emotion Order', 'Mana & MoM'],
      icon: 'award',
      anointOrder: ['Distilled Greed', 'Distilled Paranoia', 'Distilled Paranoia'],
      specs: [
        ['Allocated stat', '25% increased Mana Regeneration Rate'],
        ['Best builds', 'Mind Over Matter, Archmage casters, high-cost Attack builds'],
      ],
      mods: [
        'Place Amulet + [1] Distilled Greed, [2] Distilled Paranoia, [3] Distilled Paranoia into the Instilling window',
        'Can also roll randomly on Megalomaniac Diamond Jewels from Simulacrum',
      ],
      whereTitle: 'Ingredient shopping',
      whereTone: 'accent',
      whereLines: ['Click Distilled Greed or Distilled Paranoia above to inspect or buy on Currency Exchange.'],
      related: ['distilled_greed', 'distilled_paranoia', 'mind_over_matter', 'megalomaniac'],
    },
    {
      id: 'omen_whittling',
      kind: 'crafting',
      filterKey: 'crafting',
      catBadge: 'Omen',
      tag: 'Deterministic',
      tagTone: 'orange',
      tone: 'orange',
      txtTone: 'unique',
      name: 'Omen of Whittling',
      level: 70,
      tier: 1,
      buyable: true,
      aliases: ['Whittling'],
      reason: 'Ritual Omen — Next Chaos Orb removes the lowest-level modifier',
      specsInline: ['Ritual Omen', 'Right-Click Activate', 'Endgame Crafting'],
      icon: 'scrollText',
      specs: [
        ['Trigger', 'Consumed automatically on your next Chaos Orb while active in inventory'],
        ['Effect', 'Deterministically rerolls the lowest-iLvl affix while protecting P1/S1 T1 mods'],
      ],
      mods: [
        'Safely cleans low-tier dead rolls off P1/S1 Linen Belt, Utility Belt, or Expert Dualstring Bow crafts',
        'Max 1 Omen consumed per currency action',
      ],
      whereTitle: 'Where to find — High-Tier Ritual Favours',
      whereTone: 'good',
      whereLines: ['Appears in T14+ Ritual Tribute windows alongside The King in the Mists invitations.'],
      related: ['king_mists', 'linen_belt', 'expert_dualstring_bow'],
    },
    {
      id: 'adaptive_catalyst',
      kind: 'crafting',
      filterKey: 'crafting',
      catBadge: 'Catalyst',
      tag: 'Breach Quality',
      tagTone: 'accent',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Adaptive Catalyst',
      level: 60,
      tier: 2,
      buyable: true,
      aliases: ['Attribute Catalyst'],
      reason: 'Breach Catalyst — +20% Attribute Quality on Rings & Amulets',
      specsInline: ['Breach Crafting', 'Max +20% Quality', 'Rings & Amulets'],
      icon: 'flask',
      specs: [
        ['Effect', 'Adds Attribute Quality magnifying Strength, Dexterity, and Intelligence modifiers'],
        ['Synergy', 'Multiplied further by Ingenuity (20–30)% Ring bonus scaling'],
      ],
      mods: ['Replaces PoE1 Intrinsic Catalyst naming in Path of Exile 2'],
      whereTitle: 'Where to find — Endgame Breach Encounters',
      whereTone: 'good',
      whereLines: ['Drops from Breach hands, Breachstones, and Xesht pinnacle domain.'],
      related: ['ingenuity', 'open_mind'],
    },

    /* 6. PASSIVES (Keystones & Ascendancies) */
    {
      id: 'chaos_inoculation',
      kind: 'mechanic',
      filterKey: 'passive',
      catBadge: 'Keystone',
      tag: 'Passive Keystone',
      tagTone: 'violet',
      tone: 'violet',
      txtTone: 'violet',
      name: 'Chaos Inoculation',
      level: 1,
      tier: 1,
      buyable: false,
      aliases: ['ci'],
      reason: 'Max Life becomes 1; Immune to Chaos Damage, Bleed & Poison',
      specsInline: ['Keystone Passive', 'Acronym: CI', 'Top-Right Tree'],
      icon: 'shield',
      specs: [
        ['Upside', '100% Immune to Chaos Damage, Poison, and Bleed (ES blocks Physical Bleed too)'],
        ['Downside', 'Maximum Life becomes 1; Eternal Youth / Life Flasks cannot heal ES directly'],
        ['Anoint pair', 'Patient Barrier (+60% Max ES via Distilled Paranoia + Fear + Greed)'],
      ],
      desc: 'Chaos Inoculation turns Pure Energy Shield into your sole hit pool while completely nullifying Chaos, Poison, and Bleed threats across Endgame maps and Simulacrum.',
      mods: [
        'Extra Chaos Damage and Monsters Poison on Hit Waystones become 100% free juice mods',
        'Watch out for Burning Ground (Ignite) interrupting Energy Shield Recharge',
      ],
      whereTitle: 'Waystone safety integration',
      whereTone: 'good',
      whereLines: ['Select the CI archetype in Database › Inspect to re-grade Chaos Waystones as Free.'],
      related: ['poison', 'ignite', 'honour', 'temporalis', 'open_mind'],
    },
    {
      id: 'mind_over_matter',
      kind: 'mechanic',
      filterKey: 'passive',
      catBadge: 'Keystone',
      tag: 'Passive Keystone',
      tagTone: 'accent',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Mind Over Matter',
      level: 1,
      tier: 1,
      buyable: false,
      aliases: ['mom'],
      reason: 'All Damage taken from Mana before Life; 50% less Mana Recovery Rate',
      specsInline: ['Keystone Passive', 'Acronym: MoM', '100% Mana Buffer in PoE2'],
      icon: 'shield',
      specs: [
        ['PoE2 1.0 rule', '100% of Damage is taken from Mana before Life (not PoE1 30–40%)'],
        ['Penalty', '50% less Mana Recovery Rate — offset with Open Mind & Linen Belt'],
      ],
      desc: 'In Path of Exile 2, Mind Over Matter routes 100% of incoming damage to your Mana pool before Life while imposing 50% less Mana Recovery Rate, making Spirit vital so reservations never shrink your Mana EHP.',
      mods: [
        'Keep Spirit skills on your separate Spirit pool so 100% of Mana remains unreserved',
        'Avoid "50% less Recovery Rate" Waystones — they trigger Sustain Collapse on MoM',
      ],
      whereTitle: 'Recommended gear & anoint',
      whereTone: 'accent',
      whereLines: ['Pair Linen Belt (Mana Flask Recovery) with Open Mind 3-Emotion Anoint.'],
      related: ['open_mind', 'linen_belt', 'spirit'],
    },
    {
      id: 'amazon',
      kind: 'mechanic',
      filterKey: 'passive',
      catBadge: 'Ascendancy',
      tag: 'Huntress Class',
      tagTone: 'good',
      tone: 'good',
      txtTone: 'good',
      name: 'Amazon',
      level: 22,
      tier: 1,
      buyable: false,
      aliases: ['Huntress', 'Critical Strike'],
      reason: 'Huntress Ascendancy — Excess Accuracy -> Crit Chance & Open Weakness',
      specsInline: ['Ascendancy', 'Base: Huntress', 'Sekhemas / Chaos Trial'],
      icon: 'award',
      specs: [
        ['Critical Strike', '25% of Accuracy Rating above 100% Hit Chance added to Base Crit'],
        ['Predatory Instinct', 'Reveals Open Weakness on Rare & Unique Bosses for +50% More Damage'],
        ['Defense', 'Stalking Panther doubles Evasion & Deflection scaling from body/gloves/boots'],
      ],
      desc: 'Amazon specializes in pinpoint Projectile & Spear/Bow precision, turning Accuracy Rating and Critical Weakness into near-100% Critical Hit Chance with Expert Dualstring Bow.',
      mods: ['Unlocked via Trial of the Sekhemas or Trial of Chaos (8 Ascendancy Points)'],
      whereTitle: 'Ascendancy unlock',
      whereTone: 'good',
      whereLines: ['Complete Trial of the Sekhemas (Act 2) or Temple of Chaos (Act 3).'],
      related: ['expert_dualstring_bow', 'deflection', 'critical_weakness', 'trial_sekhemas'],
    },

    /* 7. QUESTS & PERMANENT REWARDS */
    {
      id: 'ominous_altars',
      kind: 'quest',
      filterKey: 'quest',
      catBadge: 'Quest',
      tag: '+30 Spirit',
      tagTone: 'good',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Ominous Altars',
      level: 11,
      tier: 1,
      buyable: false,
      aliases: ['Freythorn Spirit', 'Gembloom Skull'],
      reason: 'Act 1 Freythorn — Permanent +30 Maximum Spirit',
      specsInline: ['Act 1', 'Permanent Reward', 'Freythorn'],
      icon: 'scrollText',
      specs: [
        ['Quest giver', 'Finn (Clearfell Encampment / Freythorn)'],
        ['Location', 'Freythorn via Hunting Grounds'],
        ['Quest item', 'Gembloom Skull (+30 permanent Spirit)'],
      ],
      rewardTitle: 'Permanent reward — +30 Maximum Spirit',
      rewardLines: [
        'Consume the Gembloom Skull from your inventory for permanent +30 Spirit (unlocks your first Herald of Ash immediately).',
      ],
      steps: [
        'Enter Freythorn from Hunting Grounds and speak with Finn',
        'Activate and clear all three Ritual Altars across the forest',
        'Defeat The King in the Mists (campaign encounter) at the final altar',
        'Consume Gembloom Skull in inventory for permanent +30 Spirit',
      ],
      related: ['spirit', 'herald_of_ash', 'king_mists'],
    },
    {
      id: 'venom_reward',
      kind: 'reward',
      filterKey: 'quest',
      catBadge: 'Reward',
      tag: 'Irreversible',
      tagTone: 'warn',
      tone: 'warn',
      txtTone: 'warn',
      name: 'Venom Crypts Draught',
      level: 35,
      tier: 1,
      buyable: false,
      aliases: ['Servi', 'Venom Draught'],
      reason: 'Act 3 permanent choice — Stun Threshold, Elemental Ailment, or Chaos Res / Mana',
      specsInline: ['Act 3', 'Venom Crypts', 'NPC: Servi (Irreversible)'],
      icon: 'award',
      specs: [
        ['Turn-in NPC', 'Servi (Ziggurat Encampment)'],
        ['Zone', 'Venom Crypts via Jungle Ruins'],
        ['Warning', 'Irreversible permanent character choice — cannot be swapped later'],
      ],
      rewardTitle: 'Permanent campaign choice (pick 1)',
      rewardLines: [
        '25% increased Stun Threshold (mitigates Heavy Stun), 30% Elemental Ailment Threshold (mitigates Ignite & Electrocute), or 25% Mana Regeneration Rate (strong for Mind Over Matter).',
      ],
      steps: [
        'Enter Venom Crypts inside Jungle Ruins in Act 3',
        'Loot the Corpse-Snake Venom phial from the crypt chamber',
        'Return to Servi in Ziggurat Encampment and select your permanent draught',
      ],
      related: ['heavy_stun', 'ignite', 'mind_over_matter'],
    },
    {
      id: 'molten_vault_bench',
      kind: 'quest',
      filterKey: 'quest',
      catBadge: 'Bench',
      tag: 'Reforging Bench',
      tagTone: 'accent',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Treasures of Utzaal',
      level: 41,
      tier: 2,
      buyable: false,
      aliases: ['Reforging Bench', 'Molten Vault', 'Mektul'],
      reason: 'Act 3 Molten Vault — Unlocks 3-to-1 Reforging Bench',
      specsInline: ['Act 3', 'Molten Vault', 'Boss: Mektul'],
      icon: 'scrollText',
      specs: [
        ['Quest giver', 'Oswald (Ziggurat Encampment)'],
        ['Zone', 'The Molten Vault via Drowned City'],
        ['DPS check', 'Defeat Mektul the Forgemaster before molten gold fills the hall'],
      ],
      rewardTitle: 'Account unlock — 3-to-1 Reforging Bench',
      rewardLines: [
        'Reforge 3× Greater Iron Rune, Soul Core of Azcapa, Distilled Greed, Waystones, or same-base Rares (Linen Belt / Utility Belt) into a fresh roll or next tier.',
      ],
      steps: [
        'Locate The Molten Vault entrance inside Drowned City (Act 3)',
        'Drain the gold locks and defeat Mektul, the Forgemaster before the lava river reaches the end',
        'Return Hammer of Kamasa to Oswald to unlock the Hideout Reforging Bench',
      ],
      related: ['iron_rune', 'soul_core_azcapa', 'distilled_greed', 'linen_belt'],
    },

    /* 8. BOSSES & TRIALS */
    {
      id: 'king_mists',
      kind: 'boss',
      filterKey: 'boss',
      catBadge: 'Boss',
      tag: 'Ritual Pinnacle',
      tagTone: 'bad',
      tone: 'bad',
      txtTone: 'bad',
      name: 'The King in the Mists',
      level: 79,
      tier: 1,
      buyable: false,
      aliases: ['Audience with the King'],
      reason: 'Ritual Pinnacle — Drops Ingenuity (12.5 div) & Ritual Omens',
      specsInline: ['Crux of Nothingness', 'Key: Audience with the King'],
      icon: 'skull',
      specs: [
        ['Arena', 'Crux of Nothingness (Realmgate Pinnacle)'],
        ['Access key', 'An Audience with the King (Ritual Tribute)'],
        ['Damage', 'Physical, Cold, Chaos & Poison'],
        ['Mechanic', 'Follow glowing Wisp out of dark maze; freeze on purple Ritual curse, keep moving on red'],
      ],
      drops: [
        { id: 'ingenuity', label: 'Ingenuity (Utility Belt)', price: '12.5 div' },
        { id: 'omen_whittling', label: 'Omen of Whittling (Ritual Pool)', price: '4.8 div' },
      ],
      whereTitle: 'Campaign encounter — Act 1',
      whereTone: 'good',
      whereLines: [
        'First fought in Freythorn during Ominous Altars (+30 permanent Spirit).',
      ],
      related: ['ingenuity', 'omen_whittling', 'ominous_altars', 'chaos_inoculation'],
    },
    {
      id: 'simulacrum',
      kind: 'boss',
      filterKey: 'boss',
      catBadge: 'Pinnacle',
      tag: '15 Waves',
      tagTone: 'violet',
      tone: 'violet',
      txtTone: 'violet',
      name: 'Simulacrum (Kosis & Omniphobia)',
      level: 80,
      tier: 1,
      buyable: true,
      aliases: ['Simulacrum', 'Kosis', 'Omniphobia'],
      reason: 'Delirium Wave 15 Pinnacle — Drops Megalomaniac & High Emotions',
      specsInline: ['Realmgate', '300 Simulacrum Splinters', '15 Waves'],
      icon: 'skull',
      specs: [
        ['Access key', 'Simulacrum (assembled from 300 Simulacrum Splinters)'],
        ['Damage', 'Heavy Physical, Chaos, Lightning & Heavy Stun crowd pressure'],
        ['Mechanic', 'No ground loot mid-wave — rewards bank at Stash podium; Kosis & Omniphobia spawn Waves 10–15'],
      ],
      drops: [
        { id: 'megalomaniac', label: 'Megalomaniac (Diamond Jewel)', price: '9.5 div' },
        { id: 'distilled_paranoia', label: 'Distilled Paranoia & High Emotions', price: '48 ex' },
      ],
      whereTitle: 'Archetype prep tip',
      whereTone: 'warn',
      whereLines: [
        'Chaos Inoculation + Stun Threshold prevents wave 13–15 Chaos + Heavy Stun combos.',
      ],
      related: ['megalomaniac', 'distilled_greed', 'distilled_paranoia', 'chaos_inoculation', 'heavy_stun'],
    },
    {
      id: 'trial_sekhemas',
      kind: 'boss',
      filterKey: 'boss',
      catBadge: 'Trial',
      tag: 'Honour & Relics',
      tagTone: 'warn',
      tone: 'warn',
      txtTone: 'warn',
      name: 'Trial of the Sekhemas (Zarokh)',
      level: 75,
      tier: 1,
      buyable: false,
      aliases: ['Trial of the Sekhemas', 'Zarokh', 'Sekhemas'],
      reason: '4-Floor Honour Trial — 8th Ascendancy pts & Temporalis No-Hit',
      specsInline: ['4 Floors', 'Djinn Barya (Lv 75+)', 'Boss: Zarokh, the Temporal'],
      icon: 'shield',
      specs: [
        ['Defense rule', 'Cap 75% Honour Resistance + +Maximum Honour on Relics before Floor 4'],
        ['Zarokh wipe', 'Collect all hourglass Time Orbs during freeze phase or die instantly'],
        ['Ascendancy', 'Completing Floor 4 awards your 7th & 8th Ascendancy points (e.g. Amazon)'],
      ],
      drops: [
        { id: 'temporalis', label: 'Temporalis (via The Last Flame 1-Honour Relic)', price: '165 div' },
      ],
      whereTitle: 'Relic Altar stash regex',
      whereTone: 'good',
      whereLines: [
        'Copy the Sekhemas Relics <=248-char regex in Database › Inspect to highlight Honour Res & Merchant Relics.',
      ],
      related: ['honour', 'temporalis', 'amazon'],
    },

    /* 9. ITEM BASES */
    {
      id: 'heroic_armour',
      kind: 'item',
      filterKey: 'base',
      catBadge: 'Base',
      tag: 'Str / Dex Base',
      tagTone: 'neutral',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Heroic Armour',
      level: 52,
      tier: 2,
      buyable: true,
      aliases: [],
      reason: 'Body Armour Base — 257 AR / 234 EV, chancing base for The Coming Calamity',
      specsInline: ['Body Armour', 'Req Lv 52', 'Str 63 / Dex 63', 'Up to 2 Sockets'],
      art: '/renders/icons/b_chain_mail.png',
      defences: 'Armour 257, Evasion 234 (scales Deflection), Movement -4%',
      grants: [
        'Accepts up to 2 Greater Iron Rune (+36% local AR/EV) or Soul Core of Azcapa (+20% Item Rarity)',
      ],
      mods: [
        'Can roll up to +60 Spirit as a native Prefix alongside P1 Maximum Life',
        'Orb of Chance target for The Coming Calamity',
      ],
      whereTitle: 'Where to find — World Drop (Area Lv 52+)',
      whereTone: 'accent',
      whereLines: ['Drops across Cruel/Act 4+ and Endgame Waystones; salvage socketed drops for Artificer shards.'],
      related: ['coming_calamity', 'iron_rune', 'soul_core_azcapa', 'deflection'],
    },
    {
      id: 'linen_belt',
      kind: 'item',
      filterKey: 'base',
      catBadge: 'Base',
      tag: 'Belt Base',
      tagTone: 'neutral',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Linen Belt',
      level: 48,
      tier: 2,
      buyable: true,
      aliases: [],
      reason: 'Belt Base — (15–25)% Mana Recovery from Flasks, up to 2 Charm Slots',
      specsInline: ['Belt', 'Req Lv 48', '1–2 Charm Slots', 'Mana Flask Implicit'],
      art: '/renders/icons/b_linen_belt.png',
      defences: 'Implicit: (15–25)% increased Mana Recovery from Flasks',
      grants: [
        'Rolls 1 to 2 Charm Slots (iLvl 75+ unlocks 2-Charm implicit/explicit tier)',
      ],
      mods: [
        'Top rare belt base for Mind Over Matter and Open Mind caster builds',
        'Target with Omen of Whittling to finish triple-resistance + P1 Life belts',
      ],
      whereTitle: 'Where to find — World Drop & Reforging Bench',
      whereTone: 'good',
      whereLines: ['3-to-1 failed rare Linen Belts at the Treasures of Utzaal Reforging Bench.'],
      related: ['mind_over_matter', 'open_mind', 'omen_whittling', 'molten_vault_bench'],
    },
    {
      id: 'utility_belt',
      kind: 'item',
      filterKey: 'base',
      catBadge: 'Base',
      tag: 'Belt Base',
      tagTone: 'neutral',
      tone: 'warn',
      txtTone: 'warn',
      name: 'Utility Belt',
      level: 55,
      tier: 1,
      buyable: true,
      aliases: [],
      reason: 'Belt Base — 20% Flask Recovery applied Instantly (Ingenuity base)',
      specsInline: ['Belt', 'Req Lv 55', '1–2 Charm Slots', 'Instant Flask Implicit'],
      art: '/renders/icons/b_linen_belt.png',
      defences: 'Implicit: 20% of Flask Recovery applied Instantly',
      grants: [
        'Instant Flask portion bypasses Less Recovery Rate Waystone modifiers in emergencies',
      ],
      mods: [
        'Base item type for Ingenuity (dropped by The King in the Mists)',
      ],
      whereTitle: 'Where to find — World Drop (Area Lv 55+)',
      whereTone: 'good',
      whereLines: ['High-demand endgame rare belt base on Trade2 Market.'],
      related: ['ingenuity', 'king_mists', 'linen_belt'],
    },
    {
      id: 'expert_dualstring_bow',
      kind: 'item',
      filterKey: 'base',
      catBadge: 'Base',
      tag: 'Dex Bow Base',
      tagTone: 'good',
      tone: 'good',
      txtTone: 'good',
      name: 'Expert Dualstring Bow',
      level: 78,
      tier: 1,
      buyable: true,
      aliases: ['Dualstring Bow'],
      reason: 'Endgame Bow Base — Implicit: Bow Attacks fire an additional Arrow',
      specsInline: ['Two-Hand Bow', 'Req Lv 78', 'Dex 212', '+1 Arrow Implicit'],
      art: '/renders/icons/b_expert_greatsword.png',
      defences: 'Physical Damage: 46–85, Crit: 5.0%, APS: 1.15',
      grants: [
        'Implicit: Bow Attacks fire an additional Arrow (huge clear & single-target barrage multiplier)',
      ],
      mods: [
        'Socket 2× Greater Iron Rune (+36% local Physical) or Soul Core of Azcapa',
        'Top craft target for Amazon Crit builds using Omen of Whittling',
      ],
      whereTitle: 'Where to find — Area Lv 78+ Endgame Waystones',
      whereTone: 'good',
      whereLines: ['Drops in T14–T16 Waystones; filter white/magic iLvl 78+ bases for crafting.'],
      related: ['amazon', 'iron_rune', 'omen_whittling', 'critical_weakness'],
    },
  ];

  const DB_BY_ID = new Map(DB_CATALOG.map((e) => [e.id, e]));

  /* ---------- Smart Inline Item Pricing Engine (Unidentified & Non-Item Guarded) ---------- */

  const SMART_ECONOMY_BY_NAME = new Map([
    ['divine orb', '327 ex'],
    ['exalted orb', '1 ex'],
    ['chaos orb', '13.4 ex'],
    ["perfect jeweller's orb", '2.6 div'],
    ['omen of whittling', '4.8 div'],
    ['soul core of azcapa', '64 ex'],
    ['greater iron rune', '4 ex'],
    ['distilled greed', '12 ex'],
    ['distilled paranoia', '48 ex'],
    ['adaptive catalyst', '3.5 ex'],
    ['the coming calamity', '4.2 div'],
    ['ingenuity', '12.5 div'],
    ['temporalis', '165 div'],
    ['megalomaniac', '9.5 div'],
  ]);

  // Hard Rule 2 & 3: Quests, bosses, zones, mechanics, passives, and plain normal bases NEVER show a smart price
  const NON_PRICEABLE_DB_FILTERS = new Set(['mechanic', 'passive', 'quest', 'boss', 'base']);
  const NON_PRICEABLE_DB_KINDS = new Set(['mechanic', 'quest', 'reward', 'boss']);

  function getSmartDbPrice(entry) {
    if (!entry || !entry.buyable || entry.identified === false) return null;
    if (NON_PRICEABLE_DB_FILTERS.has(entry.filterKey) || NON_PRICEABLE_DB_KINDS.has(entry.kind)) {
      return null;
    }
    return entry.smartPrice || SMART_ECONOMY_BY_NAME.get(String(entry.name || '').trim().toLowerCase()) || null;
  }

  function getSmartItemPrice(item) {
    if (!item) return null;
    const rawName = String(item.name || '').trim();
    if (!rawName) return null;
    // Hard Rule 1: Unidentified items (including Unidentified Tiered Rares) NEVER show a price
    if (item.identified === false || /\bunidentified\b|\(tier\s*\d+\)/i.test(rawName)) {
      return null;
    }
    // Hard Rule 2: Quests, bosses, zones, mechanics, passives, and plain normal bases NEVER show a price
    if (item.category && NON_PRICEABLE_DB_FILTERS.has(item.category)) {
      return null;
    }
    if (item.rarity === 'normal') {
      return null;
    }
    // Hard Rule 3: Random Magic/Rare items ONLY show an evaluated live modifier estimate, never a static base price
    if (item.rarity === 'rare' || item.rarity === 'magic') {
      return item.evaluatedPrice || null;
    }
    return SMART_ECONOMY_BY_NAME.get(rawName.toLowerCase()) || item.evaluatedPrice || null;
  }

  function renderInlinePriceBadge(priceStr, proto, extraCls = '') {
    if (!priceStr || !proto || !proto.showInlinePrices) return '';
    const cls = extraCls ? `rd-inline-price ${extraCls}` : 'rd-inline-price';
    return `<span class="${cls}" data-el="Smart Inline Price Badge">${escapeHtml(priceStr)}</span>`;
  }

  const QUICK_PIN_ITEMS = [
    { name: 'Stellar Amulet', action: 'Jackpot', tone: 'warn', rarity: 'normal' },
    { name: 'Heavy Belt', action: 'Show', tone: 'good', rarity: 'normal' },
    { name: 'Divine Orb', action: 'Jackpot', tone: 'warn', rarity: 'currency' },
    { name: 'Omen of Whittling', action: 'Jackpot', tone: 'warn', rarity: 'currency' },
    { name: 'Soul Core of Azcapa', action: 'Show', tone: 'good', rarity: 'currency' },
    { name: 'Chaos Orb', action: 'Show', tone: 'good', rarity: 'currency' },
  ];

  /* ---------- Client-Side Word-Boundary Longest-Match Wiki Linker ---------- */

  const NOISY_SINGLE_WORDS = new Set([
    'hit', 'hits', 'item', 'items', 'skill', 'skills', 'gem', 'gems', 'quest', 'quests',
    'boss', 'bosses', 'reward', 'rewards', 'damage', 'attack', 'attacks', 'spell', 'spells',
    'life', 'mana', 'level', 'area', 'speed', 'rare', 'magic', 'normal', 'unique', 'passive',
    'support', 'allies', 'enemy', 'enemies', 'fire', 'cold', 'lightning', 'chaos', 'armour',
    'belt', 'ring', 'bow', 'rune', 'omen', 'catalyst', 'keystone', 'ci', 'mom', 'hoa', 'hoi', 'hot', 'hotg',
  ]);

  const WIKI_PHRASES = (() => {
    const map = new Map(); // lowPhrase -> { phrase, id, name, badge }
    const register = (phrase, entry) => {
      const clean = String(phrase || '').trim();
      if (clean.length < 4) return;
      const low = clean.toLowerCase();
      if (!low.includes(' ') && NOISY_SINGLE_WORDS.has(low)) return;
      if (!map.has(low)) {
        map.set(low, { low, len: clean.length, id: entry.id, name: entry.name, badge: entry.catBadge });
      }
    };

    for (const e of DB_CATALOG) {
      register(e.name, e);
      const baseTitle = e.name.split('(')[0].trim();
      if (baseTitle && baseTitle !== e.name) register(baseTitle, e);
    }
    for (const e of DB_CATALOG) {
      for (const al of e.aliases || []) {
        register(al, e);
      }
    }
    // Sort longest phrase first so longest-match wins deterministically
    return Array.from(map.values()).sort((a, b) => b.len - a.len);
  })();

  function isWordChar(ch) {
    if (!ch) return false;
    const code = ch.charCodeAt(0);
    return (
      (code >= 48 && code <= 57) || // 0-9
      (code >= 65 && code <= 90) || // A-Z
      (code >= 97 && code <= 122) || // a-z
      ch === '_'
    );
  }

  /**
   * Tokenizes plain text and emits safe HTML with restrained inline `<button class="rd-wiki-link">`
   * links, enforcing word boundaries, anti-self-link (`excludeId`), and first-occurrence-per-block (`seen`).
   */
  function linkWikiHtml(rawText, opts = {}) {
    const str = String(rawText ?? '');
    if (!str) return '';
    const excludeId = opts.excludeId || null;
    const seen = opts.seen || new Set();
    const low = str.toLowerCase();
    const n = str.length;

    let out = '';
    let cursor = 0;
    let i = 0;

    while (i < n) {
      if (i > 0 && isWordChar(str[i - 1])) {
        i += 1;
        continue;
      }
      let matched = null;
      for (let p = 0; p < WIKI_PHRASES.length; p += 1) {
        const cand = WIKI_PHRASES[p];
        if (i + cand.len > n) continue;
        if (low.startsWith(cand.low, i)) {
          const after = i + cand.len < n ? str[i + cand.len] : '';
          if (!isWordChar(after)) {
            matched = cand;
            break;
          }
        }
      }

      if (matched) {
        if (i > cursor) {
          out += escapeHtml(str.slice(cursor, i));
        }
        const slice = str.slice(i, i + matched.len);
        if (matched.id !== excludeId && !seen.has(matched.id)) {
          seen.add(matched.id);
          out += `<button type="button" class="rd-wiki-link" data-rd-wiki-link="${escapeAttr(matched.id)}" title="Inspect ${escapeAttr(matched.name)} in Database (${escapeAttr(matched.badge)})">${escapeHtml(slice)}</button>`;
        } else {
          out += escapeHtml(slice);
        }
        i += matched.len;
        cursor = i;
      } else {
        i += 1;
      }
    }

    if (cursor < n) {
      out += escapeHtml(str.slice(cursor));
    }
    return out;
  }

  function resolveExactWikiId(phrase) {
    const low = String(phrase || '').trim().toLowerCase();
    if (!low) return null;
    const hit = WIKI_PHRASES.find((p) => p.low === low);
    return hit ? hit.id : null;
  }

  function linkExactOrText(phrase, excludeId = null) {
    const id = resolveExactWikiId(phrase);
    if (id && id !== excludeId) {
      const entry = DB_BY_ID.get(id);
      return `<button type="button" class="rd-wiki-link" data-rd-wiki-link="${escapeAttr(id)}" title="Inspect ${escapeAttr(entry?.name || phrase)} in Database">${escapeHtml(phrase)}</button>`;
    }
    return linkWikiHtml(phrase, { excludeId });
  }

  function buildEntryStashRegex(entry) {
    const baseName = entry.name.split('(')[0].trim().toLowerCase().replace(/"/g, '');
    const parts = [baseName];
    if (entry.baseItem) {
      const b = entry.baseItem.toLowerCase().replace(/"/g, '');
      if (b && b !== baseName && baseName.length + b.length + 3 <= 248) {
        parts.push(b);
      }
    }
    const regex = `"${parts.join('|')}"`;
    return { regex, len: regex.length };
  }

  /* ---------- <=248-Char Stash Regex Presets & Archetype Waystone Safety ---------- */

  const STASH_REGEX_PRESETS = [
    {
      id: 'hc_waystones',
      label: 'HC Safe Waystones',
      desc: 'Blocks -Max Res, Penetration, Extra Chaos, No Regen/Leech & Crit spikes',
      regex: '!"max.*res|penetr|recov|regen|leech|extra ch|crit.*hit"',
    },
    {
      id: 'juiced_waystones',
      label: 'Safe + Juiced T15',
      desc: 'Tier 15–16 with +Pack Size or +100% Waystone Drop and zero lethal rip mods',
      regex: '"tier: 1[56]" "pack size: \\+[2-9]\\d|waystone drop.*\\+[1-9]\\d\\d" !"max.*res|penetr|recov|extra ch"',
    },
    {
      id: 'boots_ms20',
      label: 'Boots 20%+ MS',
      desc: 'Vendor & stash filter for 20–35% Movement Speed boots',
      regex: '"(2[05]|3[05])% i.*mov.*spe"',
    },
    {
      id: 'skill_levels',
      label: '+Skill Levels',
      desc: 'Wands, Staves, Bows, Amulets & Focuses with +Level of all Skills',
      regex: '"\\+\\d to level of all"',
    },
    {
      id: 'spirit_gear',
      label: '+Spirit Gear',
      desc: 'Sceptres, Solar Amulets & Body Armours rolling flat Spirit',
      regex: '"\\+\\d+ to spirit"',
    },
    {
      id: 'salvage_fuel',
      label: 'Salvage Bench',
      desc: 'Socketed or Superior drops to salvage into Artificer & Armourer currency',
      regex: '"sockets: s|quality: \\+"',
    },
    {
      id: 'sekhemas_relics',
      label: 'Sekhemas Relics',
      desc: 'Cap 75% Honour Resistance, Maximum Honour & Merchant Choices',
      regex: '"honour res|maximum honour|merchant|sacred water"',
    },
  ];

  const WAYSTONE_ARCHETYPES = [
    { id: 'Life', label: 'Life' },
    { id: 'CI', label: 'CI' },
    { id: 'MoM', label: 'MoM' },
    { id: 'HC', label: 'HC' },
    { id: 'Crit', label: 'Crit' },
  ];

  function evaluateWaystoneForArchetype(archetype) {
    const isCI = archetype === 'CI';
    const isMoM = archetype === 'MoM';
    const isHC = archetype === 'HC';
    const isCrit = archetype === 'Crit';

    const mods = [
      {
        badge: 'Deadly',
        tone: 'bad',
        text: '-12% Maximum Player Resistances (+48% Ele & Ignite taken)',
      },
      isCI
        ? {
            badge: 'Free (CI)',
            tone: 'good',
            text: '28% Extra Chaos & Poison on Hit — immune via Chaos Inoculation',
          }
        : {
            badge: 'Deadly',
            tone: 'bad',
            text: '28% Extra Chaos & Poison on Hit (bypasses ES without Chaos Inoculation)',
          },
      isMoM
        ? {
            badge: 'Brick (MoM)',
            tone: 'bad',
            text: '50% less Recovery Rate — bricks Mind Over Matter Mana pool',
          }
        : isCI
          ? {
              badge: 'Deadly (CI)',
              tone: 'bad',
              text: 'Burning Ground — continuous Ignite blocks ES Recharge',
            }
          : {
              badge: isHC || isCrit ? 'Deadly' : 'Caution',
              tone: isHC || isCrit ? 'bad' : 'warn',
              text: '+340% Monster Crit & Critical Weakness (+42% Crit Bonus)',
            },
      {
        badge: 'Caution',
        tone: 'warn',
        text: '+65% Monster Heavy Stun buildup & Armour Break on Hit',
      },
      {
        badge: 'Good',
        tone: 'good',
        text: '+2 Ritual Altars & +180% Waystone Drop Chance',
      },
    ];

    const combo = isMoM
      ? {
          title: 'Lethal Synergy — Sustain Collapse (MoM Mana Lock)',
          copy: '50% less Recovery Rate compounds Mind Over Matter’s native 50% Mana recovery penalty, draining both your EHP and casting pool under multi-hit Heavy Stun pressure.',
        }
      : isCI
        ? {
            title: 'Lethal Synergy — One-Shot Triangle (Chaos Leg Neutralized by CI)',
            copy: 'Chaos Inoculation neutralizes the Extra Chaos & Poison leg for free pack size, but -12% Max Resistances + Burning Ground Ignite still threatens ES Recharge.',
          }
        : {
            title: 'Lethal Synergy — One-Shot Triangle (-Max Res + Extra Chaos + Crit)',
            copy: '-12% Maximum Resistances, 28% Extra Chaos, and Critical Weakness multiply together into 2.6× peak spike damage capable of one-shotting 5,000+ EHP builds.',
          };

    const deadlyCount = mods.filter((m) => m.tone === 'bad').length;
    return { mods, combo, deadlyCount };
  }

  /* ---------- Database Search & Sort Engine ---------- */

  function searchDbCatalog(rawQuery, filterKey, tradeableOnly, sortMode) {
    const q = String(rawQuery || '').trim().toLowerCase();
    const tokens = q ? q.split(/\s+/).filter(Boolean) : [];

    let list = DB_CATALOG.filter((e) => {
      if (filterKey && filterKey !== 'all' && e.filterKey !== filterKey) return false;
      if (tradeableOnly && !e.buyable) return false;
      return true;
    });

    const scored = [];
    for (const e of list) {
      if (!tokens.length) {
        scored.push({ entry: e, score: 1 });
        continue;
      }
      const nameLow = e.name.toLowerCase();
      const aliasBlob = (e.aliases || []).join(' ').toLowerCase();
      const hay = [
        nameLow,
        aliasBlob,
        e.catBadge,
        e.tag,
        e.reason,
        (e.specsInline || []).join(' '),
        e.desc || '',
        (e.grants || []).join(' '),
        (e.mods || []).join(' '),
        (e.slotStats || []).map((x) => x.join(' ')).join(' '),
        (e.specs || []).map((x) => x.join(' ')).join(' '),
      ]
        .join(' ')
        .toLowerCase();

      if (!tokens.every((tok) => hay.includes(tok))) continue;

      let score = 10;
      if (nameLow === q || (e.aliases || []).some((a) => a.toLowerCase() === q)) score += 120;
      else if (nameLow.startsWith(q)) score += 70;
      else if (nameLow.includes(q)) score += 45;
      if (aliasBlob.includes(q)) score += 50;
      scored.push({ entry: e, score });
    }

    scored.sort((a, b) => {
      if (sortMode === 'level') return (b.entry.level || 0) - (a.entry.level || 0) || a.entry.name.localeCompare(b.entry.name);
      if (sortMode === 'tier') return (a.entry.tier || 99) - (b.entry.tier || 99) || a.entry.name.localeCompare(b.entry.name);
      if (sortMode === 'name') return a.entry.name.localeCompare(b.entry.name);
      return b.score - a.score;
    });

    const matchingAnoints = ANOINT_RECIPES.filter((ar) => {
      if (tradeableOnly) return false;
      if (filterKey !== 'all' && filterKey !== 'crafting' && filterKey !== 'passive') return false;
      if (!tokens.length) return filterKey === 'crafting';
      const hay = `${ar.notable} ${ar.emotions.join(' ')} ${ar.stat} ${ar.archetype} anoint emotion`.toLowerCase();
      return tokens.every((tok) => hay.includes(tok));
    });

    return {
      entries: scored.map((s) => s.entry),
      matchingAnoints,
    };
  }

  /* ---------- Prototype State & Specimen Initialization ---------- */

  const DEFAULT_PROTO = {
    showInlinePrices: true,
    pricePopupMode: false,
    pricePopupVariant: 'identified',
    pricePopupClosed: false,
    watchPopupMode: false,
    watchDismissed: false,
    watchTraveling: false,
    watchMuted: false,
    stashGridMode: '12x12',
    stashCellCol: 7,
    stashCellRow: 4,
    cameFromPopup: null,
    priceCheckItem: 'stormstring_bow',
    matchPotential: false,
    alvaStackTier: '10x',
    pricePreset: 'smart',
    priceGroupMode: 'AND',
    tradeMode: 'both',
    sortMode: 'Best Value',
    stats: [
      { id: 'phys_pct', label: '#% increased Physical Damage (154%)', min: 135, step: 5, on: true, tier: 'P1', rollPct: 94 },
      { id: 'aps', label: '#% increased Attack Speed (21%)', min: 17, step: 1, on: true, tier: 'S1', rollPct: 100 },
      { id: 'flat_phys', label: 'Adds # to # Physical Damage (28–51)', min: 30, step: 2, on: true, tier: 'P2', rollPct: 81 },
      { id: 'crit', label: '+#% to Critical Damage Bonus (38%)', min: 30, step: 2, on: false, tier: 'S2', rollPct: 78 },
    ],
    mutedSellers: [],
    lastMutedSeller: null,
    // Market Search state
    marketQuery: 'belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65',
    pobImported: true,
    pobImportOpen: false,
    pobCodeDraft: '',
    pobActiveSlot: 'belt',
    smartPreset: 'effective_life',
    statGroupMode: 'WEIGHT',
    showEquipFilters: true,
    listedAge: '3d',
    collapseSellers: true,
    eqFilters: {
      pdps: '',
      totalDps: '',
      ar: '',
      ev: '',
      es: '',
      block: '',
      spirit: '25',
      maxLv: '65',
      maxStr: '120',
      maxDex: '',
      maxInt: '',
      openP: '1',
      openS: '',
    },
    marketResultId: 'pyre_buckle',
    // Market Saved Searches & Live Watch (Max 3)
    savedFolder: 'All',
    shareImportOpen: false,
    shareImportDraft: '',
    savedSearches: [
      {
        id: 'ss_belt_endgame',
        folder: 'Endgame',
        title: 'Linen Belt — Eff. Life + Spirit + Open Mind',
        meta: 'WEIGHT min 110, max 100 ex, Collapse Sellers, Best Value',
        watching: true,
      },
      {
        id: 'ss_bow_endgame',
        folder: 'Endgame',
        title: 'Expert Dualstring Bow — >= 420 pDPS + Greater Iron Rune',
        meta: 'Buyout + Live, max 3 div, Max Dex 212, Total DPS sort',
        watching: true,
      },
      {
        id: 'ss_boots_maps',
        folder: 'Early Maps',
        title: '30% MS Tri-Res Boots — Max Lv 65, >= 65 Life',
        meta: 'Instant Buyout, max 60 ex, Ele Res WEIGHT',
        watching: false,
      },
      {
        id: 'ss_wand_leveling',
        folder: 'Leveling',
        title: '+2 Spell Skills Wand — Cast Speed & Spirit (Acts 3–6)',
        meta: 'Instant Buyout, max 12 ex, Max Lv 42',
        watching: false,
      },
    ],
    // Database state
    dbSort: 'relevance',
    dbTradeable: false,
    wikiNav: {
      stack: [],
      index: -1,
      origin: null,
    },
    // Database Inspect state
    waystoneArchetype: 'HC',
    stashRegexPreset: 'hc_waystones',
    // Loot Filters state
    filterTemplate: 'endgame_mapper',
    filterDefense: 'All',
    filterWeapon: 'All',
    filterGold: '500+',
    filterLiveEco: true,
    filterAutoUpdatePrice: true,
    filterCloudSynced: false,
    filterBuildSynced: false,
    filterSearchQuery: '',
    filterModifiedOnly: false,
    filterChancing: 'Top Chase',
    filterRitualOmens: 'Jackpot',
    filterDeliriumEmotions: 'Highlight',
    filterBreach: 'Show',
    filterExpedition: 'Highlight',
    filterRareTier: 'Tier 4–5',
    filterSalvage: '2S/18%+',
    filterWaystoneMin: 11,
    filterWaystoneDynamic: true,
    filterPinScope: 'Chance',
    filterTheme: 'aperture',
    filterBeams: 'High & Jackpot',
    filterSound: 'Voice Callouts',
    filterShowHidden: true,
    filterInstalled: false,
    filterPins: [
      { name: 'Stellar Amulet', action: 'Jackpot', tone: 'warn', rarity: 'normal', scope: 'Chance' },
      { name: 'Omen of Whittling', action: 'Jackpot', tone: 'warn', rarity: 'currency', scope: 'Any' },
      { name: 'Soul Core of Azcapa', action: 'Show', tone: 'good', rarity: 'currency', scope: 'Any' },
      { name: 'Heavy Belt', action: 'Show', tone: 'good', rarity: 'normal', scope: 'Chance' },
      { name: 'Astramentis', action: 'Jackpot', tone: 'warn', rarity: 'unique', scope: 'Unique/Rare' },
    ],
    // Dungeons, Notebook, Settings
    runPaused: false,
    runDiscarded: false,
    runCostEx: 28,
    runLiquidOnly: true,
    showListedSnapshot: true,
    activeDungeonRegex: 'hc_safe',
    runDrops: [
      { kind: 'Currency', tone: 'warn', name: 'Exalted Orb', qty: 6, each: 1.0, liquid: true },
      { kind: 'Currency', tone: 'warn', name: 'Chaos Orb', qty: 4, each: 13.4, liquid: true },
      { kind: 'Currency', tone: 'warn', name: 'Distilled Greed', qty: 3, each: 12.0, liquid: true },
      { kind: 'Augment', tone: 'good', name: 'Soul Core of Azcapa', qty: 1, each: 64.0, liquid: true },
      { kind: 'Rare', tone: 'accent', name: 'Linen Belt', qty: 1, each: 45.0, liquid: false },
    ],
    rankingsSort: 'value',
    noteSize: 'md',
    stashWheel: true,
    pinTopBar: false,
    pinOnTop: false,
    barOrient: 'horizontal',
    showTaskbar: false,
    liveOverlay: null,
  };

  function getProto(ctx) {
    const merged = Object.assign({}, DEFAULT_PROTO, ctx.proto || {});
    merged.eqFilters = Object.assign({}, DEFAULT_PROTO.eqFilters, ctx.proto?.eqFilters || {});
    merged.wikiNav = Object.assign(
      { stack: [], index: -1, origin: null },
      ctx.proto?.wikiNav || {},
    );
    merged.mutedSellers = Array.isArray(ctx.proto?.mutedSellers) ? ctx.proto.mutedSellers : [...DEFAULT_PROTO.mutedSellers];
    merged.savedSearches = Array.isArray(ctx.proto?.savedSearches) ? ctx.proto.savedSearches : DEFAULT_PROTO.savedSearches;
    return merged;
  }

  function createSpecimenState(specimen) {
    const proto = JSON.parse(JSON.stringify(DEFAULT_PROTO));
    if (specimen.protoInit) {
      Object.assign(proto, JSON.parse(JSON.stringify(specimen.protoInit)));
    }
    return {
      section: specimen.section || 'market',
      subtab: specimen.subtab || 'price',
      activeDbEntry: specimen.dbEntry || 'coming_calamity',
      dbQuery: specimen.dbQuery || '',
      dbFilter: specimen.dbFilter || 'all',
      overlay: specimen.overlay || null,
      proto,
    };
  }

  /* ---------- Gallery Columns & Specimens ---------- */

  const REDESIGN_COLUMNS = [
    {
      id: 'rd-proto',
      num: 'R0',
      short: 'Interactive Prototype',
      title: 'Live Interactive Workbench (Wiki Links + Trade2)',
      description: 'Click any dotted game term in Market or Database to jump straight into the PoE2 Wiki with <- Back to Market history, or test shorthand queries, 0-HTTP sorting, and Waystone archetypes',
    },
    {
      id: 'rd-market',
      num: 'R1',
      short: 'Market & Trade2',
      title: 'Market & Price Check (Beside-Item Popup, Smart Prices & Trade2)',
      description: '396×244 Minimal Beside-Item Price Check Popup (Identified & Unidentified), smart inline prices, shorthand search, 0-HTTP Best Value (Score/ex) sort & outlier guard',
    },
    {
      id: 'rd-database',
      num: 'R2',
      short: 'PoE2 Database',
      title: 'Self-Contained 10-Category PoE2 Wiki & Inspect',
      description: 'Offline <0.3ms search across 10 categories, Weapon vs Armour Runes/Soul Cores, 3-Emotion Amulet Anoints, inline Wiki links + <- Back to Market nav strip, Archetype Waystone Safety & <=248-char Stash Regex',
    },
    {
      id: 'rd-filters',
      num: 'R3b',
      short: 'Loot Filters',
      title: 'Filters (1-Click PoE2 Install, Templates & Preview)',
      description: 'Predesigned PoE2 templates, build focus, plain-English rule controls, 6 visual themes, and live Wraeclast ground drop preview',
    },
    {
      id: 'rd-dungeons-notes',
      num: 'R3',
      short: 'Dungeons & Notebook',
      title: 'Dungeons & Notebook',
      description: 'Full 1-column Active Run Masthead + focal 26px timer, open 3-metric KPI strip, quick drop logger, sortable Farming Rankings table & focused Notebook editor',
    },
    {
      id: 'rd-settings',
      num: 'R4',
      short: 'Settings',
      title: 'Settings (General & Customisations)',
      description: '24px section breathing room, accessible switches, Dark/Light appearance tiles, 7 accents, floating bar hidden by default & About',
    },
    {
      id: 'rd-overlays',
      num: 'R5',
      short: 'Overlays & States',
      title: 'Popovers, Security Gate & Rate-Limit States',
      description: 'Grounded solid Trade Status & 7-Mode 0-HTTP Smart Sort popovers, high-contrast PoE2 Privacy Consent modal, and 4-tier rate-limit / Skeleton / Empty recovery states',
    },
  ];

  const REDESIGN_SPECIMENS = [
    {
      id: 'rd_interactive_live',
      column: 'rd-proto',
      name: 'Interactive Exalted-UI Window (Full Round-Trip)',
      filePath: 'Operate Mode / Inline Wiki Links + Smart Prices + Trade2',
      description: 'Click any underlined game term (Linen Belt, Open Mind, Spirit, Ignite, Heavy Stun, Soul Core of Azcapa, Herald of Ash) to navigate live to Database, or toggle smart inline item prices in Settings › General.',
      tag: 'Live Prototype',
      tagTone: 'good',
      scope: 'tabs',
      interactive: true,
      section: 'market',
      subtab: 'results',
    },
    {
      id: 'rd_price_popup_identified',
      column: 'rd-market',
      name: 'Minimal Beside-Item Price Check Popup (Identified)',
      filePath: 'Ctrl + D Hotkey / Beside-Item Popup (396×244)',
      description: 'Compact 396×244 floating card positioned beside hovered PoE2 tooltip (Woe Wrap — Ornate Plate): smart inline price badge, 18–25 ex hero estimate, 3 live buyout rows, Show More (switches to full Price Check), and Shop Now (switches to Market Results).',
      tag: 'Ctrl + D · Minimal',
      tagTone: 'good',
      scope: 'overlays',
      dims: '396×244',
      section: 'market',
      subtab: 'price',
      protoInit: {
        pricePopupMode: true,
        pricePopupVariant: 'identified',
        priceCheckItem: 'woe_wrap',
      },
    },
    {
      id: 'rd_price_popup_unidentified',
      column: 'rd-market',
      name: 'Minimal Beside-Item Price Check Popup (Unidentified)',
      filePath: 'Ctrl + D Hotkey / Unidentified Guard (396×244)',
      description: 'Compact 396×244 beside-item popup for Ornate Plate — Unidentified (Tier 4): shows ZERO price next to the item name, honest hidden-modifiers explanation, Show More, and Shop Base.',
      tag: 'No Fake Price',
      tagTone: 'warn',
      scope: 'overlays',
      dims: '396×244',
      section: 'market',
      subtab: 'price',
      protoInit: {
        pricePopupMode: true,
        pricePopupVariant: 'unidentified',
        priceCheckItem: 'unid_ornate_plate',
      },
    },
    {
      id: 'rd_market_price',
      column: 'rd-market',
      name: 'Market › Price Check (Roll Badges, Crafted Potential & Pin/Hide Base)',
      filePath: 'Market / Price Check',
      description: 'Quiet right-aligned P1 · 94% / S1 · 100% / P2 · 81% roll-perfection badges, 320 DPS -> 461 Potential (Q20 + Runes) with Match Potential toggle, Filter: Pin / Hide Base micro-action, and 3x lowball cluster note.',
      tag: 'Ctrl + D',
      tagTone: 'info',
      scope: 'tabs',
      section: 'market',
      subtab: 'price',
    },
    {
      id: 'rd_market_price_currency',
      column: 'rd-market',
      name: 'Market › Price Check (Alva Exchange Stack Multipliers)',
      filePath: 'Market / Price Check / Alva Exchange',
      description: 'Stackable currency Price Check with interactive 1x | 10x | 20x | Stack multipliers, Est. Gold Fee, Liquidity readout, and live Alva Exchange ratio depth.',
      tag: 'Alva Exchange',
      tagTone: 'good',
      scope: 'tabs',
      section: 'market',
      subtab: 'price',
      protoInit: {
        priceCheckItem: 'chaos_orb_alva',
        alvaStackTier: '10x',
      },
    },
    {
      id: 'rd_market_price_rail',
      column: 'rd-market',
      name: 'Market › Price Check (Collapsed 52px Icon Rail)',
      filePath: 'Collapsed 52px Rail / Hover logo to expand',
      description: 'Flush 52px icon rail with smaller sub-item icons directly under active category and logo hover-to-expand chevron.',
      tag: 'Icon Rail',
      tagTone: 'good',
      scope: 'tabs',
      section: 'market',
      subtab: 'price',
      forceRail: true,
    },
    {
      id: 'rd_market_search',
      column: 'rd-market',
      name: 'Market › Search (PoB2 Import, Slot Upgrades & Shorthand)',
      filePath: 'Market / Search',
      description: 'Import PoB2 Code with equipped gear & 1-click Shop Slot Upgrade chips, shorthand syntax parser, Smart Weight Presets, AND/COUNT/WEIGHT/NOT pills, and character equippability caps.',
      tag: 'Ctrl + S',
      tagTone: 'info',
      scope: 'tabs',
      section: 'market',
      subtab: 'search',
    },
    {
      id: 'rd_market_results',
      column: 'rd-market',
      name: 'Market › Results (Roll-Perfection Badges, Mute Seller & Best Value)',
      filePath: 'Market / Results',
      description: '0-HTTP Exalt-normalized Best Value (Score/ex) ranking, right-aligned P1 · 94% / S1 · 100% / S2 · 81% roll badges, Mute Seller action, and clickable inline Wiki links.',
      tag: 'Best Value',
      tagTone: 'good',
      scope: 'tabs',
      section: 'market',
      subtab: 'results',
    },
    {
      id: 'rd_market_results_outlier',
      column: 'rd-market',
      name: 'Market › Results (Mute Seller & 3x Lowball Cluster Guard)',
      filePath: 'Market / Results / Outlier Guard',
      description: 'Subtle Low outlier badge + "3x lowball listings from 1 acct" cluster note and 1-click Mute Seller action with undoable hidden-seller bar.',
      tag: 'Outlier Guard',
      tagTone: 'warn',
      scope: 'tabs',
      section: 'market',
      subtab: 'results',
      protoInit: { marketResultId: 'dusk_tether' },
    },
    {
      id: 'rd_market_history',
      column: 'rd-market',
      name: 'Market › Saved & History (Folders, Share/Import & Live Watch Max 3)',
      filePath: 'Market / History',
      description: 'Saved Search Folders (All / Leveling / Early Maps / Endgame), Share / Import Folder tray, and interactive Live Watch (Max 3) toggles with 2/3 active counter.',
      tag: 'Live Watch 2/3',
      tagTone: 'good',
      scope: 'tabs',
      section: 'market',
      subtab: 'history',
    },
    {
      id: 'rd_market_catalog',
      column: 'rd-market',
      name: 'Market › Economy Catalog (Exalt & Chaos Rates)',
      filePath: 'Market / Catalog',
      description: 'Horizontal-only PoE2 economy table (1 div ≈ 327 ex, 1 chaos ≈ 13.4 ex) with clickable item Wiki links and 7d deltas.',
      tag: 'Economy',
      tagTone: 'neutral',
      scope: 'tabs',
      section: 'market',
      subtab: 'catalog',
    },
    {
      id: 'rd_db_search_item',
      column: 'rd-database',
      name: 'Database › Unique & Wiki Nav Strip (← Back to Market)',
      filePath: 'Database / Search / WikiNavHistory',
      description: 'Top Wiki navigation strip (<- Back to Market, Back/Forward, breadcrumb trail), all 10 category pills, Sort & Tradeable controls, inline Wiki links, and Copy Regex (37/248).',
      tag: 'Back to Market',
      tagTone: 'good',
      scope: 'tabs',
      section: 'database',
      subtab: 'search',
      dbEntry: 'coming_calamity',
      protoInit: {
        wikiNav: {
          stack: ['herald_of_ash', 'coming_calamity'],
          index: 1,
          origin: {
            section: 'market',
            subtab: 'results',
            label: 'Back to Market',
            marketResultId: 'azcapa_girdle',
          },
        },
      },
    },
    {
      id: 'rd_db_search_socketables',
      column: 'rd-database',
      name: 'Database › Socketables (Weapon vs Armour Soul Cores & Runes)',
      filePath: 'Database / Search / Socketables',
      description: 'Soul Core of Azcapa and Greater Iron Rune showing exact Martial Weapon vs Wand/Staff vs Armour slot lines with clickable Spirit and Trial of Chaos links.',
      tag: 'Socketables',
      tagTone: 'good',
      scope: 'tabs',
      section: 'database',
      subtab: 'search',
      dbFilter: 'socketable',
      dbEntry: 'soul_core_azcapa',
    },
    {
      id: 'rd_db_search_mechanics',
      column: 'rd-database',
      name: 'Database › PoE2 Mechanics Glossary (Zero PoE1 Rules)',
      filePath: 'Database / Search / Mechanics',
      description: 'Verified PoE2 1.0 mechanics (Heavy Stun, Spirit, Armour Break, Presence 4m, Flammability Ignite, Honour, Deflection) with anti-self-link inline cross-references.',
      tag: 'Mechanics',
      tagTone: 'info',
      scope: 'tabs',
      section: 'database',
      subtab: 'search',
      dbFilter: 'mechanic',
      dbEntry: 'heavy_stun',
    },
    {
      id: 'rd_db_search_crafting',
      column: 'rd-database',
      name: 'Database › Crafting & 3-Emotion Amulet Anoints',
      filePath: 'Database / Search / Crafting & Anoints',
      description: 'Ordered 3-Emotion Amulet Anoint Recipes (Distilled Greed -> Distilled Paranoia -> Distilled Paranoia = Open Mind) alongside Omens and Breach Catalysts.',
      tag: '3-Emotion Anoint',
      tagTone: 'warn',
      scope: 'tabs',
      section: 'database',
      subtab: 'search',
      dbFilter: 'crafting',
      dbEntry: 'open_mind',
    },
    {
      id: 'rd_db_search_boss',
      column: 'rd-database',
      name: 'Database › Bosses & Trials (Simulacrum & Pinnacle Drops)',
      filePath: 'Database / Search / Bosses & Trials',
      description: 'Simulacrum (Kosis & Omniphobia), The King in the Mists, and Trial of the Sekhemas with clickable signature drops (Megalomaniac, Ingenuity, Temporalis).',
      tag: 'Pinnacle',
      tagTone: 'bad',
      scope: 'tabs',
      section: 'database',
      subtab: 'search',
      dbFilter: 'boss',
      dbEntry: 'simulacrum',
    },
    {
      id: 'rd_db_inspect',
      column: 'rd-database',
      name: 'Database › Inspect (Archetype Waystone Safety & <=248 Regex)',
      filePath: 'Database / Inspect',
      description: 'Interactive Life / CI / MoM / HC / Crit Waystone evaluator with One-Shot Triangle lethal combo card and 1-click <=248-char Stash Regex presets.',
      tag: 'Waystone + Regex',
      tagTone: 'bad',
      scope: 'tabs',
      section: 'database',
      subtab: 'inspect',
    },
    {
      id: 'rd_db_history',
      column: 'rd-database',
      name: 'Database › History',
      filePath: 'Database / History',
      description: 'Full-width color-coded lookup history with inset row dividers past fixed-width category tags.',
      tag: 'History',
      tagTone: 'neutral',
      scope: 'tabs',
      section: 'database',
      subtab: 'history',
    },
    {
      id: 'rd_dungeons_live',
      column: 'rd-dungeons-notes',
      name: 'Dungeons › Live Run (Net Liquid Div/Hr, Listed Tabs & Stash Regex)',
      filePath: 'Dungeons / Live Run',
      description: 'Net-of-Cost Liquid Div/Hr (Run Cost + Liquid Only filter), My Listed Tabs Value snapshot button, and Saved Stash Regex 1-click paste chips (<246 chars).',
      tag: 'F7 / F8',
      tagTone: 'good',
      scope: 'tabs',
      section: 'dungeons',
      subtab: 'live',
    },
    {
      id: 'rd_dungeons_rankings',
      column: 'rd-dungeons-notes',
      name: 'Dungeons › Farming Rankings',
      filePath: 'Dungeons / Rankings',
      description: 'Horizontal-only farming leaderboard comparing Value/hr, Fastest Clear, and XP efficiency.',
      tag: 'Leaderboard',
      tagTone: 'info',
      scope: 'tabs',
      section: 'dungeons',
      subtab: 'rankings',
    },
    {
      id: 'rd_notebook',
      column: 'rd-dungeons-notes',
      name: 'Notebook › My Notes',
      filePath: 'Notebook',
      description: 'Focused one-word Notebook with S/M/L text scale switcher, Pin HUD, and >= 3:1 bordered editor.',
      tag: 'Notebook',
      tagTone: 'neutral',
      scope: 'tabs',
      section: 'notebook',
      subtab: 'notes',
    },
    {
      id: 'rd_filters_templates',
      column: 'rd-filters',
      name: 'Filters › Templates (All Defense Focus, Sync Build & PoE2 Cloud)',
      filePath: 'Filters / Templates',
      description: 'All 7 defense focus pills (All | Armour | Evasion | ES | AR+EV | AR+ES | EV+ES), Sync from Build button, and Sync to PoE2 Cloud beside Install to PoE2.',
      tag: '1-Click Install',
      tagTone: 'good',
      scope: 'tabs',
      section: 'filters',
      subtab: 'templates',
    },
    {
      id: 'rd_filters_customize',
      column: 'rd-filters',
      name: 'Filters › Customize (Search, N Modified Undo, Chancing & Split Mechanics)',
      filePath: 'Filters / Customize',
      description: 'Rule search (>=3:1 border), N modified diff filter with per-row Undo, Chancing Bases preview, split Ritual/Delirium/Breach/Expedition rows, Rare Tier 4-5/5, Salvage, Dynamic Waystone floor & rarity-scoped Pins.',
      tag: 'Customize',
      tagTone: 'info',
      scope: 'tabs',
      section: 'filters',
      subtab: 'customize',
    },
    {
      id: 'rd_filters_style',
      column: 'rd-filters',
      name: 'Filters › Style & Sound (Test Sound & Voice Callouts)',
      filePath: 'Filters / Style & Sound',
      description: '6 built-in visual ground-label themes, Test Sound button, and Voice Callouts sound pack pill alongside Crisp/Classic/Subtle/Muted.',
      tag: 'Style & Sound',
      tagTone: 'info',
      scope: 'tabs',
      section: 'filters',
      subtab: 'style',
    },
    {
      id: 'rd_filters_preview',
      column: 'rd-filters',
      name: 'Filters › Preview (Plain-English Summary & Chancing Target)',
      filePath: 'Filters / Preview',
      description: 'Plain-English rule summary band + simulated Wraeclast ground preview with Normal Stellar Amulet -> Chances Astramentis target preview.',
      tag: 'Simulator',
      tagTone: 'good',
      scope: 'tabs',
      section: 'filters',
      subtab: 'preview',
    },
    {
      id: 'rd_settings_general',
      column: 'rd-settings',
      name: 'Settings › General (Smart Inline Prices Default On)',
      filePath: 'Settings / General',
      description: 'Live "Show smart prices next to item names" toggle (enabled by default), 24px section gaps, clean 1-column setting rows, open 2-col keyboard shortcuts table, and Exit control.',
      tag: 'General',
      tagTone: 'info',
      scope: 'tabs',
      section: 'settings',
      subtab: 'general',
    },
    {
      id: 'rd_settings_custom',
      column: 'rd-settings',
      name: 'Settings › Customisations',
      filePath: 'Settings / Customisations',
      description: 'Dark/Light appearance tiles, 7 accents, Floating Top Bar off by default, and About & Updates.',
      tag: 'Customisations',
      tagTone: 'good',
      scope: 'tabs',
      section: 'settings',
      subtab: 'customisations',
    },
    {
      id: 'rd_watch_hit_stash',
      column: 'rd-overlays',
      name: 'Live Search Watch Hit & Stash Cell Highlight',
      filePath: 'Floating Overlays / [WATCH] Hit + 12×12 / 24×24 Quad Grid',
      description: 'Floating [WATCH] live search hit card with 1-click Hideout button and roll-perfection badges paired with an interactive 12×12 / 24×24 Quad stash cell indicator.',
      tag: 'WATCH + Stash',
      tagTone: 'good',
      scope: 'overlays',
      dims: '720×340',
      section: 'market',
      subtab: 'results',
      protoInit: {
        watchPopupMode: true,
        stashGridMode: '12x12',
        stashCellCol: 7,
        stashCellRow: 4,
      },
    },
    {
      id: 'rd_popovers',
      column: 'rd-overlays',
      name: 'Market › Trade Status & 7-Mode 0-HTTP Smart Sort Popovers',
      filePath: 'Solid Floating Popovers / 0-HTTP Sort',
      description: 'Grounded opaque popovers with 5 Trade Status modes, 7 instant 0-HTTP ranking modes (Best Value Score/ex, Score, Price Ex-equiv, DPS, Defense, Newest), and weighted stat steppers.',
      tag: 'Popovers',
      tagTone: 'info',
      scope: 'modals',
      section: 'market',
      subtab: 'results',
      overlay: 'popovers',
    },
    {
      id: 'rd_modal_poe',
      column: 'rd-overlays',
      name: 'PoE2 Account Privacy & Security Consent Modal',
      filePath: 'High-Contrast Security Gate',
      description: 'Single-header mandatory privacy notice before connecting a PoE2 account for Instant Buyout Hideout travel (zero manual session paste).',
      tag: 'Security Gate',
      tagTone: 'warn',
      scope: 'modals',
      section: 'settings',
      subtab: 'general',
      overlay: 'poe-consent',
    },
    {
      id: 'rd_data_states',
      column: 'rd-overlays',
      name: 'Data States › Skeleton, Empty & 4-Tier Rate-Limit Pacing',
      filePath: 'v1.2.0 State Contract (AS-W02)',
      description: 'Layout-matched loading skeleton, typed No-Match empty state with Clear filters CTA, and 4-tier GGG X-Rate-Limit soft-ramp pacing & recovery banner.',
      tag: '4-State Contract',
      tagTone: 'accent',
      scope: 'states',
      section: 'database',
      subtab: 'states',
    },
  ];

  /* ---------- Database Rendering Helpers ---------- */

  function renderDbMatchThumb(e) {
    if (e.art) {
      return `<span class="rd-match-thumb rd-match-thumb--${e.tone}"><img src="${e.art}" alt="" width="28" height="28" /></span>`;
    }
    return `<span class="rd-match-thumb rd-match-thumb--${e.tone} rd-txt-${e.txtTone}">${svg(e.icon || 'shield', 'rd-svg')}</span>`;
  }

  function renderDbMatchRow(e, isSelected, proto) {
    const inlinePrice = getSmartDbPrice(e);
    return `
      <button type="button" class="rd-match-row${isSelected ? ' is-selected' : ''}" data-rd-db-entry="${e.id}" aria-pressed="${Boolean(isSelected)}">
        ${renderDbMatchThumb(e)}
        <div class="rd-match-body">
          <div class="rd-match-head">
            <span class="rd-match-name rd-txt-${e.txtTone}">${escapeHtml(e.name)}</span>
            ${renderInlinePriceBadge(inlinePrice, proto)}
          </div>
          <div class="rd-match-meta">
            <span class="rd-match-tag rd-chip--${e.tagTone}">${escapeHtml(e.catBadge)}</span>
            <span class="rd-match-reason">${escapeHtml(e.reason)}</span>
          </div>
        </div>
      </button>
    `;
  }

  function renderWikiNavStrip(wikiNav) {
    const hasOrigin = Boolean(wikiNav?.origin);
    const stack = wikiNav?.stack || [];
    const idx = typeof wikiNav?.index === 'number' ? wikiNav.index : -1;
    if (!hasOrigin && stack.length <= 1) return '';

    const canBack = idx > 0;
    const canFwd = idx >= 0 && idx < stack.length - 1;
    const start = Math.max(0, stack.length - 4);
    const visibleCrumbs = stack.slice(start);

    return `
      <nav class="rd-wiki-nav" aria-label="Wiki navigation history" data-el="Database › Wiki Navigation Strip">
        <div class="rd-wiki-nav__left">
          ${hasOrigin ? `
            <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-wiki-origin title="Restore previous screen">
              ${svg('arrowLeft', 'rd-svg rd-svg--xs')}
              <span>${escapeHtml(wikiNav.origin.label)}</span>
            </button>
          ` : ''}
          <button type="button" class="rd-wiki-nav__step" data-rd-wiki-back ${canBack ? '' : 'disabled'} aria-label="Back in wiki history" title="Back">
            ${svg('chevLeft', 'rd-svg rd-svg--xs')}
          </button>
          <button type="button" class="rd-wiki-nav__step" data-rd-wiki-fwd ${canFwd ? '' : 'disabled'} aria-label="Forward in wiki history" title="Forward">
            ${svg('chevRight', 'rd-svg rd-svg--xs')}
          </button>
          <div class="rd-wiki-crumbs">
            ${visibleCrumbs
              .map((entryId, offset) => {
                const realIdx = start + offset;
                const entry = DB_BY_ID.get(entryId);
                const label = entry ? entry.name.split('(')[0].trim() : entryId;
                const isCur = realIdx === idx;
                return `
                  ${offset > 0 ? `<span class="rd-wiki-crumb-sep" aria-hidden="true">${svg('chevRight', 'rd-svg rd-svg--xs')}</span>` : ''}
                  <button type="button" class="rd-wiki-crumb${isCur ? ' is-current' : ''}" data-rd-wiki-crumb="${realIdx}" ${isCur ? 'aria-current="page"' : ''}>${escapeHtml(label)}</button>
                `;
              })
              .join('')}
          </div>
        </div>
      </nav>
    `;
  }

  function renderRelatedRow(e) {
    const rel = (e.related || []).map((id) => DB_BY_ID.get(id)).filter(Boolean);
    if (!rel.length) return '';
    return `
      <div class="rd-col">
        <span class="rd-caption">Related entries</span>
        <div class="rd-related-row">
          ${rel
            .map(
              (r) => `
                <button type="button" class="rd-filter-chip rd-filter-chip--sm" data-rd-wiki-link="${escapeAttr(r.id)}">
                  <span>${escapeHtml(r.name.split('(')[0].trim())}</span>
                </button>
              `,
            )
            .join('')}
        </div>
      </div>
    `;
  }

  function renderDbActionFooter(e) {
    const rx = buildEntryStashRegex(e);
    return `
      <div class="rd-row rd-row--push" data-el="Database Inspector › Action Bar">
        <div class="rd-row rd-row--tight">
          ${e.buyable ? `
            <button type="button" class="rd-btn rd-btn--xs rd-btn--primary" data-rd-shop-entry="${escapeAttr(e.name.split('(')[0].trim())}">
              <span>Shop Market</span>
              ${svg('arrowRight', 'rd-svg rd-svg--xs')}
            </button>
          ` : `
            <button type="button" class="rd-btn rd-btn--xs" data-rd-nav="database:inspect">
              <span>Waystone &amp; Regex</span>
            </button>
          `}
          <button type="button" class="rd-btn rd-btn--xs" data-rd-copy-btn="Copied (${rx.len}/248)" title="${escapeAttr(rx.regex)}">
            ${svg('copy', 'rd-svg rd-svg--xs')}
            <span>Copy Regex (${rx.len}/248)</span>
          </button>
        </div>
      </div>
    `;
  }

  function renderDbInspector(e, proto) {
    const seen = new Set();
    const link = (txt) => linkWikiHtml(txt, { excludeId: e.id, seen });
    const inlinePrice = getSmartDbPrice(e);

    const header = `
      <div class="rd-detail-head">
        <div class="rd-row rd-row--start rd-row--tight">
          <h4 class="rd-detail-title rd-txt-${e.txtTone}">${escapeHtml(e.name)}</h4>
          ${renderInlinePriceBadge(inlinePrice, proto)}
        </div>
        <div class="rd-spec-strip">
          <span class="rd-chip rd-chip--${e.tagTone}">${escapeHtml(e.catBadge)} · ${escapeHtml(e.tag)}</span>
          ${(e.specsInline || []).map((s) => `<span>${link(s)}</span>`).join('')}
        </div>
      </div>
    `;

    if (e.kind === 'item') {
      return `
        ${header}
        <div class="rd-scroll-pane">
          <div class="${e.art ? 'rd-art-detail' : 'rd-col'}">
            ${e.art ? `
              <div class="rd-art-frame rd-art-frame--${e.tone}" data-el="Database Inspector › Large Artwork">
                <img src="${e.art}" alt="${escapeAttr(e.name)}" width="64" height="80" />
              </div>
            ` : ''}
            <div class="rd-col">
              <div class="rd-detail-sub rd-txt-strong">${link(e.defences)}</div>
              <div class="rd-band rd-band--warn" data-el="Database Inspector › Grants Skill Box">
                <span class="rd-band__title rd-txt-warn">Implicit &amp; granted effects</span>
                ${(e.grants || []).map((g) => `<div class="rd-band__line">${link(g)}</div>`).join('')}
              </div>
            </div>
          </div>
          <div class="rd-col">
            <span class="rd-caption">Stats and interactions</span>
            <ul class="rd-mod-list">
              ${(e.mods || []).map((m) => `<li class="rd-mod-line"><span>${link(m)}</span></li>`).join('')}
            </ul>
          </div>
          <div class="rd-band rd-band--${e.whereTone}" data-el="Database Inspector › Where to Find">
            <span class="rd-band__title rd-txt-${e.whereTone}">${escapeHtml(e.whereTitle)}</span>
            ${(e.whereLines || []).map((l) => `<div class="rd-band__line">${link(l)}</div>`).join('')}
          </div>
          ${renderRelatedRow(e)}
        </div>
        ${renderDbActionFooter(e)}
      `;
    }

    if (e.kind === 'socketable') {
      return `
        ${header}
        <div class="rd-scroll-pane">
          <div class="rd-band rd-band--accent" data-el="Database Inspector › Socketable Slot Breakdown">
            <span class="rd-band__title rd-txt-accent">Socketed effect by equipment slot</span>
            <div class="rd-spec-table">
              ${(e.slotStats || [])
                .map(
                  ([slot, effect]) => `
                    <div class="rd-spec-row">
                      <span class="rd-spec-k">${escapeHtml(slot)}</span>
                      <span class="rd-spec-v">${link(effect)}</span>
                    </div>
                  `,
                )
                .join('')}
            </div>
          </div>
          <div class="rd-col">
            <span class="rd-caption">Rules and reforging</span>
            <ul class="rd-mod-list">
              ${(e.mods || []).map((m) => `<li class="rd-mod-line"><span>${link(m)}</span></li>`).join('')}
            </ul>
          </div>
          <div class="rd-band rd-band--${e.whereTone}">
            <span class="rd-band__title rd-txt-${e.whereTone}">${escapeHtml(e.whereTitle)}</span>
            ${(e.whereLines || []).map((l) => `<div class="rd-band__line">${link(l)}</div>`).join('')}
          </div>
          ${renderRelatedRow(e)}
        </div>
        ${renderDbActionFooter(e)}
      `;
    }

    if (e.kind === 'crafting') {
      return `
        ${header}
        <div class="rd-scroll-pane">
          ${e.anointOrder ? `
            <div class="rd-band rd-band--warn" data-el="Database Inspector › Ordered 3-Emotion Recipe">
              <span class="rd-band__title rd-txt-warn">Ordered 3-Emotion Decanter recipe</span>
              <div class="rd-anoint-steps">
                ${e.anointOrder
                  .map(
                    (em, idx) => `
                      <span class="rd-anoint-pill">
                        <span class="rd-anoint-idx">${idx + 1}.</span>
                        <span>${linkExactOrText(em, e.id)}</span>
                      </span>
                    `,
                  )
                  .join('')}
              </div>
            </div>
          ` : ''}
          <div class="rd-spec-table">
            ${(e.specs || [])
              .map(
                ([k, v]) => `
                  <div class="rd-spec-row">
                    <span class="rd-spec-k">${escapeHtml(k)}</span>
                    <span class="rd-spec-v">${link(v)}</span>
                  </div>
                `,
              )
              .join('')}
          </div>
          <div class="rd-col">
            <span class="rd-caption">Crafting behavior</span>
            <ul class="rd-mod-list">
              ${(e.mods || []).map((m) => `<li class="rd-mod-line"><span>${link(m)}</span></li>`).join('')}
            </ul>
          </div>
          <div class="rd-band rd-band--${e.whereTone}">
            <span class="rd-band__title rd-txt-${e.whereTone}">${escapeHtml(e.whereTitle)}</span>
            ${(e.whereLines || []).map((l) => `<div class="rd-band__line">${link(l)}</div>`).join('')}
          </div>
          ${renderRelatedRow(e)}
        </div>
        ${renderDbActionFooter(e)}
      `;
    }

    if (e.kind === 'gem' || e.kind === 'mechanic') {
      return `
        ${header}
        <div class="rd-scroll-pane">
          <div class="${e.art ? 'rd-art-detail' : 'rd-col'}">
            ${e.art ? `
              <div class="rd-art-frame rd-art-frame--${e.tone}" data-el="Database Inspector › Gem Artwork">
                <img src="${e.art}" alt="${escapeAttr(e.name)}" width="64" height="64" />
              </div>
            ` : ''}
            <div class="rd-spec-table">
              ${(e.specs || [])
                .map(
                  ([k, v]) => `
                    <div class="rd-spec-row">
                      <span class="rd-spec-k">${escapeHtml(k)}</span>
                      <span class="rd-spec-v">${link(v)}</span>
                    </div>
                  `,
                )
                .join('')}
            </div>
          </div>
          ${e.desc ? `<p class="rd-subtext">${link(e.desc)}</p>` : ''}
          <div class="rd-col">
            <span class="rd-caption">PoE2 1.0 interactions</span>
            <ul class="rd-mod-list">
              ${(e.mods || []).map((m) => `<li class="rd-mod-line"><span>${link(m)}</span></li>`).join('')}
            </ul>
          </div>
          <div class="rd-band rd-band--${e.whereTone}">
            <span class="rd-band__title rd-txt-${e.whereTone}">${escapeHtml(e.whereTitle)}</span>
            ${(e.whereLines || []).map((l) => `<div class="rd-band__line">${link(l)}</div>`).join('')}
          </div>
          ${renderRelatedRow(e)}
        </div>
        ${renderDbActionFooter(e)}
      `;
    }

    if (e.kind === 'quest' || e.kind === 'reward') {
      return `
        ${header}
        <div class="rd-scroll-pane">
          <div class="rd-spec-table">
            ${(e.specs || [])
              .map(
                ([k, v]) => `
                  <div class="rd-spec-row">
                    <span class="rd-spec-k">${escapeHtml(k)}</span>
                    <span class="rd-spec-v">${link(v)}</span>
                  </div>
                `,
              )
              .join('')}
          </div>
          <div class="rd-band rd-band--good">
            <span class="rd-band__title rd-txt-good">${escapeHtml(e.rewardTitle)}</span>
            ${(e.rewardLines || []).map((l) => `<div class="rd-band__line">${link(l)}</div>`).join('')}
          </div>
          <div class="rd-col">
            <span class="rd-caption">Walkthrough steps</span>
            <ol class="rd-step-list">
              ${(e.steps || []).map((st, idx) => `<li class="rd-step-item"><span class="rd-step-num">${idx + 1}.</span><span>${link(st)}</span></li>`).join('')}
            </ol>
          </div>
          ${renderRelatedRow(e)}
        </div>
        ${renderDbActionFooter(e)}
      `;
    }

    // Boss & Trial entries
    return `
      ${header}
      <div class="rd-scroll-pane">
        <div class="rd-spec-table">
          ${(e.specs || [])
            .map(
              ([k, v]) => `
                <div class="rd-spec-row">
                  <span class="rd-spec-k">${escapeHtml(k)}</span>
                  <span class="rd-spec-v">${link(v)}</span>
                </div>
              `,
            )
            .join('')}
        </div>
        <div class="rd-col">
          <span class="rd-caption">Signature drops (click to inspect in Database)</span>
          <div class="rd-list-rows">
            ${(e.drops || [])
              .map(
                (d) => `
                  <button type="button" class="rd-listing-row" data-rd-wiki-link="${escapeAttr(d.id)}">
                    <span class="rd-seller-col rd-txt-unique rd-txt-strong">${escapeHtml(d.label)}</span>
                    <span class="rd-price-col rd-price-col--end">${escapeHtml(d.price)}</span>
                  </button>
                `,
              )
              .join('')}
          </div>
        </div>
        <div class="rd-band rd-band--${e.whereTone}">
          <span class="rd-band__title rd-txt-${e.whereTone}">${escapeHtml(e.whereTitle)}</span>
          ${(e.whereLines || []).map((l) => `<div class="rd-band__line">${link(l)}</div>`).join('')}
        </div>
        ${renderRelatedRow(e)}
      </div>
      ${renderDbActionFooter(e)}
    `;
  }

  /* ---------- Main Screen Body Renderer ---------- */

  function renderBodyContent(section, subtab, ctx) {
    const proto = getProto(ctx);

    /* ---------- 1. MARKET › PRICE CHECK ---------- */
    if (section === 'market' && subtab === 'price') {
      const pcSeen = new Set();
      const backToPopupBtn = proto.cameFromPopup
        ? `<button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-popup-back title="Collapse back to Minimal Beside-Item Popup">${svg('arrowLeft', 'rd-svg rd-svg--xs')}<span>Minimal Popup</span></button>`
        : '';

      const renderFilterBaseMicro = (baseName) => {
        const pins = Array.isArray(proto.filterPins) ? proto.filterPins : DEFAULT_PROTO.filterPins;
        const found = pins.find((p) => p.name.toLowerCase() === baseName.toLowerCase());
        const isPinned = Boolean(found && found.action !== 'Hide');
        const isHidden = Boolean(found && found.action === 'Hide');
        return `
          <span class="rd-filter-micro" data-el="Price Check › Filter Pin/Hide Base">
            <span class="rd-filter-micro__lbl">Filter:</span>
            <button type="button" class="rd-btn rd-btn--xs ${isPinned ? 'rd-btn--accent' : 'rd-btn--ghost'}" aria-pressed="${isPinned}" data-rd-base-filter="pin:${escapeAttr(baseName)}">${svg('pin', 'rd-svg rd-svg--xs')}<span>${isPinned ? 'Base Pinned' : 'Pin Base'}</span></button>
            <button type="button" class="rd-btn rd-btn--xs ${isHidden ? 'rd-btn--danger' : 'rd-btn--ghost'}" aria-pressed="${isHidden}" data-rd-base-filter="hide:${escapeAttr(baseName)}"><span>${isHidden ? 'Base Hidden' : 'Hide Base'}</span></button>
          </span>
        `;
      };

      const renderSampleSwitcher = (activeId) => `
        <div class="rd-tabs" role="tablist" aria-label="Price Check item sample" data-el="Price Check › Sample Switcher">
          <button type="button" role="tab" aria-selected="${activeId === 'stormstring_bow'}" class="rd-tab-btn${activeId === 'stormstring_bow' ? ' is-on' : ''}" data-rd-pc-sample="stormstring_bow">Weapon</button>
          <button type="button" role="tab" aria-selected="${activeId === 'woe_wrap'}" class="rd-tab-btn${activeId === 'woe_wrap' ? ' is-on' : ''}" data-rd-pc-sample="woe_wrap">Armour</button>
          <button type="button" role="tab" aria-selected="${activeId === 'bramble_bond'}" class="rd-tab-btn${activeId === 'bramble_bond' ? ' is-on' : ''}" data-rd-pc-sample="bramble_bond">Belt</button>
          <button type="button" role="tab" aria-selected="${activeId === 'chaos_orb_alva'}" class="rd-tab-btn${activeId === 'chaos_orb_alva' ? ' is-on' : ''}" data-rd-pc-sample="chaos_orb_alva">Currency</button>
        </div>
      `;

      if (proto.priceCheckItem === 'unid_ornate_plate') {
        const unidInlinePrice = getSmartItemPrice({
          name: 'Ornate Plate — Unidentified (Tier 4)',
          identified: false,
          rarity: 'rare',
        });
        return `
          <header class="rd-masthead rd-masthead--rare" data-el="Price Check › Unidentified Item Title Hero">
            <div class="rd-masthead__head">
              <span class="rd-masthead__art rd-masthead__art--bad rd-txt-bad">
                ${svg('shield', 'rd-svg')}
              </span>
              <div class="rd-masthead__main">
                <div class="rd-masthead__top">
                  <h2 class="rd-masthead__title">Ornate Plate</h2>
                  ${renderInlinePriceBadge(unidInlinePrice, proto)}
                  <span class="rd-chip rd-chip--bad">Unidentified (Tier 4)</span>
                  <span class="rd-chip rd-chip--rare">Rare Body Armour</span>
                </div>
                <div class="rd-spec-strip">
                  <span>Armour <strong>412</strong></span>
                  <span>iLvl <strong>79</strong></span>
                  <span>Tier <strong>4 Unidentified</strong></span>
                </div>
              </div>
              <div class="rd-row rd-row--tight">
                ${backToPopupBtn}
                <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-pc-sample="stormstring_bow">Inspect identified sample</button>
              </div>
            </div>
            <div class="rd-masthead__constraints">
              ${renderFilterBaseMicro('Ornate Plate')}
            </div>
          </header>

          <section class="rd-sheet" data-el="Price Check › Unidentified Guard State">
            <div class="rd-col">
              <h3 class="rd-sec-title">Unidentified item — modifiers are hidden until identified, so no price is shown</h3>
              <p class="rd-subtext">Exalted-UI skips modifier and economy pricing on unidentified equipment so unrolled Tier 4 drops never display misleading prices. Identify the item in-game with a Scroll of Wisdom (or Doryani in town) and press Ctrl + D again, or search unrolled Ornate Plate crafting bases.</p>
            </div>
            <div class="rd-row rd-row--end">
              <button type="button" class="rd-btn rd-btn--sm" data-rd-pc-sample="woe_wrap">Preview identified Woe Wrap</button>
              <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-popup-shop="unidentified">Shop Base</button>
            </div>
          </section>
        `;
      }

      if (proto.priceCheckItem === 'chaos_orb_alva') {
        const tier = ALVA_STACK_TIERS.find((t) => t.id === proto.alvaStackTier) || ALVA_STACK_TIERS[1];
        const [liqLabel, liqVol] = tier.liquidity.split(' · ');
        const chaosPrice = getSmartItemPrice({ name: 'Chaos Orb', identified: true, rarity: 'currency' });
        return `
          <div class="rd-section">
            <div class="rd-row">
              ${renderSampleSwitcher('chaos_orb_alva')}
              ${backToPopupBtn || '<span class="rd-sec-meta">Alva Currency Exchange</span>'}
            </div>

            <header class="rd-masthead rd-masthead--rare" data-el="Price Check › Stackable Currency Hero">
            <div class="rd-masthead__head">
              <span class="rd-masthead__art rd-masthead__art--rare rd-txt-warn">
                ${svg('gem', 'rd-svg')}
              </span>
              <div class="rd-masthead__main">
                <div class="rd-masthead__top">
                  <h2 class="rd-masthead__title rd-txt-warn">Chaos Orb</h2>
                  ${renderInlinePriceBadge(chaosPrice, proto)}
                  <span class="rd-chip rd-chip--accent">Alva Exchange</span>
                  <span class="rd-chip">Stack 50 in tab</span>
                </div>
                <div class="rd-spec-strip">
                  <span>Unit Rate <strong>${escapeHtml(tier.unitRate)}</strong></span>
                  <span>1 div ≈ <strong>24.4 chaos</strong></span>
                  <span>Multiplier <strong>${tier.qty}×</strong></span>
                </div>
              </div>
            </div>

            <div class="rd-masthead__constraints" data-el="Price Check › Alva Stack Multipliers">
              <span class="rd-masthead__filters-lbl rd-txt-accent">Alva Stack</span>
              <div class="rd-tabs" role="tablist" aria-label="Alva Exchange stack multiplier">
                ${ALVA_STACK_TIERS.map(
                  (t) => `
                    <button type="button" role="tab" aria-selected="${proto.alvaStackTier === t.id}" class="rd-tab-btn${proto.alvaStackTier === t.id ? ' is-on' : ''}" data-rd-alva-tier="${t.id}">${escapeHtml(t.label)}</button>
                  `,
                ).join('')}
              </div>
              ${renderFilterBaseMicro('Chaos Orb')}
            </div>
          </header>
          </div>

          <section class="rd-sheet" data-el="Price Check › Alva Exchange Quote & Orderbook">
            <div class="rd-kpi-strip">
              <div class="rd-kpi-cell">
                <span class="rd-kpi-cell__k">Alva quote (${tier.qty}×)</span>
                <span class="rd-kpi-cell__v rd-txt-warn">${escapeHtml(tier.totalPrice)}</span>
                <span class="rd-delta">${escapeHtml(tier.delta)} · ${escapeHtml(tier.unitRate)}</span>
              </div>
              <div class="rd-kpi-cell">
                <span class="rd-kpi-cell__k">Est. Gold Fee</span>
                <span class="rd-kpi-cell__v">${escapeHtml(tier.goldFee)}</span>
                <span class="rd-age-col">250 Gold / unit</span>
              </div>
              <div class="rd-kpi-cell">
                <span class="rd-kpi-cell__k">Liquidity</span>
                <span class="rd-kpi-cell__v rd-txt-${tier.liquidityTone}">${escapeHtml(liqLabel)}</span>
                <span class="rd-age-col">${escapeHtml(liqVol || 'Instant fill')} · Alva fill</span>
              </div>
            </div>

            <div class="rd-list-rows rd-list-rows--inset-dot" data-el="Price Check › Alva Ratio Depth">
              ${tier.orders
                .map(
                  (ord, idx) => `
                    <div class="rd-listing-row">
                      <span class="rd-leading-dot"><span class="rd-dot rd-dot--${idx === 0 ? 'good' : 'muted'}"></span></span>
                      <span class="rd-price-col">${escapeHtml(ord.ratio)}</span>
                      <span class="rd-seller-col rd-txt-strong">${escapeHtml(ord.desk)} <span class="rd-age-col">(${escapeHtml(ord.stock)})</span></span>
                      <span class="rd-age-col">Fee ${escapeHtml(ord.fee)}</span>
                      <button type="button" class="rd-btn rd-btn--xs ${idx === 0 ? 'rd-btn--accent' : 'rd-btn--ghost'}" data-rd-copy-btn="Ratio copied">Copy ratio</button>
                    </div>
                  `,
                )
                .join('')}
            </div>

            <div class="rd-row">
              <span class="rd-age-col">Alva Exchange rates refreshed 12s ago · 0 whisper friction</span>
              <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-copy-btn="Copied Alva order">Copy ${tier.qty}× Alva Ratio</button>
            </div>
          </section>
        `;
      }

      const isBow = proto.priceCheckItem === 'stormstring_bow';
      const isWoeWrap = proto.priceCheckItem === 'woe_wrap';
      const activeStats = isBow
        ? proto.stats
        : proto.stats.some((s) => s.id === 'phys_pct')
          ? [
              { id: 'life', label: '+# to maximum Life (94)', min: 80, step: 5, on: true, tier: 'P1', rollPct: 94 },
              { id: 'eleres', label: '+#% Total Elemental Resistance (Pseudo, 68%)', min: 55, step: 5, on: true, tier: 'S1', rollPct: 100 },
              { id: 'spirit', label: '+# to Spirit (34)', min: 28, step: 2, on: true, tier: 'P2', rollPct: 81 },
              { id: 'stun', label: '#% increased Stun Threshold against Heavy Stun (28%)', min: 22, step: 2, on: false, tier: 'S3', rollPct: 64 },
            ]
          : proto.stats;
      const enabledCount = activeStats.filter((s) => s.on).length;
      const matchPot = Boolean(proto.matchPotential);
      const matchCount = Math.max(6, (isBow ? (matchPot ? 19 : 34) : isWoeWrap ? (matchPot ? 22 : 36) : 64) - (enabledCount - 2) * 8);
      const estLow = isBow
        ? (matchPot ? 245 : 145) + (enabledCount - 2) * 18
        : isWoeWrap
          ? Math.max(12, (matchPot ? 38 : 18) + (enabledCount - 3) * 4)
          : 85 + (enabledCount - 2) * 11;
      const estHigh = isBow ? estLow + 30 : isWoeWrap ? estLow + 9 : estLow + 10;
      const estRangeLabel = `${estLow}–${estHigh} ex`;
      const itemTitle = isBow ? 'Stormstring' : isWoeWrap ? 'Woe Wrap' : 'Bramble Bond';
      const itemBase = isBow ? 'Expert Dualstring Bow' : isWoeWrap ? 'Ornate Plate' : 'Linen Belt';
      const smartHeaderPrice = getSmartItemPrice({
        name: itemTitle,
        identified: true,
        rarity: 'rare',
        evaluatedPrice: estRangeLabel,
      });
      const tradeObj = TRADE_MODES.find((m) => m.id === proto.tradeMode) || TRADE_MODES[0];
      const hasPotential = isBow || isWoeWrap;
      const potentialHeadline = isBow ? '320 DPS → 461 Potential' : '486 Armour → 682 Potential';
      const potentialDetail = isBow ? '2× Greater Iron Rune (+44%)' : '2× Greater Iron Rune (+40%)';

      return `
        <div class="rd-section">
          <div class="rd-row">
            ${renderSampleSwitcher(proto.priceCheckItem)}
            <div class="rd-row rd-row--tight" data-el="Price Check › Quick Links">
              ${backToPopupBtn}
              <button type="button" class="rd-btn rd-btn--xs rd-btn--good" data-rd-quick-log="${escapeAttr(itemTitle)}" data-rd-copy-btn="Logged">${svg('plus', 'rd-svg rd-svg--xs')}<span>Log drop</span></button>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-wiki-link="${isBow ? 'expert_dualstring_bow' : isWoeWrap ? 'heroic_armour' : 'linen_belt'}">Wiki</button>
            </div>
          </div>

          <header class="rd-masthead rd-masthead--rare" data-el="Price Check › Item Title Hero">
          <div class="rd-masthead__head">
            <span class="rd-masthead__art rd-masthead__art--rare">
              ${isBow
                ? `<span class="rd-txt-rare">${svg('swords', 'rd-svg')}</span>`
                : isWoeWrap
                  ? `<span class="rd-txt-rare">${svg('shield', 'rd-svg')}</span>`
                  : `<span class="rd-txt-rare">${svg('tag', 'rd-svg')}</span>`}
            </span>
            <div class="rd-masthead__main">
              <div class="rd-masthead__top">
                <h2 class="rd-masthead__title rd-txt-rare">${escapeHtml(itemTitle)}</h2>
                ${renderInlinePriceBadge(smartHeaderPrice, proto)}
                <span class="rd-masthead__base">${isWoeWrap ? escapeHtml(itemBase) : linkExactOrText(itemBase)}</span>
                <span class="rd-chip rd-chip--rare">Rare</span>
                <span class="rd-chip rd-chip--good">${linkExactOrText(isBow ? 'Greater Iron Rune' : 'Soul Core of Azcapa')}</span>
              </div>
              <div class="rd-spec-strip">
                <span>iLvl <strong>${isBow ? 79 : isWoeWrap ? 79 : 78}</strong></span>
                ${isBow
                  ? `<span>pDPS <strong>${matchPot ? '461 (Q20+Runes)' : '320'}</strong></span><span><strong>0</strong> Open P · <strong>1</strong> Open S</span>`
                  : isWoeWrap
                    ? `<span>Armour <strong>${matchPot ? '682 (Q20+Runes)' : '486'}</strong></span><span><strong>1</strong> Open P · <strong>0</strong> Open S</span>`
                    : `<span>Anoint <strong>${linkExactOrText('Open Mind')}</strong></span><span><strong>1</strong> Open P · <strong>1</strong> Open S</span>`}
              </div>
            </div>
          </div>

          ${hasPotential ? `
            <div class="rd-potential-strip" data-el="Price Check › Max Crafted Potential (Q20 + Runes)">
              <div class="rd-potential-copy" title="${escapeAttr(potentialDetail)}">
                <span class="rd-potential-val${matchPot ? ' is-active' : ''}">${escapeHtml(potentialHeadline)}</span>
                <span class="rd-chip rd-chip--mono">Q20 + Runes</span>
              </div>
              <button type="button" class="rd-filter-chip rd-filter-chip--sm${matchPot ? ' is-on' : ''}" aria-pressed="${matchPot}" data-rd-toggle-potential>
                ${svg('sliders', 'rd-svg rd-svg--xs')}
                <span>Match Potential</span>
              </button>
            </div>
          ` : ''}

          <div class="rd-masthead__constraints" data-el="Price Check › Item Constraints">
            <span class="rd-masthead__filters-lbl rd-txt-rare">Filters</span>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--good">iLvl ${isWoeWrap || isBow ? '79+' : '78+'}</button>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--bad">NOT Corrupted</button>
            ${renderFilterBaseMicro(itemBase)}
          </div>
        </header>
        </div>

        <section class="rd-sheet" data-el="Price Check › Full-Width Estimate & Seller Listings">
          <div class="rd-val-header">
            <div class="rd-val-primary">
              <div class="rd-row rd-row--start rd-row--nowrap">
                <span class="rd-caption">${matchPot && hasPotential ? 'Crafted potential cluster' : 'Fair-value cluster'}</span>
                <span class="rd-delta">${isBow ? '+11.8% vs 7d' : isWoeWrap ? '+9.4% vs 7d' : '+14.2% vs 7d'}</span>
              </div>
              <span class="rd-kpi-figure">${estRangeLabel}</span>
            </div>
            <div class="rd-trend" data-el="Price Check › 7-Day Trend Graph">
              <span class="rd-trend__end">${isBow ? '132 ex' : isWoeWrap ? '16 ex' : '78 ex'}</span>
              <svg class="rd-trend__svg" viewBox="0 0 100 30" preserveAspectRatio="none" role="img" aria-label="7-day price trend rising">
                <title>7-day price rising</title>
                <path d="M2,25 L22,22 L42,19 L62,14 L80,9 L98,5 L98,29 L2,29 Z" fill="var(--rd-good-soft)" />
                <polyline fill="none" stroke="var(--rd-good)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" points="2,25 22,22 42,19 62,14 80,9 98,5" />
                <circle cx="98" cy="5" r="2.6" fill="var(--rd-good)" />
              </svg>
              <span class="rd-trend__end rd-trend__end--now">${estLow} ex</span>
            </div>
            <button type="button" class="rd-btn rd-btn--sm" data-rd-open-overlay="popovers" data-el="Price Check › Trade Status Selector">
              <span>${escapeHtml(tradeObj.short)}</span>
              ${svg('chevDown', 'rd-svg rd-svg--xs')}
            </button>
          </div>

          <div class="rd-list-rows rd-list-rows--inset-dot" data-el="Price Check › Full-Width Seller Listings">
            <div class="rd-listing-row">
              <span class="rd-leading-dot"><span class="rd-dot rd-dot--warn" title="Whisper-only price outlier"></span></span>
              <span class="rd-price-col">${isBow ? '35 ex' : isWoeWrap ? '5 ex' : '22 ex'}</span>
              <span class="rd-seller-col"><span class="rd-txt-strong">FixerVault</span> <span class="rd-chip rd-chip--warn">3× lowball · 1 acct</span></span>
              <span class="rd-age-col">Whisper · 4d</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-mute-seller="FixerVault">${proto.mutedSellers.includes('FixerVault') ? 'Muted' : 'Mute'}</button>
            </div>
            <div class="rd-listing-row">
              <span class="rd-leading-dot"><span class="rd-dot rd-dot--good" title="Instant Buyout"></span></span>
              <span class="rd-price-col">${estLow} ex</span>
              <span class="rd-seller-col rd-txt-strong">${isBow ? 'DeadeyeForge' : isWoeWrap ? 'IronBastion' : 'EmberKeep'}</span>
              <span class="rd-age-col">Buyout · ${isWoeWrap ? '6m' : '18m'}</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-copy-btn="Traveling">Travel</button>
            </div>
            <div class="rd-listing-row">
              <span class="rd-leading-dot"><span class="rd-dot rd-dot--good" title="Instant Buyout"></span></span>
              <span class="rd-price-col">${isBow ? `${estLow + 14} ex` : isWoeWrap ? `${estLow + 2} ex` : '7 chaos'}</span>
              <span class="rd-seller-col"><span class="rd-txt-strong">${isBow ? 'VaalFletcher' : isWoeWrap ? 'WraeclastForge' : 'WraeclastShop'}</span>${!isBow && !isWoeWrap ? ' <span class="rd-age-col">(≈94 ex)</span>' : ''}</span>
              <span class="rd-age-col">Buyout · ${isWoeWrap ? '24m' : '2h'}</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-copy-btn="Traveling">Travel</button>
            </div>
            <div class="rd-listing-row">
              <span class="rd-leading-dot"><span class="rd-dot rd-dot--good" title="Instant Buyout"></span></span>
              <span class="rd-price-col">${isBow ? `${estLow + 26} ex` : isWoeWrap ? `${estLow + 5} ex` : `${estLow + 12} ex`}</span>
              <span class="rd-seller-col rd-txt-strong">${isWoeWrap ? 'OriathVault' : 'VaalMerchant'}</span>
              <span class="rd-age-col">Buyout · ${isWoeWrap ? '1h' : '3h'}</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-copy-btn="Traveling">Travel</button>
            </div>
          </div>

          <div class="rd-row">
            <span class="rd-age-col">Showing 4 of ${matchCount} collapsed sellers (1 div ≈ 327 ex)</span>
            <button type="button" class="rd-btn rd-btn--xs" data-rd-nav="market:results">
              <span>Inspect in Market</span>
              ${svg('arrowRight', 'rd-svg rd-svg--xs')}
            </button>
          </div>
        </section>

        <section class="rd-section" data-el="Price Check › Structured Stat Filters">
          <div class="rd-row">
            <div class="rd-row rd-row--tight">
              <h3 class="rd-sec-title">Stat filters</h3>
              <div class="rd-tabs" role="group" aria-label="Stat group mode">
                ${STAT_GROUP_MODES.map(
                  (gm) => `
                    <button type="button" class="rd-tab-btn${proto.priceGroupMode === gm.id ? ' is-on' : ''}" data-rd-pc-group="${gm.id}">${gm.label}</button>
                  `,
                ).join('')}
              </div>
            </div>
            <div class="rd-tabs" role="tablist" aria-label="Filter preset">
              <button type="button" role="tab" aria-selected="${proto.pricePreset === 'smart'}" class="rd-tab-btn${proto.pricePreset === 'smart' ? ' is-on' : ''}" data-rd-preset="smart">Smart</button>
              <button type="button" role="tab" aria-selected="${proto.pricePreset === 'strict'}" class="rd-tab-btn${proto.pricePreset === 'strict' ? ' is-on' : ''}" data-rd-preset="strict">Strict</button>
              <button type="button" role="tab" aria-selected="${proto.pricePreset === 'base'}" class="rd-tab-btn${proto.pricePreset === 'base' ? ' is-on' : ''}" data-rd-preset="base">Base</button>
            </div>
          </div>

          <div class="rd-stat-list" data-el="Price Check › Stat Filter Rows">
            ${activeStats
              .map(
                (st) => `
                  <div class="rd-stat-row${st.on ? ' is-on' : ''}">
                    <div class="rd-stat-toggle">
                      <button type="button" class="rd-chk" role="checkbox" aria-checked="${st.on}" data-rd-stat-toggle="${st.id}" aria-label="Toggle ${escapeAttr(st.label)}">
                        ${st.on ? svg('check', 'rd-svg rd-svg--xs') : ''}
                      </button>
                      <span class="rd-stat-txt">${linkWikiHtml(st.label, { seen: pcSeen })}</span>
                    </div>
                    ${renderRollBadge(st.tier, st.rollPct)}
                    <span class="rd-stepper">
                      <button type="button" class="rd-stepper__btn" data-rd-stat-step="${st.id}:-1" aria-label="Decrease minimum for ${escapeAttr(st.label)}">${svg('minus', 'rd-svg rd-svg--xs')}</button>
                      <input type="text" inputmode="numeric" class="rd-stepper__input" data-rd-stat-input="${st.id}" value="${st.min}" aria-label="Minimum value for ${escapeAttr(st.label)}" />
                      <button type="button" class="rd-stepper__btn" data-rd-stat-step="${st.id}:1" aria-label="Increase minimum for ${escapeAttr(st.label)}">${svg('plus', 'rd-svg rd-svg--xs')}</button>
                    </span>
                  </div>
                `,
              )
              .join('')}
          </div>

          <div class="rd-row rd-row--end">
            <button type="button" class="rd-btn rd-btn--primary" data-rd-nav="market:results">Search Trade2</button>
          </div>
        </section>
      `;
    }

    /* ---------- 2. MARKET › SEARCH (PoB2 Import, Shorthand, Smart Presets, AND/COUNT/WEIGHT/NOT & Equippability) ---------- */
    if (section === 'market' && subtab === 'search') {
      const tradeObj = TRADE_MODES.find((m) => m.id === proto.tradeMode) || TRADE_MODES[0];
      const activeSmart = SMART_WEIGHT_PRESETS.find((p) => p.id === proto.smartPreset) || SMART_WEIGHT_PRESETS[0];
      const activeGroupMode = STAT_GROUP_MODES.find((g) => g.id === proto.statGroupMode) || STAT_GROUP_MODES[2];
      const parsedTokens = parseMarketShorthand(proto.marketQuery);
      const eq = proto.eqFilters;

      return `
        <section class="rd-sheet rd-sheet--compact" data-el="Market Search › Shorthand, PoB2 Import & Smart Presets">
          <div class="rd-field">
            <div class="rd-row">
              <label class="rd-label" for="rdMarketQuery">Shorthand query, item name, or base type</label>
              <div class="rd-row rd-row--tight">
                <button type="button" class="rd-btn rd-btn--xs ${proto.pobImportOpen ? 'rd-btn--accent' : ''}" aria-expanded="${Boolean(proto.pobImportOpen)}" data-rd-toggle-pob>
                  ${svg('download', 'rd-svg rd-svg--xs')}
                  <span>Import PoB2 Code</span>
                </button>
              </div>
            </div>
            <input
              id="rdMarketQuery"
              type="text"
              class="rd-input rd-market-shorthand-input"
              value="${escapeAttr(proto.marketQuery)}"
              placeholder="belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65"
              data-el="Market Search › Query Input"
            />
            <div class="rd-shorthand-hint">
              <span>Syntax:</span>
              <button type="button" class="rd-code-btn" data-rd-shorthand="belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65">belt life 80 res 60 &lt;=50ex !corrupted</button>
              <button type="button" class="rd-code-btn" data-rd-shorthand="boots ms 25 res 50 spirit 20 <=1div">boots ms 25 res 50 &lt;=1div</button>
            </div>
          </div>

          ${proto.pobImportOpen ? `
            <div class="rd-inline-tray" data-el="Market Search › PoB2 Code Import Tray">
              <div class="rd-row">
                <span class="rd-caption">Paste Path of Building 2 share code to pre-fill equipped gear &amp; attribute caps</span>
                <button type="button" class="rd-code-btn" data-rd-pob-load>Load sample Deadeye</button>
              </div>
              <div class="rd-inline-tray__row">
                <input
                  type="text"
                  class="rd-input rd-input--sm"
                  data-rd-pob-input
                  value="${escapeAttr(proto.pobCodeDraft || '')}"
                  placeholder="eNrtW1tv2zYU_isE..."
                  aria-label="Path of Building 2 export code"
                />
                <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-pob-load>Import build</button>
              </div>
            </div>
          ` : ''}

          ${proto.pobImported ? `
            <div class="rd-band" data-el="Market Search › PoB2 Equipped Gear & Shop Slot Upgrade">
              <div class="rd-row">
                <span class="rd-band__title">PoB2 Build: ${escapeHtml(POB2_SAMPLE_BUILD.name)}</span>
                <span class="rd-sec-meta">1-click Shop Slot Upgrade</span>
              </div>
              <span class="rd-age-col">${escapeHtml(POB2_SAMPLE_BUILD.summary)}</span>
              <div class="rd-cat-strip">
                ${POB2_SAMPLE_BUILD.slots
                  .map(
                    (sl) => `
                      <button type="button" class="rd-filter-chip rd-filter-chip--sm${proto.pobActiveSlot === sl.id ? ' is-on' : ''}" aria-pressed="${proto.pobActiveSlot === sl.id}" data-rd-pob-slot="${sl.id}" title="Equipped: ${escapeAttr(sl.current)}">
                        ${escapeHtml(sl.chipLabel)}
                      </button>
                    `,
                  )
                  .join('')}
              </div>
            </div>
          ` : ''}

          ${parsedTokens.length ? `
            <div class="rd-cat-strip" data-el="Market Search › Parsed Shorthand Tokens">
              ${parsedTokens.map((t) => `<span class="rd-chip rd-chip--${t.tone}">${escapeHtml(t.label)}</span>`).join('')}
            </div>
          ` : ''}

          <div class="rd-col">
            <div class="rd-row">
              <span class="rd-caption">1-click smart weight presets (auto-sorts by Best Value Score/ex)</span>
            </div>
            <div class="rd-cat-strip" data-el="Market Search › Smart Weight Presets">
              ${SMART_WEIGHT_PRESETS.map(
                (p) => `
                  <button type="button" class="rd-filter-chip rd-filter-chip--sm${proto.smartPreset === p.id ? ' is-on' : ''}" aria-pressed="${proto.smartPreset === p.id}" data-rd-smart-preset="${p.id}">
                    ${escapeHtml(p.label)}
                  </button>
                `,
              ).join('')}
            </div>
          </div>

          <div class="rd-meta-grid" data-el="Market Search › Core Filter Bar">
            <div class="rd-meta-cell">
              <span class="rd-meta-cell__k">Category</span>
              <span class="rd-meta-cell__v">${escapeHtml(activeSmart.category)}</span>
            </div>
            <div class="rd-meta-cell">
              <span class="rd-meta-cell__k">Listed age</span>
              <button type="button" class="rd-meta-select" data-rd-cycle-age title="Cycle listed age filter">
                <span>${escapeHtml(proto.listedAge === 'Any' ? 'Any time' : `<= ${proto.listedAge}`)}</span>
                ${svg('chevDown', 'rd-svg rd-svg--xs')}
              </button>
            </div>
            <div class="rd-meta-cell">
              <span class="rd-meta-cell__k">Trade status</span>
              <button type="button" class="rd-meta-select rd-txt-accent" data-rd-open-overlay="popovers">
                <span>${escapeHtml(tradeObj.short)}</span>
                ${svg('chevDown', 'rd-svg rd-svg--xs')}
              </button>
            </div>
            <div class="rd-meta-cell">
              <span class="rd-meta-cell__k">Collapse sellers</span>
              <button type="button" role="switch" aria-checked="${proto.collapseSellers}" aria-label="Collapse listings by seller account" class="rd-switch" data-rd-switch="collapseSellers"><span class="rd-switch__knob"></span></button>
            </div>
          </div>
        </section>

        <section class="rd-section" data-el="Market Search › Stat Group Modes">
          <div class="rd-row">
            <div class="rd-row rd-row--tight">
              <h3 class="rd-sec-title">Stat group</h3>
              <div class="rd-tabs" role="tablist" aria-label="Stat group mode">
                ${STAT_GROUP_MODES.map(
                  (gm) => `
                    <button type="button" role="tab" aria-selected="${proto.statGroupMode === gm.id}" class="rd-tab-btn${proto.statGroupMode === gm.id ? ' is-on' : ''}" data-rd-stat-group-mode="${gm.id}">${gm.label}</button>
                  `,
                ).join('')}
              </div>
            </div>
            <span class="rd-sec-meta">${proto.statGroupMode === 'WEIGHT' ? `Min sum ${activeSmart.minSum}` : proto.statGroupMode === 'COUNT' ? 'Min 2 of 3' : activeGroupMode.desc}</span>
          </div>

          <div class="rd-sheet rd-sheet--compact">
            ${proto.statGroupMode === 'NOT' ? `
              <div class="rd-list-rows">
                <div class="rd-listing-row"><span class="rd-chip rd-chip--bad">NOT</span><span class="rd-seller-col">Corrupted / Mirrored (blocks Omen of Whittling &amp; socket edits)</span></div>
                <div class="rd-listing-row"><span class="rd-chip rd-chip--bad">NOT</span><span class="rd-seller-col">+# to Light Radius / #% reduced Attribute Requirements</span></div>
              </div>
            ` : `
              <div class="rd-list-rows">
                ${activeSmart.weights
                  .map(
                    (w) => `
                      <div class="rd-listing-row">
                        <span class="rd-chip rd-chip--accent rd-chip--mono">${proto.statGroupMode === 'WEIGHT' ? w.weight : proto.statGroupMode}</span>
                        <span class="rd-seller-col">${linkWikiHtml(w.name)}</span>
                        <span class="rd-age-col">min ${w.min}</span>
                      </div>
                    `,
                  )
                  .join('')}
              </div>
            `}
          </div>
        </section>

        <section class="rd-section" data-el="Market Search › Progressive Equipment & Equippability Filters">
          <div class="rd-row">
            <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-toggle-equip aria-expanded="${proto.showEquipFilters}">
              ${svg(proto.showEquipFilters ? 'chevDown' : 'chevRight', 'rd-svg rd-svg--xs')}
              <span>Equipment, defense &amp; character equippability filters</span>
            </button>
            <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-nav="market:results">Search Market</button>
          </div>

          ${proto.showEquipFilters ? `
            <div class="rd-sheet rd-sheet--compact">
              <div class="rd-eq-grid">
                <label class="rd-mini-field"><span class="rd-mini-label">Min pDPS</span><input type="text" class="rd-mini-input" data-rd-eq="pdps" value="${escapeAttr(eq.pdps)}" placeholder="Any" /></label>
                <label class="rd-mini-field"><span class="rd-mini-label">Total DPS</span><input type="text" class="rd-mini-input" data-rd-eq="totalDps" value="${escapeAttr(eq.totalDps)}" placeholder="Any" /></label>
                <label class="rd-mini-field"><span class="rd-mini-label">AR / EV / ES</span><input type="text" class="rd-mini-input" data-rd-eq="ar" value="${escapeAttr(eq.ar)}" placeholder="Min EHP" /></label>
                <label class="rd-mini-field"><span class="rd-mini-label">Block / Spirit</span><input type="text" class="rd-mini-input" data-rd-eq="spirit" value="${escapeAttr(eq.spirit)}" placeholder="25+" /></label>
                <label class="rd-mini-field"><span class="rd-mini-label">Max Req Lv</span><input type="text" class="rd-mini-input" data-rd-eq="maxLv" value="${escapeAttr(eq.maxLv)}" placeholder="65" /></label>
                <label class="rd-mini-field"><span class="rd-mini-label">Max Str</span><input type="text" class="rd-mini-input" data-rd-eq="maxStr" value="${escapeAttr(eq.maxStr)}" placeholder="120" /></label>
                <label class="rd-mini-field"><span class="rd-mini-label">Max Dex / Int</span><input type="text" class="rd-mini-input" data-rd-eq="maxDex" value="${escapeAttr(eq.maxDex)}" placeholder="Any" /></label>
                <label class="rd-mini-field"><span class="rd-mini-label">Open P / Open S</span><input type="text" class="rd-mini-input" data-rd-eq="openP" value="${escapeAttr(eq.openP ? `${eq.openP}P / 0S` : '')}" placeholder="1P / 0S" /></label>
              </div>
            </div>
          ` : ''}
        </section>
      `;
    }

    /* ---------- 3. MARKET › RESULTS (0-HTTP Multi-Sort, Roll Badges, Mute Seller & Outlier Guard) ---------- */
    if (section === 'market' && subtab === 'results') {
      const sorted = sortMarketListings(MARKET_RESULTS_DATA, proto.sortMode);
      const sel = sorted.find((x) => x.id === proto.marketResultId) || sorted[0];
      const tradeObj = TRADE_MODES.find((m) => m.id === proto.tradeMode) || TRADE_MODES[0];
      const activeSortObj = MARKET_SORT_MODES.find((m) => m.id === proto.sortMode) || MARKET_SORT_MODES[0];
      const inspectorSeen = new Set();
      const isSelMuted = proto.mutedSellers.includes(sel.seller);

      return `
        <div class="rd-group rd-group--fill">
          <div class="rd-toolbar" data-el="Market Results › Toolbar">
            <div class="rd-row rd-row--tight">
              ${proto.cameFromPopup ? `
                <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-popup-back title="Return to Minimal Beside-Item Popup">
                  ${svg('arrowLeft', 'rd-svg rd-svg--xs')}
                  <span>Minimal Popup</span>
                </button>
              ` : ''}
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-nav="market:search">
                ${svg('chevLeft', 'rd-svg rd-svg--xs')}
                <span>Filters</span>
              </button>
              <span class="rd-sec-meta">184 collapsed · 0-HTTP</span>
            </div>
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--xs" data-rd-open-overlay="popovers" data-el="Market Results › Trade Status Trigger">
                <span>${escapeHtml(tradeObj.short)}</span>
                ${svg('chevDown', 'rd-svg rd-svg--xs')}
              </button>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-open-overlay="popovers" title="Sort: ${escapeAttr(activeSortObj.label)}" data-el="Market Results › Smart Sort Trigger">
                <span>Sort: ${escapeHtml(activeSortObj.short)}</span>
                ${svg('chevDown', 'rd-svg rd-svg--xs')}
              </button>
            </div>
          </div>

          ${proto.mutedSellers.length ? `
            <div class="rd-undo-bar" role="status" data-el="Market Results › Muted Sellers Undo Bar">
              <span class="rd-subtext">Muted ${proto.mutedSellers.length} seller account${proto.mutedSellers.length > 1 ? 's' : ''} (${escapeHtml(proto.mutedSellers.join(', '))}).</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-unmute-all>Undo mute</button>
            </div>
          ` : ''}

          <div class="rd-master-detail">
            <div class="rd-list-col" data-el="Market Results › Ranked Listings">
              <div class="rd-row rd-row--nowrap">
                <span class="rd-caption">1 div ≈ 327 ex</span>
                <button type="button" class="rd-code-btn" data-rd-cycle-sort title="Instant 0-HTTP local re-sort">Cycle sort</button>
              </div>
              <div class="rd-scroll-pane rd-scroll-pane--list">
                ${sorted
                  .map((item) => {
                    const itemMuted = proto.mutedSellers.includes(item.seller);
                    return `
                      <button type="button" class="rd-match-row${item.id === sel.id ? ' is-selected' : ''}" data-rd-market-item="${item.id}" aria-pressed="${item.id === sel.id}">
                        <span class="rd-match-thumb rd-match-thumb--${item.isOutlier ? 'bad' : 'warn'}"><img src="${item.base === 'Heroic Armour' ? '/renders/icons/b_chain_mail.png' : '/renders/icons/b_linen_belt.png'}" alt="" width="28" height="28" /></span>
                        <div class="rd-match-body">
                          <div class="rd-match-head">
                            <span class="rd-match-name rd-txt-rare">${escapeHtml(item.name)}</span>
                            <span class="rd-price-col rd-price-col--end">${escapeHtml(item.price)}</span>
                          </div>
                          <div class="rd-match-meta">
                            ${itemMuted
                              ? `<span class="rd-match-tag rd-chip--bad">Muted</span>`
                              : item.isOutlier
                                ? `<span class="rd-match-tag rd-chip--warn">Low outlier</span>`
                                : `<span class="rd-match-tag rd-chip--accent">${item.valuePerEx.toFixed(2)}/ex</span>`}
                            <span class="rd-match-reason">Score ${item.score}${item.currency !== 'ex' ? ` · ≈${item.normEx} ex` : ''} · ${escapeHtml(item.age)}</span>
                          </div>
                        </div>
                      </button>
                    `;
                  })
                  .join('')}
              </div>
            </div>

            <div class="rd-inspector" data-el="Market Results › Listing Inspector">
              <div class="rd-detail-head">
                <div class="rd-row">
                  <h4 class="rd-detail-title rd-txt-rare">${escapeHtml(sel.name)}</h4>
                  <div class="rd-row rd-row--tight">
                    ${sel.isOutlier
                      ? `<span class="rd-chip rd-chip--warn">Low outlier</span>`
                      : `<span class="rd-chip rd-chip--good rd-chip--mono">${sel.valuePerEx.toFixed(2)} /ex</span>`}
                    <span class="rd-chip rd-chip--accent rd-chip--mono">Score ${sel.score}</span>
                  </div>
                </div>
                <div class="rd-spec-strip">
                  <span>${linkExactOrText(sel.base)}</span>
                  <span>iLvl <strong>${sel.ilvl}</strong></span>
                  <span>Lv <strong>${sel.reqLv}</strong></span>
                  <span><strong>${sel.openPrefixes}</strong> Open P · <strong>${sel.openSuffixes}</strong> Open S</span>
                  ${sel.socketable ? `<span>Socket: <strong>${linkExactOrText(sel.socketable)}</strong></span>` : ''}
                </div>
              </div>

              <div class="rd-scroll-pane">
                ${sel.isOutlier ? `
                  <div class="rd-band rd-band--warn" data-el="Market Results › Price Outlier & Cluster Note">
                    <div class="rd-row rd-row--start rd-row--nowrap rd-row--tight">
                      ${svg('alertTriangle', 'rd-svg rd-svg--xs rd-txt-warn')}
                      <span class="rd-band__title rd-txt-warn">${escapeHtml(sel.clusterNote || '3× lowball listings from 1 acct')}</span>
                    </div>
                    <div class="rd-band__line">${escapeHtml(sel.outlierReason)}</div>
                  </div>
                ` : ''}

                <ul class="rd-mod-list" data-el="Market Results › Tiered Modifiers with Roll-Perfection Badges">
                  ${sel.mods
                    .map(([txt, tier, rollPct]) => `<li class="rd-mod-line"><span>${linkWikiHtml(txt, { seen: inspectorSeen })}</span>${renderRollBadge(tier, rollPct)}</li>`)
                    .join('')}
                </ul>

                <div class="rd-diff-grid" data-el="Market Results › Compare vs Equipped">
                  <div class="rd-band rd-band--good">
                    <span class="rd-band__title rd-txt-good">Gains vs equipped</span>
                    <div class="rd-band__line">${linkWikiHtml(sel.gains, { seen: inspectorSeen })}</div>
                  </div>
                  <div class="rd-band">
                    <span class="rd-band__title rd-txt-muted">Tradeoffs</span>
                    <div class="rd-band__line">${linkWikiHtml(sel.losses, { seen: inspectorSeen })}</div>
                  </div>
                </div>
              </div>

              <div class="rd-col rd-row--push" data-el="Market Results › Seller Actions">
                <div class="rd-row">
                  <span class="rd-detail-sub">${escapeHtml(sel.seller)} — ${escapeHtml(sel.buyout)} (${escapeHtml(sel.age)})</span>
                  <span class="rd-price-col rd-price-col--end">${escapeHtml(sel.price)}${sel.currency !== 'ex' ? ` (≈${sel.normEx} ex)` : ''}</span>
                </div>
                <div class="rd-row">
                  <div class="rd-row rd-row--tight rd-row--start">
                    ${sel.buyout === 'Instant buyout'
                      ? `<button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-copy-btn="Traveling">Travel to Hideout</button>`
                      : ''}
                    <button type="button" class="rd-btn rd-btn--sm${sel.buyout !== 'Instant buyout' ? ' rd-btn--primary' : ''}" data-rd-copy-btn="Whisper sent">Whisper seller</button>
                  </div>
                  <button type="button" class="rd-btn rd-btn--xs ${isSelMuted ? 'rd-btn--danger' : 'rd-btn--ghost'}" data-rd-mute-seller="${escapeAttr(sel.seller)}" title="Hide listings from ${escapeAttr(sel.seller)}">
                    ${svg('volumeX', 'rd-svg rd-svg--xs')}
                    <span>${isSelMuted ? 'Muted' : 'Mute seller'}</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      `;
    }

    /* ---------- 4. MARKET › HISTORY & SAVED SEARCHES ---------- */
    if (section === 'market' && subtab === 'history') {
      const seen = new Set();
      const savedAll = Array.isArray(proto.savedSearches) ? proto.savedSearches : DEFAULT_PROTO.savedSearches;
      const activeWatchCount = savedAll.filter((s) => s.watching).length;
      const activeFolder = proto.savedFolder || 'All';
      const visibleSaved = activeFolder === 'All' ? savedAll : savedAll.filter((s) => s.folder === activeFolder);

      const historyItems = [
        {
          titleHtml: `<span class="rd-txt-rare rd-txt-strong">Stormstring</span> <span class="rd-txt-muted">(${linkExactOrText('Expert Dualstring Bow')})</span>`,
          price: getSmartItemPrice({ name: 'Stormstring', identified: true, rarity: 'rare', evaluatedPrice: '145–175 ex' }),
          identified: true,
          date: 'Dec 31',
          actAttr: 'data-rd-pc-open="stormstring_bow"',
          actLabel: 'Price check',
        },
        {
          titleHtml: `<span class="rd-txt-rare rd-txt-strong">Woe Wrap</span> <span class="rd-txt-muted">(Ornate Plate)</span>`,
          price: getSmartItemPrice({ name: 'Woe Wrap', identified: true, rarity: 'rare', evaluatedPrice: '18–25 ex' }),
          identified: true,
          date: 'Dec 31',
          actAttr: 'data-rd-pc-open="woe_wrap"',
          actLabel: 'Price check',
        },
        {
          titleHtml: `<span class="rd-txt-unique rd-txt-strong">${linkExactOrText('Ingenuity')}</span> <span class="rd-txt-muted">(${linkExactOrText('Utility Belt')})</span>`,
          price: getSmartItemPrice({ name: 'Ingenuity', identified: true, rarity: 'unique' }),
          identified: true,
          date: 'Dec 31',
          actAttr: 'data-rd-nav="market:results"',
          actLabel: 'Open',
        },
        {
          titleHtml: `<span class="rd-txt-strong">Ornate Plate — Unidentified (Tier 4)</span>`,
          price: getSmartItemPrice({ name: 'Ornate Plate — Unidentified (Tier 4)', identified: false, rarity: 'rare' }),
          identified: false,
          date: 'Dec 31',
          actAttr: 'data-rd-pc-open="unid_ornate_plate"',
          actLabel: 'Inspect',
        },
      ];

      return `
        <section class="rd-section" data-el="Market History › Saved Searches, Folders & Live Watch">
          <div class="rd-row">
            <div class="rd-row rd-row--tight">
              <h3 class="rd-sec-title">Saved searches</h3>
              <span class="rd-chip ${activeWatchCount >= 3 ? 'rd-chip--warn' : 'rd-chip--good'} rd-chip--mono" data-el="Market History › Live Watch Counter">
                ${svg('bell', 'rd-svg rd-svg--xs')}
                <span>Live Watch · ${activeWatchCount}/3 active</span>
              </span>
            </div>
            <button type="button" class="rd-btn rd-btn--xs ${proto.shareImportOpen ? 'rd-btn--accent' : ''}" aria-expanded="${Boolean(proto.shareImportOpen)}" data-rd-toggle-share-folder>
              ${svg('share2', 'rd-svg rd-svg--xs')}
              <span>Share / Import Folder</span>
            </button>
          </div>

          <div class="rd-cat-strip" role="group" aria-label="Saved search folders" data-el="Market History › Saved Search Folders">
            ${SAVED_SEARCH_FOLDERS.map(
              (f) => `
                <button type="button" class="rd-filter-chip rd-filter-chip--sm${activeFolder === f ? ' is-on' : ''}" aria-pressed="${activeFolder === f}" data-rd-saved-folder="${escapeAttr(f)}">
                  ${escapeHtml(f)}
                </button>
              `,
            ).join('')}
          </div>

          ${proto.shareImportOpen ? `
            <div class="rd-inline-tray" data-el="Market History › Share / Import Folder Tray">
              <div class="rd-row">
                <span class="rd-caption">Export “${escapeHtml(activeFolder)}” folder or paste a teammate’s folder code</span>
                <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-copy-btn="Copied code">Copy folder share code</button>
              </div>
              <div class="rd-inline-tray__row">
                <input
                  type="text"
                  class="rd-input rd-input--sm"
                  data-rd-share-input
                  value="${escapeAttr(proto.shareImportDraft || '')}"
                  placeholder="exui-folder:v2:Endgame:eyJzZWFyY2hlcyI6W119"
                  aria-label="Import saved search folder code"
                />
                <button type="button" class="rd-btn rd-btn--xs" data-rd-import-folder>Import folder</button>
              </div>
            </div>
          ` : ''}

          <div class="rd-sheet rd-sheet--flush-list">
            <div class="rd-list-rows">
              ${visibleSaved
                .map((s) => {
                  const atMax = !s.watching && activeWatchCount >= 3;
                  return `
                    <div class="rd-listing-row">
                      <div class="rd-col rd-col--fill">
                        <div class="rd-txt-strong">${linkWikiHtml(s.title, { seen })}</div>
                        <div class="rd-row rd-row--start rd-row--tight">
                          <span class="rd-chip">${escapeHtml(s.folder)}</span>
                          <span class="rd-age-col">${escapeHtml(s.meta)}</span>
                        </div>
                      </div>
                      <div class="rd-watch-ctrl">
                        <span class="rd-watch-lbl${s.watching ? ' is-on' : ''}">${s.watching ? 'Watching' : atMax ? 'Max 3' : 'Watch'}</span>
                        <button
                          type="button"
                          role="switch"
                          aria-checked="${Boolean(s.watching)}"
                          aria-label="Toggle Live Watch for ${escapeAttr(s.title)}"
                          class="rd-switch"
                          ${atMax ? 'disabled title="Max 3 Live Watches active — pause one first"' : ''}
                          data-rd-toggle-watch="${escapeAttr(s.id)}"
                        ><span class="rd-switch__knob"></span></button>
                        <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-nav="market:results">Run</button>
                      </div>
                    </div>
                  `;
                })
                .join('')}
            </div>
          </div>
        </section>

        <section class="rd-section" data-el="Market History › Recent Price Checks & Searches">
          <h3 class="rd-sec-title">Recent price checks &amp; searches</h3>
          <div class="rd-sheet rd-sheet--flush-list">
            <div class="rd-list-rows">
              ${historyItems
                .map(
                  (h) => `
                    <div class="rd-listing-row">
                      <div class="rd-row rd-row--start rd-row--tight rd-col--fill">
                        <span class="rd-seller-col rd-seller-col--auto">${h.titleHtml}</span>
                        ${h.identified
                          ? renderInlinePriceBadge(h.price, proto)
                          : '<span class="rd-chip rd-chip--bad">Unidentified</span>'}
                      </div>
                      <span class="rd-age-col">${escapeHtml(h.date)}</span>
                      <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" ${h.actAttr}>${escapeHtml(h.actLabel)}</button>
                    </div>
                  `,
                )
                .join('')}
            </div>
          </div>
        </section>
      `;
    }

    /* ---------- 5. MARKET › CATALOG ---------- */
    if (section === 'market' && subtab === 'catalog') {
      return `
        <header class="rd-row">
          <h2 class="rd-heading">League economy catalog</h2>
          <span class="rd-sec-meta">1 div ≈ 327 ex · 1 chaos ≈ 13.4 ex</span>
        </header>
        <section class="rd-sheet rd-sheet--compact" data-el="Market Catalog › Economy Table">
          <table class="rd-table">
            <thead>
              <tr><th>Item (click for Wiki)</th><th>Category</th><th class="rd-num">Value</th><th class="rd-num">Change vs 7d</th></tr>
            </thead>
            <tbody>
              <tr><td class="rd-txt-strong">Divine Orb</td><td>Currency</td><td class="rd-num">327 ex</td><td class="rd-num rd-txt-good">+4.5% vs 7d</td></tr>
              <tr><td class="rd-txt-unique rd-txt-strong">${linkExactOrText('Ingenuity')}</td><td>Unique Belt</td><td class="rd-num">12.5 div</td><td class="rd-num rd-txt-good">+8.4% vs 7d</td></tr>
              <tr><td class="rd-txt-unique rd-txt-strong">${linkExactOrText('Omen of Whittling')}</td><td>Ritual Omen</td><td class="rd-num">4.8 div</td><td class="rd-num rd-txt-good">+12.0% vs 7d</td></tr>
              <tr><td class="rd-txt-good rd-txt-strong">${linkExactOrText('Soul Core of Azcapa')}</td><td>Socketable</td><td class="rd-num">64 ex</td><td class="rd-num rd-txt-good">+9.2% vs 7d</td></tr>
              <tr><td class="rd-txt-warn rd-txt-strong">${linkExactOrText('Distilled Greed')}</td><td>Delirium Emotion</td><td class="rd-num">12 ex</td><td class="rd-num rd-txt-bad">-3.1% vs 7d</td></tr>
            </tbody>
          </table>
        </section>
      `;
    }

    /* ---------- 6. DATABASE › DATA STATES SPECIMEN ---------- */
    if (section === 'database' && subtab === 'states') {
      return `
        <header class="rd-col">
          <h2 class="rd-heading">Async data states &amp; 4-tier rate-limit pacing</h2>
          <p class="rd-subtext--muted">Every data view implements layout-matched skeletons, typed empty states with recovery actions, and credential-scrubbed 4-tier GGG rate-limit pacing.</p>
        </header>

        <div class="rd-states-grid">
          <section class="rd-sheet" data-el="Data States › Loading Skeleton">
            <div class="rd-row">
              <h3 class="rd-sec-title">Loading skeleton</h3>
              <span class="rd-sec-meta">TTL LRU miss · fetching…</span>
            </div>
            <div class="rd-skel-stack" aria-label="Loading search matches">
              <div class="rd-skel-row">
                <span class="rd-skel-block rd-skel-thumb"></span>
                <div class="rd-col rd-col--fill">
                  <span class="rd-skel-block rd-skel-line rd-skel-w-75"></span>
                  <span class="rd-skel-block rd-skel-line--sm rd-skel-w-55"></span>
                </div>
              </div>
              <div class="rd-skel-row">
                <span class="rd-skel-block rd-skel-thumb"></span>
                <div class="rd-col rd-col--fill">
                  <span class="rd-skel-block rd-skel-line rd-skel-w-85"></span>
                  <span class="rd-skel-block rd-skel-line--sm rd-skel-w-45"></span>
                </div>
              </div>
              <div class="rd-skel-row">
                <span class="rd-skel-block rd-skel-thumb"></span>
                <div class="rd-col rd-col--fill">
                  <span class="rd-skel-block rd-skel-line rd-skel-w-60"></span>
                  <span class="rd-skel-block rd-skel-line--sm rd-skel-w-35"></span>
                </div>
              </div>
            </div>
          </section>

          <div class="rd-col rd-group">
            <section class="rd-sheet" data-el="Data States › Typed Empty State">
              <div class="rd-empty-box">
                <h3 class="rd-empty-box__title">No matches for “mirror belt”</h3>
                <p class="rd-empty-box__copy">No Path of Exile 2 entries match both your query and active category or Tradeable filters.</p>
                <button type="button" class="rd-btn rd-btn--sm rd-btn--accent" data-rd-nav="database:search">Clear filters</button>
              </div>
            </section>

            <section class="rd-sheet rd-sheet--bad" data-el="Data States › 3-Part Error Recovery">
              <div class="rd-row rd-row--start">
                ${svg('alertTriangle', 'rd-svg rd-svg--sm rd-txt-bad')}
                <span class="rd-band__title rd-txt-bad">Trade2 pacing active (bucket 14/15 · 300s)</span>
              </div>
              <p class="rd-band__line">Official pathofexile.com rate-limit bucket has 1 slot remaining; pacing next query by 4.2s to prevent a 300s lockout. Cached results stay visible.</p>
              <div class="rd-row rd-row--start">
                <button type="button" class="rd-btn rd-btn--xs rd-btn--danger" data-rd-copy-btn="Retrying">
                  ${svg('rotateCcw', 'rd-svg rd-svg--xs')}
                  <span>Retry belt search</span>
                </button>
              </div>
            </section>
          </div>
        </div>
      `;
    }

    /* ---------- 7. DATABASE › SEARCH (10 Categories, Sort, Tradeable, Anoints & WikiNavHistory) ---------- */
    if (section === 'database' && subtab === 'search') {
      const activeFilter = ctx.dbFilter || 'all';
      const rawQuery = ctx.dbQuery || '';
      const sortObj = DB_SORT_MODES.find((s) => s.id === proto.dbSort) || DB_SORT_MODES[0];
      const { entries: list, matchingAnoints } = searchDbCatalog(
        rawQuery,
        activeFilter,
        proto.dbTradeable,
        proto.dbSort,
      );
      const selected = list.find((e) => e.id === ctx.activeDbEntry) || list[0] || null;
      const navStripHtml = renderWikiNavStrip(proto.wikiNav);

      return `
        <div class="rd-group rd-group--fill">
          ${navStripHtml}

          <div class="rd-search-bar" data-el="Database Search › Search Bar">
            <input
              type="text"
              class="rd-input rd-db-search-input"
              value="${escapeAttr(rawQuery)}"
              placeholder="Search uniques, gems, mechanics, runes"
              aria-label="Database search"
            />
            <button type="button" class="rd-filter-chip${proto.dbTradeable ? ' is-on' : ''}" aria-pressed="${proto.dbTradeable}" data-rd-db-tradeable>Tradeable</button>
            <button type="button" class="rd-btn rd-btn--sm" data-rd-db-sort title="Cycle sort order">
              <span>Sort: ${escapeHtml(sortObj.label)}</span>
              ${svg('chevDown', 'rd-svg rd-svg--xs')}
            </button>
            ${rawQuery || activeFilter !== 'all' || proto.dbTradeable ? `
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-db-clear>Clear</button>
            ` : ''}
          </div>

          <div class="rd-cat-strip" data-el="Database Search › 10-Category Filter Pills">
            ${DB_FILTERS.map(
              (f) => `
                <button type="button" class="rd-filter-chip rd-filter-chip--sm${activeFilter === f.id ? ' is-on' : ''}" aria-pressed="${activeFilter === f.id}" data-rd-db-filter="${f.id}">${escapeHtml(f.label)}</button>
              `,
            ).join('')}
          </div>

          <div class="rd-master-detail">
            <div class="rd-list-col" data-el="Database Search › Matches Column">
              <div class="rd-row">
                <span class="rd-caption rd-db-count">${list.length} ${list.length === 1 ? 'entry' : 'entries'}</span>
                <span class="rd-sec-meta">0.24ms · offline</span>
              </div>
              <div class="rd-scroll-pane rd-scroll-pane--list rd-db-match-list">
                ${matchingAnoints.length ? `
                  <div class="rd-band rd-band--warn" data-el="Database Search › Matching 3-Emotion Anoints">
                    <span class="rd-band__title rd-txt-warn">3-Emotion Amulet Anoint${matchingAnoints.length > 1 ? 's' : ''}</span>
                    ${matchingAnoints
                      .slice(0, 2)
                      .map(
                        (ar) => `
                          <div class="rd-band__line">
                            <strong>${linkExactOrText(ar.notable)}</strong>: ${ar.emotions.map((em) => linkExactOrText(em)).join(' + ')}
                          </div>
                        `,
                      )
                      .join('')}
                  </div>
                ` : ''}

                ${list.length
                  ? list
                      .map((e) => renderDbMatchRow(e, Boolean(selected && e.id === selected.id), proto))
                      .join('')
                  : `
                    <div class="rd-empty-box">
                      <h4 class="rd-empty-box__title">No matches for “${escapeHtml(rawQuery)}”</h4>
                      <p class="rd-empty-box__copy">Try an acronym (ci, mom, hoa) or clear active category and Tradeable filters.</p>
                      <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-db-clear>Clear filters</button>
                    </div>
                  `}
              </div>
            </div>

            <div class="rd-inspector" data-el="Database Search › Rich Detail Inspector">
              ${selected
                ? renderDbInspector(selected, proto)
                : `
                  <div class="rd-empty-box">
                    <h4 class="rd-empty-box__title">Select an entry to inspect</h4>
                    <p class="rd-empty-box__copy">Pick any unique, gem, mechanic, socketable, crafting recipe, passive, quest, boss, or base to view PoE2 1.0 details.</p>
                  </div>
                `}
            </div>
          </div>
        </div>
      `;
    }

    /* ---------- 8. DATABASE › HISTORY ---------- */
    if (section === 'database' && subtab === 'history') {
      const calamityPrice = renderInlinePriceBadge(getSmartDbPrice(DB_BY_ID.get('coming_calamity')), proto);
      const azcapaPrice = renderInlinePriceBadge(getSmartDbPrice(DB_BY_ID.get('soul_core_azcapa')), proto);
      return `
        <section class="rd-section" data-el="Database History › Combined History">
          <h3 class="rd-sec-title">Recent lookups and inspections</h3>
          <div class="rd-sheet rd-sheet--flush-list">
            <div class="rd-list-rows rd-list-rows--inset-badge">
              <button type="button" class="rd-listing-row" data-rd-wiki-link="coming_calamity"><span class="rd-chip rd-chip--orange rd-leading-badge">Unique</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-unique">The Coming Calamity</span> — Grants Heralds</span>${calamityPrice}<span class="rd-age-col">Dec 31</span></button>
              <button type="button" class="rd-listing-row" data-rd-wiki-link="soul_core_azcapa"><span class="rd-chip rd-chip--good rd-leading-badge">Augment</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-good">Soul Core of Azcapa</span> — +15 Spirit / +10% Rarity</span>${azcapaPrice}<span class="rd-age-col">Dec 31</span></button>
              <button type="button" class="rd-listing-row" data-rd-wiki-link="heavy_stun"><span class="rd-chip rd-chip--accent rd-leading-badge">Mechanic</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-accent">Heavy Stun</span> — 100% Stun Bar, Crushing Blow &amp; Glory</span><span class="rd-age-col">Dec 30</span></button>
              <button type="button" class="rd-listing-row" data-rd-wiki-link="open_mind"><span class="rd-chip rd-chip--violet rd-leading-badge">Anoint</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-violet">Open Mind</span> — Greed + Paranoia + Paranoia</span><span class="rd-age-col">Dec 30</span></button>
              <button type="button" class="rd-listing-row" data-rd-wiki-link="simulacrum"><span class="rd-chip rd-chip--bad rd-leading-badge">Pinnacle</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-bad">Simulacrum (Kosis &amp; Omniphobia)</span> — Drops Megalomaniac</span><span class="rd-age-col">Dec 29</span></button>
              <button type="button" class="rd-listing-row" data-rd-nav="database:inspect"><span class="rd-chip rd-chip--bad rd-leading-badge">Waystone</span><span class="rd-seller-col"><span class="rd-txt-strong">Deadly Core (Tier 15)</span> — One-Shot Triangle flagged</span><span class="rd-age-col">Dec 29</span></button>
            </div>
          </div>
        </section>
      `;
    }

    /* ---------- 9. DATABASE › INSPECT (Archetype Waystone Safety & <=248-Char Stash Regex) ---------- */
    if (section === 'database' && subtab === 'inspect') {
      const arch = proto.waystoneArchetype || 'HC';
      const evalRes = evaluateWaystoneForArchetype(arch);
      const activeRx = STASH_REGEX_PRESETS.find((r) => r.id === proto.stashRegexPreset) || STASH_REGEX_PRESETS[0];
      const rxLen = activeRx.regex.length;
      const waystoneSeen = new Set();

      return `
        <header class="rd-masthead" data-el="Database Inspect › Waystone Title Hero">
          <div class="rd-masthead__main">
            <div class="rd-masthead__top">
              <h2 class="rd-masthead__title ${evalRes.deadlyCount ? 'rd-txt-bad' : 'rd-txt-good'}">Deadly Core</h2>
              <span class="rd-masthead__base">Waystone (Tier 15)</span>
              <span class="rd-chip rd-chip--${evalRes.deadlyCount ? 'bad' : 'good'}">${evalRes.deadlyCount ? `${evalRes.deadlyCount} deadly (${escapeHtml(arch)})` : `Safe (${escapeHtml(arch)})`}</span>
            </div>
            <div class="rd-spec-strip">
              <span>Monster Lv <strong>79</strong></span>
              <span>Waystone Drop <strong>+180%</strong></span>
              <span>Pack Size <strong>+28%</strong></span>
              <span>Rarity <strong>+74%</strong></span>
            </div>
          </div>
          <div class="rd-tabs" role="tablist" aria-label="Build archetype safety profile" data-el="Database Inspect › Archetype Selector">
            ${WAYSTONE_ARCHETYPES.map(
              (a) => `
                <button type="button" role="tab" aria-selected="${arch === a.id}" class="rd-tab-btn${arch === a.id ? ' is-on' : ''}" data-rd-archetype="${a.id}">${escapeHtml(a.label)}</button>
              `,
            ).join('')}
          </div>
        </header>

        <section class="rd-section" data-el="Database Inspect › Lethal Combo & Mod Breakdown">
          <div class="rd-band rd-band--bad" data-el="Database Inspect › Lethal Combo Warning Card">
            <div class="rd-row rd-row--start rd-row--tight">
              ${svg('alertTriangle', 'rd-svg rd-svg--xs rd-txt-bad')}
              <span class="rd-band__title rd-txt-bad">${escapeHtml(evalRes.combo.title)}</span>
            </div>
            <div class="rd-band__line">${linkWikiHtml(evalRes.combo.copy, { seen: waystoneSeen })}</div>
          </div>

          <div class="rd-sheet rd-sheet--flush-list">
            <div class="rd-list-rows rd-list-rows--inset-badge">
              ${evalRes.mods
                .map(
                  (m) => `
                    <div class="rd-listing-row rd-listing-row--compact">
                      <span class="rd-chip rd-chip--${m.tone} rd-leading-badge">${escapeHtml(m.badge)}</span>
                      <span class="rd-waystone-mod">${linkWikiHtml(m.text, { seen: waystoneSeen })}</span>
                    </div>
                  `,
                )
                .join('')}
            </div>
          </div>
        </section>

        <section class="rd-section" data-el="Database Inspect › <=248-Char Stash Regex Builder">
          <div class="rd-row">
            <h3 class="rd-sec-title">PoE2 stash &amp; vendor regex</h3>
            <span class="rd-sec-meta">&lt;= 248 char limit</span>
          </div>

          <div class="rd-cat-strip" data-el="Database Inspect › Regex Preset Pills">
            ${STASH_REGEX_PRESETS.map(
              (r) => `
                <button type="button" class="rd-filter-chip rd-filter-chip--sm${activeRx.id === r.id ? ' is-on' : ''}" aria-pressed="${activeRx.id === r.id}" title="${escapeAttr(r.desc)}" data-rd-regex-preset="${r.id}">${escapeHtml(r.label)}</button>
              `,
            ).join('')}
          </div>

          <div class="rd-regex-box">
            <code class="rd-regex-code">${escapeHtml(activeRx.regex)}</code>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--primary" data-rd-copy-btn="Copied (${rxLen}/248)">
              ${svg('copy', 'rd-svg rd-svg--xs')}
              <span>Copy Regex (${rxLen}/248)</span>
            </button>
          </div>
        </section>
      `;
    }

    /* ---------- 10. DUNGEONS › LIVE RUN ---------- */
    if (section === 'dungeons' && subtab === 'live') {
      const runCost = Math.max(0, Number(proto.runCostEx || 0));
      const liquidOnly = Boolean(proto.runLiquidOnly);
      const visibleDrops = liquidOnly ? proto.runDrops.filter((d) => d.liquid !== false) : proto.runDrops;
      const grossAllEx = proto.runDrops.reduce((acc, d) => acc + d.qty * d.each, 0);
      const grossLiquidEx = proto.runDrops
        .filter((d) => d.liquid !== false)
        .reduce((acc, d) => acc + d.qty * d.each, 0);
      const activeGrossEx = liquidOnly ? grossLiquidEx : grossAllEx;
      const netEx = Math.max(0, activeGrossEx - runCost);
      const netLiquidEx = Math.max(0, grossLiquidEx - runCost);
      const netLiquidDivHr = ((netLiquidEx / 168) * 3600) / DIV_TO_EX;
      const grossExPerHr = Math.round((activeGrossEx / 168) * 3600);
      const liquidCount = proto.runDrops.filter((d) => d.liquid !== false).reduce((acc, d) => acc + d.qty, 0);
      const totalItems = proto.runDrops.reduce((acc, d) => acc + d.qty, 0);
      const activeRegex =
        DUNGEON_STASH_REGEX_CHIPS.find((r) => r.id === proto.activeDungeonRegex) || DUNGEON_STASH_REGEX_CHIPS[0];

      return `
        <header class="rd-section" data-el="Dungeons Live › Active Dungeon Hero">
          ${proto.runDiscarded ? `
            <div class="rd-undo-bar" role="status">
              <span class="rd-subtext">Run “Savannah (T15)” discarded.</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-run-undo>Undo discard</button>
            </div>
          ` : ''}
          <div class="rd-masthead">
            <div class="rd-masthead__main">
              <div class="rd-masthead__top">
                <span class="rd-chip rd-chip--${proto.runPaused ? 'warn' : 'good'}">${proto.runPaused ? 'Paused' : 'Running'}</span>
                <span class="rd-chip rd-chip--accent">Map</span>
                <h2 class="rd-masthead__title">Savannah (T15)</h2>
              </div>
              <div class="rd-spec-strip">
                <span>Area Lv <strong>79</strong></span>
                <span>XP <strong class="rd-txt-good">100% safe</strong></span>
                <span>Waystone <strong>+74% Rarity</strong></span>
                <span>Portals <strong>1</strong></span>
                <span>Deaths <strong>0</strong></span>
              </div>
            </div>
            <span class="rd-timer-figure${proto.runPaused ? ' is-paused' : ''}">02:48.0</span>
          </div>

          <div class="rd-row">
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-run-pause>${proto.runPaused ? 'Resume (F7)' : 'Pause (F7)'}</button>
              <button type="button" class="rd-btn rd-btn--sm" data-rd-copy-btn="Saved run">End &amp; save (F8)</button>
              <button type="button" class="rd-btn rd-btn--sm rd-btn--ghost rd-txt-bad" data-rd-run-discard>Discard</button>
            </div>
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--xs ${proto.showListedSnapshot ? 'rd-btn--accent' : ''}" aria-pressed="${Boolean(proto.showListedSnapshot)}" data-rd-toggle-snapshot>
                <span>My Listed Tabs Value</span>
              </button>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-copy-btn="Pinned">Pin HUD</button>
            </div>
          </div>
        </header>

        <section class="rd-sheet" data-el="Dungeons Live › Net-of-Cost Liquid Div/Hr & Quick Drop Logger">
          <div class="rd-row">
            <div class="rd-cost-ctrl" data-el="Dungeons Live › Run Cost Stepper">
              <span class="rd-caption">Run Cost</span>
              <span class="rd-stepper">
                <button type="button" class="rd-stepper__btn" data-rd-run-cost="-5" aria-label="Decrease map run cost">${svg('minus', 'rd-svg rd-svg--xs')}</button>
                <span class="rd-cost-val">${runCost} ex</span>
                <button type="button" class="rd-stepper__btn" data-rd-run-cost="5" aria-label="Increase map run cost">${svg('plus', 'rd-svg rd-svg--xs')}</button>
              </span>
            </div>
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-filter-chip rd-filter-chip--sm${liquidOnly ? ' is-on' : ''}" aria-pressed="${liquidOnly}" data-rd-switch="runLiquidOnly">
                Liquid Only
              </button>
              <span class="rd-sec-meta">${liquidOnly ? 'Excludes illiquid rares' : 'Includes all drops'}</span>
            </div>
          </div>

          <div class="rd-kpi-strip">
            <div class="rd-kpi-cell">
              <span class="rd-kpi-cell__k">Net Liquid Div/Hr</span>
              <span class="rd-kpi-cell__v rd-txt-good">${netLiquidDivHr.toFixed(1)} div/hr</span>
              <span class="rd-age-col">Gross ${grossExPerHr.toLocaleString()} ex/hr</span>
            </div>
            <div class="rd-kpi-cell">
              <span class="rd-kpi-cell__k">Net run value</span>
              <span class="rd-kpi-cell__v rd-txt-warn">${netEx.toFixed(1)} ex</span>
              <span class="rd-age-col">${activeGrossEx.toFixed(1)} − ${runCost} ex cost</span>
            </div>
            <div class="rd-kpi-cell">
              <span class="rd-kpi-cell__k">Drops logged</span>
              <span class="rd-kpi-cell__v">${liquidCount} liquid</span>
              <span class="rd-age-col">${totalItems} total items</span>
            </div>
          </div>

          ${proto.showListedSnapshot ? `
            <div class="rd-band" data-el="Dungeons Live › My Listed Tabs Value Snapshot">
              <div class="rd-row">
                <span class="rd-band__title">My Listed Tabs Value · <strong class="rd-txt-warn">42.8 div</strong> <span class="rd-age-col">(13,996 ex · Snapshot 1m ago)</span></span>
                <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-copy-btn="Refreshed">Refresh</button>
              </div>
              <div class="rd-snapshot-grid">
                <div class="rd-snapshot-cell">
                  <span class="rd-meta-cell__k">Currency &amp; Alva</span>
                  <span class="rd-meta-cell__v">18.4 div</span>
                </div>
                <div class="rd-snapshot-cell">
                  <span class="rd-meta-cell__k">Omens &amp; Cores</span>
                  <span class="rd-meta-cell__v">11.2 div</span>
                </div>
                <div class="rd-snapshot-cell">
                  <span class="rd-meta-cell__k">Gear &amp; Jewels</span>
                  <span class="rd-meta-cell__v">13.2 div</span>
                </div>
              </div>
            </div>
          ` : ''}

          <div class="rd-row rd-row--start rd-row--tight">
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Divine Orb:327:Currency:orange:1">+ Divine</button>
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Exalted Orb:1:Currency:warn:1">+ Exalted</button>
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Chaos Orb:13.4:Currency:warn:1">+ Chaos</button>
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Distilled Greed:12:Currency:warn:1">+ Greed</button>
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Soul Core of Azcapa:64:Augment:good:1">+ Azcapa</button>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-add-drop="Ingenuity:4087:Unique:orange:0">+ Unique</button>
          </div>

          <div class="rd-list-rows rd-list-rows--inset-badge">
            ${visibleDrops
              .map(
                (d) => `
                  <div class="rd-listing-row">
                    <span class="rd-chip rd-chip--${d.tone} rd-leading-badge">${escapeHtml(d.kind)}</span>
                    <span class="rd-seller-col rd-txt-strong">${d.qty}× ${linkExactOrText(d.name)}${d.liquid === false ? ' <span class="rd-age-col">(illiquid)</span>' : ''}</span>
                    <span class="rd-price-col rd-price-col--end">${(d.qty * d.each).toFixed(1)} ex</span>
                  </div>
                `,
              )
              .join('')}
          </div>
        </section>

        <section class="rd-section" data-el="Dungeons Live › Saved Stash Regex (<246 chars)">
          <div class="rd-row">
            <h3 class="rd-sec-title">Saved stash regex</h3>
            <span class="rd-sec-meta">${activeRegex.regex.length}/246 chars · 1-click paste</span>
          </div>
          <div class="rd-sheet rd-sheet--compact">
            <div class="rd-regex-chips">
              ${DUNGEON_STASH_REGEX_CHIPS.map(
                (rx) => `
                  <button type="button" class="rd-filter-chip rd-filter-chip--sm${activeRegex.id === rx.id ? ' is-on' : ''}" aria-pressed="${activeRegex.id === rx.id}" data-rd-dungeon-regex="${rx.id}" data-rd-copy-btn="Copied (${rx.regex.length}/246)">
                    ${escapeHtml(rx.label)}
                  </button>
                `,
              ).join('')}
            </div>
            <div class="rd-regex-box">
              <code class="rd-regex-code">${escapeHtml(activeRegex.regex)}</code>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-copy-btn="Copied" data-rd-copy-text="${escapeAttr(activeRegex.regex)}">
                ${svg('copy', 'rd-svg rd-svg--xs')}
                <span>Copy</span>
              </button>
            </div>
          </div>
        </section>
      `;
    }

    /* ---------- 11. DUNGEONS › RANKINGS ---------- */
    if (section === 'dungeons' && subtab === 'rankings') {
      const zones = [
        { name: 'Savannah', badge: 'Best farm', badgeTone: 'good', runs: 12, avgSec: 214, avg: '3m 34s', xp: 100, valHr: 2321, netDivHr: 6.4, total: 1656 },
        { name: 'Simulacrum', badge: 'Pinnacle', badgeTone: 'violet', runs: 5, avgSec: 420, avg: '7m 00s', xp: 96, valHr: 1940, netDivHr: 5.1, total: 1131 },
        { name: 'Steaming Springs', badge: 'Fastest', badgeTone: 'accent', runs: 8, avgSec: 118, avg: '1m 58s', xp: 100, valHr: 732, netDivHr: 2.1, total: 192 },
      ];
      const sorted = [...zones].sort((a, b) => {
        if (proto.rankingsSort === 'fastest') return a.avgSec - b.avgSec;
        if (proto.rankingsSort === 'xp') return b.xp - a.xp || b.valHr - a.valHr;
        if (proto.rankingsSort === 'total') return b.total - a.total;
        return b.netDivHr - a.netDivHr;
      });

      return `
        <header class="rd-row">
          <h2 class="rd-heading">Farming rankings</h2>
          <div class="rd-row rd-row--tight">
            <button type="button" class="rd-filter-chip${proto.rankingsSort === 'value' ? ' is-on' : ''}" aria-pressed="${proto.rankingsSort === 'value'}" data-rd-rank-sort="value">Liquid Div/hr</button>
            <button type="button" class="rd-filter-chip${proto.rankingsSort === 'fastest' ? ' is-on' : ''}" aria-pressed="${proto.rankingsSort === 'fastest'}" data-rd-rank-sort="fastest">Fastest</button>
            <button type="button" class="rd-filter-chip${proto.rankingsSort === 'xp' ? ' is-on' : ''}" aria-pressed="${proto.rankingsSort === 'xp'}" data-rd-rank-sort="xp">Best XP</button>
            <button type="button" class="rd-filter-chip${proto.rankingsSort === 'total' ? ' is-on' : ''}" aria-pressed="${proto.rankingsSort === 'total'}" data-rd-rank-sort="total">Total loot</button>
          </div>
        </header>

        <section class="rd-sheet rd-sheet--compact" data-el="Dungeons Rankings › Farming Leaderboard">
          <table class="rd-table">
            <thead>
              <tr><th>Zone</th><th class="rd-num">Runs</th><th class="rd-num">Avg time</th><th class="rd-num">XP %</th><th class="rd-num">Net Liquid / hr</th></tr>
            </thead>
            <tbody>
              ${sorted
                .map(
                  (z) => `
                    <tr>
                      <td><span class="rd-txt-strong">${linkExactOrText(z.name)}</span>${z.badge ? ` <span class="rd-chip rd-chip--${z.badgeTone}">${escapeHtml(z.badge)}</span>` : ''}</td>
                      <td class="rd-num">${z.runs}</td>
                      <td class="rd-num">${z.avg}</td>
                      <td class="rd-num">${z.xp}%</td>
                      <td class="rd-num${z.netDivHr >= 5 ? ' rd-txt-good rd-txt-strong' : ''}">${z.netDivHr.toFixed(1)} div/hr</td>
                    </tr>
                  `,
                )
                .join('')}
            </tbody>
          </table>
        </section>
      `;
    }

    /* ---------- 12. DUNGEONS › HISTORY ---------- */
    if (section === 'dungeons' && subtab === 'history') {
      return `
        <section class="rd-section" data-el="Dungeons History › Completed Runs">
          <h3 class="rd-sec-title">Completed runs</h3>
          <div class="rd-sheet rd-sheet--compact">
            <table class="rd-table">
              <thead>
                <tr><th>Zone</th><th class="rd-num">Duration</th><th class="rd-num">Result</th><th class="rd-num">Net value</th></tr>
              </thead>
              <tbody>
                <tr><td class="rd-txt-strong">Savannah (T15)</td><td class="rd-num">3m 34s</td><td class="rd-num rd-txt-good">1 portal</td><td class="rd-num rd-txt-warn">110 ex</td></tr>
                <tr><td class="rd-txt-strong">${linkExactOrText('Simulacrum')} (Wave 15)</td><td class="rd-num">7m 00s</td><td class="rd-num rd-txt-good">Cleared</td><td class="rd-num rd-txt-warn">295 ex</td></tr>
                <tr><td class="rd-txt-strong">Steaming Springs (T12)</td><td class="rd-num">1m 58s</td><td class="rd-num rd-txt-good">0 deaths</td><td class="rd-num rd-txt-warn">24 ex</td></tr>
              </tbody>
            </table>
          </div>
        </section>
      `;
    }

    /* ---------- 12b. LOOT FILTERS (EXACT 4 TABS: Templates | Customize | Style & Sound | Preview) ---------- */
    if (section === 'filters') {
      const templates = [
        { id: 'campaign', name: 'Campaign & Leveling', badge: 'Soft', tone: 'good', desc: 'Acts 1-6: leveling gear, flasks, charms, salvage sockets, uncut gems & all currency.' },
        { id: 'early_waystones', name: 'Early Waystones', badge: 'Semi-Strict', tone: 'info', desc: 'Waystones T1-T10: hides low clutter; highlights orbs, runes, soul cores & good rares.' },
        { id: 'endgame_mapper', name: 'Endgame Mapper', badge: 'Strict', tone: 'warn', desc: 'Waystones T11-T16: hides small gold; highlights T4-T5 rares, high orbs, omens & tablets.' },
        { id: 'uber_juice', name: 'Uber Juice & Speed', badge: 'Uber Strict', tone: 'bad', desc: 'Breach & pinnacles: shows only high currency, chase uniques, top waystones & T5 rares.' },
        { id: 'ssf_crafter', name: 'Self-Found & Crafter', badge: 'SSF', tone: 'neutral', desc: 'Self-found crafting: keeps socket/quality salvage, crafting bases, essences & runes visible.' },
      ];
      const activeTpl = templates.find((t) => t.id === proto.filterTemplate) || templates[2];
      const tplDefaults = FILTER_TEMPLATE_DEFAULTS[activeTpl.id] || FILTER_TEMPLATE_DEFAULTS.endgame_mapper;
      const diffKeys = Object.keys(tplDefaults);
      const modifiedSet = new Set(diffKeys.filter((k) => proto[k] !== tplDefaults[k]));
      const modifiedCount = modifiedSet.size;

      const actionBar = `
        <div class="rd-setting-list" data-el="Filters › Active Profile & 1-Click Install Bar">
          <div class="rd-setting-row">
            <div class="rd-setting-copy">
              <span class="rd-setting-label">${escapeHtml(activeTpl.name)} · ${escapeHtml(activeTpl.badge)}</span>
              <span class="rd-setting-hint">Exalted-UI.filter · ${modifiedCount} modified</span>
            </div>
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-copy-btn="Copied">Copy</button>
              <button type="button" class="rd-btn rd-btn--xs ${proto.filterCloudSynced ? 'rd-btn--accent' : ''}" data-rd-filter-cloud>
                ${svg('cloud', 'rd-svg rd-svg--xs')}
                <span>${proto.filterCloudSynced ? 'Synced to Cloud' : 'Sync to PoE2 Cloud'}</span>
              </button>
              <button type="button" class="rd-btn rd-btn--sm ${proto.filterInstalled ? 'rd-btn--accent' : 'rd-btn--primary'}" data-rd-filter-install>${proto.filterInstalled ? 'Reinstall to PoE2' : 'Install to PoE2'}</button>
            </div>
          </div>
        </div>
      `;

      if (subtab === 'templates') {
        const defs = ['All', 'Armour', 'Evasion', 'ES', 'AR+EV', 'AR+ES', 'EV+ES'];
        const weaps = ['All', 'Bows', 'Wands & Staves', 'Quarterstaves', 'Maces', 'Crossbows', 'Swords & Daggers', 'Sceptres & Spears'];
        return `
          ${actionBar}
          <section class="rd-section" data-el="Filters Templates › Predesigned Templates">
            <h3 class="rd-sec-title">Predesigned templates</h3>
            <div class="rd-setting-list">
              ${templates
                .map(
                  (t) => `
                <div class="rd-setting-row${t.id === proto.filterTemplate ? ' is-selected' : ''}">
                  <div class="rd-setting-copy">
                    <div class="rd-row rd-row--start rd-row--tight">
                      <span class="rd-setting-label">${escapeHtml(t.name)}</span>
                      <span class="rd-chip rd-chip--${t.tone}">${escapeHtml(t.badge)}</span>
                    </div>
                    <span class="rd-setting-hint">${escapeHtml(t.desc)}</span>
                  </div>
                  <div class="rd-row rd-row--tight">
                    <button type="button" class="rd-btn rd-btn--xs ${t.id === proto.filterTemplate ? 'rd-btn--accent' : 'rd-btn--ghost'}" data-rd-filter-tpl="${t.id}">${t.id === proto.filterTemplate ? 'Active' : 'Select'}</button>
                    <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-filter-customize="${t.id}">Customize</button>
                  </div>
                </div>
              `,
                )
                .join('')}
            </div>
          </section>
          <section class="rd-section" data-el="Filters Templates › Build Focus">
            <div class="rd-row">
              <h3 class="rd-sec-title">Build focus (optional)</h3>
              <button type="button" class="rd-btn rd-btn--xs ${proto.filterBuildSynced ? 'rd-btn--accent' : ''}" data-rd-sync-build>
                ${svg('sliders', 'rd-svg rd-svg--xs')}
                <span>${proto.filterBuildSynced ? 'Synced · Deadeye (EV+ES / Bows)' : 'Sync from Build'}</span>
              </button>
            </div>
            <div class="rd-setting-list">
              <div class="rd-setting-row rd-setting-row--stack">
                <span class="rd-setting-label">Defense focus</span>
                <div class="rd-cat-strip" data-el="Filters Templates › Defense Focus Pills">${defs.map((d) => `<button type="button" class="rd-btn rd-btn--xs ${proto.filterDefense === d ? 'rd-btn--accent' : 'rd-btn--ghost'}" aria-pressed="${proto.filterDefense === d}" data-rd-filter-def="${escapeAttr(d)}">${escapeHtml(d)}</button>`).join('')}</div>
              </div>
              <div class="rd-setting-row rd-setting-row--stack">
                <span class="rd-setting-label">Weapon focus</span>
                <div class="rd-cat-strip">${weaps.map((w) => `<button type="button" class="rd-btn rd-btn--xs ${proto.filterWeapon === w ? 'rd-btn--accent' : 'rd-btn--ghost'}" aria-pressed="${proto.filterWeapon === w}" data-rd-filter-weap="${escapeAttr(w)}">${escapeHtml(w)}</button>`).join('')}</div>
              </div>
            </div>
          </section>
        `;
      }

      if (subtab === 'customize') {
        const goldOpts = ['All', '100+', '500+', '1,000+', '2,000+'];
        const chancingOpts = ['Off', 'Top Chase', 'All Profitable'];
        const tierPills = ['Jackpot', 'Highlight', 'Show', 'Hide'];
        const rareTierOpts = ['All', 'Tier 3–5', 'Tier 4–5', 'Tier 5', 'Hide'];
        const salvageOpts = ['Off', '2S/18%+', '1S/10%+', 'Frame Only'];
        const pinScopes = ['Any', 'Chance', 'Unique/Rare'];
        const activePins = Array.isArray(proto.filterPins) ? proto.filterPins : DEFAULT_PROTO.filterPins;
        const activePinScope = proto.filterPinScope || 'Chance';
        const q = String(proto.filterSearchQuery || '').trim().toLowerCase();
        const modOnly = Boolean(proto.filterModifiedOnly);

        const rowVisCls = (key, searchTokens) => {
          const isMod = Array.isArray(key) ? key.some((k) => modifiedSet.has(k)) : modifiedSet.has(key);
          const matchMod = !modOnly || isMod;
          const matchQ = !q || searchTokens.toLowerCase().includes(q);
          return `${isMod ? ' is-modified' : ''}${matchMod && matchQ ? '' : ' is-filtered-out'}`;
        };

        const renderUndoBtn = (key) =>
          modifiedSet.has(key)
            ? `<button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-filter-undo="${key}" title="Reset to ${escapeAttr(activeTpl.name)} default">${svg('rotateCcw', 'rd-svg rd-svg--xs')}<span>Undo</span></button>`
            : '';

        const mechRows = [
          { key: 'filterRitualOmens', label: 'Ritual Omens', hint: 'Omen of Whittling, Omen of Sinistral Erasure & high-tier omens', tokens: 'ritual omens whittling mechanic' },
          { key: 'filterDeliriumEmotions', label: 'Delirium Emotions', hint: 'Distilled Greed, Paranoia, Isolation & Simulacrum Splinters', tokens: 'delirium emotions distilled simulacrum mechanic' },
          { key: 'filterBreach', label: 'Breach Splinters & Catalysts', hint: 'Breach Splinters, Xesht stones & Adaptive/Reaver Catalysts', tokens: 'breach splinters catalysts xesht mechanic' },
          { key: 'filterExpedition', label: 'Expedition Logbooks & Artifacts', hint: 'Expedition Logbooks, Exotic Coinage & vendor artifacts', tokens: 'expedition logbooks artifacts coinage mechanic' },
        ];

        return `
          ${actionBar}
          <section class="rd-section" data-el="Filters Customize › Search & Modified Diff Filter">
            <div class="rd-filter-toolbar">
              <input
                type="text"
                class="rd-input rd-input--sm rd-filter-search-input"
                value="${escapeAttr(proto.filterSearchQuery || '')}"
                placeholder="Search rules, mechanics, chancing, salvage, waystones…"
                aria-label="Search filter customization rules"
              />
              <button
                type="button"
                class="rd-filter-chip rd-filter-chip--sm${modOnly ? ' is-on' : ''}"
                aria-pressed="${modOnly}"
                data-rd-filter-mod-only
              >
                <span>${modifiedCount} modified</span>
              </button>
            </div>
          </section>

          <section class="rd-section" data-el="Filters Customize › Core Economy, Chancing & Mechanics">
            <h3 class="rd-sec-title">Economy, chancing &amp; league mechanics</h3>
            <div class="rd-setting-list rd-filter-rule-list">
              <div class="rd-setting-row${rowVisCls('filterAutoUpdatePrice', 'auto update price refresh live league economy')}" data-rd-rule-tokens="auto update price refresh live league economy" data-rd-rule-mod="${modifiedSet.has('filterAutoUpdatePrice') ? '1' : '0'}">
                <div class="rd-setting-copy">
                  <span class="rd-setting-label">Auto-update on price refresh</span>
                  <span class="rd-setting-hint">Re-tier currencies, omens, uniques &amp; chancing bases automatically on price updates</span>
                </div>
                <div class="rd-rule-controls">
                  ${renderUndoBtn('filterAutoUpdatePrice')}
                  <button type="button" role="switch" aria-checked="${Boolean(proto.filterAutoUpdatePrice)}" aria-label="Auto-update filter tiers on price refresh" class="rd-switch" data-rd-switch="filterAutoUpdatePrice"><span class="rd-switch__knob"></span></button>
                </div>
              </div>

              <div class="rd-setting-row rd-setting-row--stack${rowVisCls('filterChancing', 'chancing bases stellar amulet astramentis headhunter unique')}" data-rd-rule-tokens="chancing bases stellar amulet astramentis headhunter unique" data-rd-rule-mod="${modifiedSet.has('filterChancing') ? '1' : '0'}">
                <div class="rd-row">
                  <span class="rd-setting-label">Chancing Bases</span>
                  <div class="rd-rule-controls">
                    ${chancingOpts.map((opt) => `<button type="button" class="rd-btn rd-btn--xs ${proto.filterChancing === opt ? 'rd-btn--accent' : 'rd-btn--ghost'}" aria-pressed="${proto.filterChancing === opt}" data-rd-filter-set="filterChancing:${escapeAttr(opt)}">${escapeHtml(opt)}</button>`).join('')}
                    ${renderUndoBtn('filterChancing')}
                  </div>
                </div>
                <span class="rd-chancing-preview" data-el="Filters Customize › Chancing Target Preview">${escapeHtml(CHANCING_PREVIEWS[proto.filterChancing] || CHANCING_PREVIEWS['Top Chase'])}</span>
              </div>

              ${mechRows
                .map(
                  (m) => `
                    <div class="rd-setting-row${rowVisCls(m.key, m.tokens)}" data-rd-rule-tokens="${escapeAttr(m.tokens)}" data-rd-rule-mod="${modifiedSet.has(m.key) ? '1' : '0'}">
                      <div class="rd-setting-copy">
                        <span class="rd-setting-label">${escapeHtml(m.label)}</span>
                        <span class="rd-setting-hint">${escapeHtml(m.hint)}</span>
                      </div>
                      <div class="rd-rule-controls">
                        ${tierPills.map((tp) => `<button type="button" class="rd-btn rd-btn--xs ${proto[m.key] === tp ? 'rd-btn--accent' : 'rd-btn--ghost'}" aria-pressed="${proto[m.key] === tp}" data-rd-filter-set="${m.key}:${tp}">${tp}</button>`).join('')}
                        ${renderUndoBtn(m.key)}
                      </div>
                    </div>
                  `,
                )
                .join('')}

              <div class="rd-setting-row${rowVisCls('filterRareTier', 'rare tier 4 5 unidentified ground drop')}" data-rd-rule-tokens="rare tier 4 5 unidentified ground drop" data-rd-rule-mod="${modifiedSet.has('filterRareTier') ? '1' : '0'}">
                <div class="rd-setting-copy">
                  <span class="rd-setting-label">Rare Tier cutoff</span>
                  <span class="rd-setting-hint">Highlight high-tier unidentified rare drops (Tier 4–5 / Tier 5)</span>
                </div>
                <div class="rd-rule-controls">
                  ${rareTierOpts.map((rt) => `<button type="button" class="rd-btn rd-btn--xs ${proto.filterRareTier === rt ? 'rd-btn--accent' : 'rd-btn--ghost'}" aria-pressed="${proto.filterRareTier === rt}" data-rd-filter-set="filterRareTier:${escapeAttr(rt)}">${escapeHtml(rt)}</button>`).join('')}
                  ${renderUndoBtn('filterRareTier')}
                </div>
              </div>

              <div class="rd-setting-row${rowVisCls('filterSalvage', 'salvage 2s 18 1s 10 frame only sockets quality artificer')}" data-rd-rule-tokens="salvage 2s 18 1s 10 frame only sockets quality artificer" data-rd-rule-mod="${modifiedSet.has('filterSalvage') ? '1' : '0'}">
                <div class="rd-setting-copy">
                  <span class="rd-setting-label">Salvage</span>
                  <span class="rd-setting-hint">Keep socketed or superior items for Artificer &amp; Armourer salvage</span>
                </div>
                <div class="rd-rule-controls">
                  ${salvageOpts.map((sv) => `<button type="button" class="rd-btn rd-btn--xs ${proto.filterSalvage === sv ? 'rd-btn--accent' : 'rd-btn--ghost'}" aria-pressed="${proto.filterSalvage === sv}" data-rd-filter-set="filterSalvage:${escapeAttr(sv)}">${escapeHtml(sv)}</button>`).join('')}
                  ${renderUndoBtn('filterSalvage')}
                </div>
              </div>

              <div class="rd-setting-row${rowVisCls('filterGold', 'minimum gold pile endgame')}" data-rd-rule-tokens="minimum gold pile endgame" data-rd-rule-mod="${modifiedSet.has('filterGold') ? '1' : '0'}">
                <span class="rd-setting-label">Minimum gold pile</span>
                <div class="rd-rule-controls">
                  ${goldOpts.map((g) => `<button type="button" class="rd-btn rd-btn--xs ${proto.filterGold === g ? 'rd-btn--accent' : 'rd-btn--ghost'}" data-rd-filter-gold="${g}">${g}</button>`).join('')}
                  ${renderUndoBtn('filterGold')}
                </div>
              </div>

              <div class="rd-setting-row${rowVisCls(['filterWaystoneMin', 'filterWaystoneDynamic'], 'waystone tier dynamic zone floor map')}" data-rd-rule-tokens="waystone tier dynamic zone floor map" data-rd-rule-mod="${modifiedSet.has('filterWaystoneMin') || modifiedSet.has('filterWaystoneDynamic') ? '1' : '0'}">
                <div class="rd-setting-copy">
                  <span class="rd-setting-label">Waystones &amp; dynamic zone floor</span>
                  <span class="rd-setting-hint">Auto-hides Waystones more than 2 tiers below current zone level</span>
                </div>
                <div class="rd-rule-controls">
                  <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-filter-ws="-1" aria-label="Decrease minimum Waystone tier">${svg('minus', 'rd-svg rd-svg--xs')}</button>
                  <span class="rd-chip rd-chip--accent">Tier ${proto.filterWaystoneMin}+</span>
                  <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-filter-ws="1" aria-label="Increase minimum Waystone tier">${svg('plus', 'rd-svg rd-svg--xs')}</button>
                  <span class="rd-age-col">Dynamic</span>
                  <button type="button" role="switch" aria-checked="${Boolean(proto.filterWaystoneDynamic)}" aria-label="Enable dynamic Waystone zone floor" class="rd-switch" data-rd-switch="filterWaystoneDynamic"><span class="rd-switch__knob"></span></button>
                  ${renderUndoBtn('filterWaystoneMin') || renderUndoBtn('filterWaystoneDynamic')}
                </div>
              </div>
            </div>
          </section>

          <section class="rd-section" data-el="Filters Customize › Rarity-Scoped Pins">
            <div class="rd-row">
              <h3 class="rd-sec-title">Rarity-scoped pins</h3>
              <div class="rd-tabs" role="tablist" aria-label="New pin rarity scope">
                ${pinScopes.map((sc) => `<button type="button" role="tab" aria-selected="${activePinScope === sc}" class="rd-tab-btn${activePinScope === sc ? ' is-on' : ''}" data-rd-pin-scope="${escapeAttr(sc)}">${escapeHtml(sc)}</button>`).join('')}
              </div>
            </div>
            <div class="rd-setting-list">
              <div class="rd-setting-row rd-setting-row--stack">
                <div class="rd-setting-copy">
                  <span class="rd-setting-label">Quick pin items (assigns “${escapeHtml(activePinScope)}” scope)</span>
                  <span class="rd-setting-hint">Click any pin’s scope tag below to cycle Any → Chance → Unique/Rare</span>
                </div>
                <div class="rd-cat-strip" data-el="Filters Customize › Quick-Pin Items">
                  ${QUICK_PIN_ITEMS.map((qp) => {
                    const qpPrice = getSmartItemPrice({ name: qp.name, identified: true, rarity: qp.rarity });
                    const isPinned = activePins.some((p) => p.name === qp.name);
                    return `
                      <button type="button" class="rd-filter-chip rd-filter-chip--sm rd-filter-chip--pin${isPinned ? ' is-on' : ''}" aria-pressed="${isPinned}" data-rd-quick-pin="${escapeAttr(qp.name)}">
                        <span>+ ${escapeHtml(qp.name)}</span>
                        ${renderInlinePriceBadge(qpPrice, proto)}
                      </button>
                    `;
                  }).join('')}
                </div>
              </div>
              <div class="rd-setting-row rd-setting-row--stack">
                <span class="rd-setting-label">Pinned overrides</span>
                <div class="rd-cat-strip" data-el="Filters Customize › Pinned Overrides">
                  ${activePins.length
                    ? activePins
                        .map((pin) => {
                          const pinPrice = getSmartItemPrice({ name: pin.name, identified: true, rarity: pin.rarity });
                          const scopeLabel = pin.scope || (pin.rarity === 'normal' ? 'Chance' : pin.rarity === 'unique' ? 'Unique/Rare' : 'Any');
                          return `
                            <span class="rd-pin-chip rd-pin-chip--${pin.tone}">
                              <span>${escapeHtml(pin.name)} · ${escapeHtml(pin.action)}</span>
                              <button type="button" class="rd-pin-scope-tag" data-rd-cycle-pin-scope="${escapeAttr(pin.name)}" title="Cycle pin rarity scope (Any / Chance / Unique/Rare)">${escapeHtml(scopeLabel)}</button>
                              ${renderInlinePriceBadge(pinPrice, proto)}
                              <button type="button" class="rd-pin-chip__x" data-rd-unpin="${escapeAttr(pin.name)}" aria-label="Remove ${escapeAttr(pin.name)} override">${svg('winClose', 'rd-svg rd-svg--xs')}</button>
                            </span>
                          `;
                        })
                        .join('')
                    : '<span class="rd-setting-hint">No pinned overrides — click any Quick pin item above to lock a rule</span>'}
                </div>
              </div>
            </div>
          </section>
        `;
      }

      if (subtab === 'style') {
        const themes = [
          { id: 'aperture', name: 'Aperture', sub: 'Crisp dark slate & gold/red jackpots', j: ['#fff', '#f43f5e', '#9f1239'], c: ['#12161e', '#f5c260', '#eab350'], w: ['#fff', '#38bdf8', '#0e2e44'] },
          { id: 'classic', name: 'Classic Wraeclast', sub: 'Traditional gold & amber ARPG tones', j: ['#f00', '#f00', '#fff'], c: ['#fff', '#fff', '#f05a23'], w: ['#000', '#000', '#ebebeb'] },
          { id: 'stealth', name: 'Stealth Dark', sub: 'Low-glare dark plates for combat', j: ['#fff5f5', '#f87171', '#60121e'], c: ['#fde047', '#facc15', '#181610'], w: ['#bafaff', '#22d3ee', '#0c1a22'] },
          { id: 'cobalt', name: 'Cobalt', sub: 'Cool sapphire & cyan high contrast', j: ['#fff', '#60a5fa', '#1d4ed8'], c: ['#0c1426', '#7dd3fc', '#38bdf8'], w: ['#fff', '#22d3ee', '#083344'] },
          { id: 'vaal', name: 'Vaal Crimson', sub: 'Obsidian & crimson temple accents', j: ['#fff', '#ffe6a0', '#b91c1c'], c: ['#fff1f2', '#fb7185', '#881337'], w: ['#fff5eb', '#f59e0b', '#38140e'] },
          { id: 'zen', name: 'Zen Minimal', sub: 'Calm muted stone & soft sage plates', j: ['#fff', '#f59e0b', '#b45309'], c: ['#181c18', '#a7f3d0', '#6ee7b7'], w: ['#f0fdfa', '#5eead4', '#143030'] },
        ];
        const soundPacks = ['Crisp', 'Classic', 'Voice Callouts', 'Subtle', 'Muted'];
        return `
          ${actionBar}
          <section class="rd-section" data-el="Filters Style › Visual Color Themes">
            <h3 class="rd-sec-title">Visual color theme</h3>
            <div class="rd-filter-theme-grid">
              ${themes
                .map(
                  (th) => `
                <button type="button" class="rd-filter-theme-card${proto.filterTheme === th.id ? ' is-on' : ''}" data-rd-filter-theme="${th.id}">
                  <span class="rd-setting-label">${escapeHtml(th.name)}${proto.filterTheme === th.id ? ' · Active' : ''}</span>
                  <span class="rd-setting-hint">${escapeHtml(th.sub)}</span>
                  <div class="rd-filter-swatch-well">
                    <span class="rd-drop-pill" style="color:${th.j[0]};border-color:${th.j[1]};background:${th.j[2]}">Divine</span>
                    <span class="rd-drop-pill" style="color:${th.c[0]};border-color:${th.c[1]};background:${th.c[2]}">Exalted</span>
                    <span class="rd-drop-pill" style="color:${th.w[0]};border-color:${th.w[1]};background:${th.w[2]}">Tier 15</span>
                  </div>
                </button>
              `,
                )
                .join('')}
            </div>
          </section>
          <section class="rd-section" data-el="Filters Style › Beams & Sound">
            <h3 class="rd-sec-title">Labels, beams, icons &amp; built-in drop sounds</h3>
            <div class="rd-setting-list">
              <div class="rd-setting-row">
                <span class="rd-setting-label">Ground light beams</span>
                <div class="rd-row rd-row--tight">${['All Highlights', 'High & Jackpot', 'Jackpot Only', 'Off'].map((b) => `<button type="button" class="rd-btn rd-btn--xs ${proto.filterBeams === b ? 'rd-btn--accent' : 'rd-btn--ghost'}" data-rd-filter-beams="${b}">${b}</button>`).join('')}</div>
              </div>
              <div class="rd-setting-row rd-setting-row--stack">
                <div class="rd-row">
                  <div class="rd-setting-copy">
                    <span class="rd-setting-label">Sound pack</span>
                    <span class="rd-setting-hint">${proto.filterSound === 'Voice Callouts' ? 'Spoken callouts for Divine, Omen, Chase Unique & Tier 15+ Waystones' : 'Built-in PoE2 drop alerts with zero external audio files required'}</span>
                  </div>
                  <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-test-sound data-rd-copy-btn="Played" ${proto.filterSound === 'Muted' ? 'disabled' : ''}>
                    ${svg('volume2', 'rd-svg rd-svg--xs')}
                    <span>Test Sound</span>
                  </button>
                </div>
                <div class="rd-cat-strip">
                  ${soundPacks.map((s) => `<button type="button" class="rd-btn rd-btn--xs ${proto.filterSound === s ? 'rd-btn--accent' : 'rd-btn--ghost'}" aria-pressed="${proto.filterSound === s}" data-rd-filter-sound="${escapeAttr(s)}">${escapeHtml(s)}</button>`).join('')}
                </div>
              </div>
            </div>
          </section>
        `;
      }

      const chancingOn = proto.filterChancing !== 'Off';
      const drops = [
        { name: 'Divine Orb', identified: true, rarity: 'currency', shown: true, rule: 'Jackpot Currency · Red Star · Alert #6', style: 'color:#fff;border-color:#f43f5e;background:#9f1239' },
        { name: 'Omen of Whittling', identified: true, rarity: 'currency', shown: proto.filterRitualOmens !== 'Hide', rule: `Ritual Omens (${proto.filterRitualOmens}) · Red Diamond · Alert #6`, style: 'color:#fff;border-color:#fb7185;background:#7f1d1d' },
        { name: 'Stellar Amulet', identified: true, rarity: 'normal', shown: chancingOn, rule: chancingOn ? 'Normal Stellar Amulet → Chances Astramentis (~142 div)' : 'HIDDEN · Chancing Bases set to Off', style: 'color:#fef9c3;border-color:#f59e0b;background:#1f1a12' },
        { name: 'Exalted Orb', identified: true, rarity: 'currency', shown: true, rule: 'Mid Crafting Currency · Yellow Circle · Alert #1', style: 'color:#12161e;border-color:#f5c260;background:#eab350' },
        { name: 'Waystone (Tier 15)', identified: true, rarity: 'waystone', shown: true, rule: `Waystone Tier ${proto.filterWaystoneMin}+ (${proto.filterWaystoneDynamic ? 'Dynamic zone floor' : 'Static floor'}) · Cyan Square`, style: 'color:#fff;border-color:#38bdf8;background:#0e2e44' },
        { name: 'Ornate Plate (Tier 4)', identified: false, rarity: 'rare', shown: proto.filterRareTier !== 'Tier 5' && proto.filterRareTier !== 'Hide', rule: `Unidentified Rare (${proto.filterRareTier}) · No inline price until identified`, style: 'color:#fef3c7;border-color:#facc15;background:#2a2210' },
        { name: 'Soul Core of Azcapa', identified: true, rarity: 'currency', shown: true, rule: 'Endgame Runes & Soul Cores · Purple Diamond · Alert #1', style: 'color:#f4eeff;border-color:#c084fc;background:#2e164a' },
        { name: '340 Gold', identified: true, rarity: 'normal', shown: proto.filterGold === 'All' || proto.filterGold === '100+', rule: `HIDDEN · Gold below ${proto.filterGold} threshold`, style: 'color:#e8ce88;border-color:#8c6e30;background:#121418' },
      ];
      const shownDropsCount = drops.filter((d) => d.shown).length;
      const hiddenDropsCount = drops.length - shownDropsCount;
      const plainSummary = `Using ${activeTpl.name} (${activeTpl.badge}) with ${proto.filterDefense} defenses and ${proto.filterWeapon} weapons. Chancing Bases: ${proto.filterChancing} (Normal Stellar Amulet → Chances Astramentis). Showing ${proto.filterRareTier} unidentified rares, ${proto.filterSalvage} salvage items, and Tier ${proto.filterWaystoneMin}+ Waystones${proto.filterWaystoneDynamic ? ' with dynamic zone floor' : ''}. Ritual Omens set to ${proto.filterRitualOmens}; sound pack ${proto.filterSound}.`;

      return `
        ${actionBar}
        <section class="rd-section" data-el="Filters Preview › Plain-English Rule Summary">
          <div class="rd-sheet rd-sheet--compact">
            <div class="rd-row">
              <h3 class="rd-sec-title">Plain-English rule summary</h3>
              <span class="rd-sec-meta">${modifiedCount} custom overrides</span>
            </div>
            <p class="rd-subtext">${escapeHtml(plainSummary)}</p>
          </div>
        </section>

        <section class="rd-section" data-el="Filters Preview › Ground Loot Simulator">
          <div class="rd-row">
            <h3 class="rd-sec-title">Live ground preview · ${shownDropsCount} shown, ${hiddenDropsCount} hidden</h3>
            <div class="rd-row rd-row--tight">
              <span class="rd-setting-hint">Hold Alt (show hidden)</span>
              <button type="button" role="switch" aria-checked="${proto.filterShowHidden}" aria-label="Hold Alt to show hidden ground items" class="rd-switch" data-rd-switch="filterShowHidden"><span class="rd-switch__knob"></span></button>
            </div>
          </div>
          <div class="rd-filter-ground">
            ${drops
              .filter((d) => d.shown || proto.filterShowHidden)
              .map((d) => {
                const dropPrice = getSmartItemPrice({ name: d.name, identified: d.identified, rarity: d.rarity });
                return `
                  <div class="rd-filter-ground-row${d.shown ? '' : ' is-hidden'}">
                    <span class="rd-drop-pill rd-drop-pill--lg" style="${d.style}">${escapeHtml(d.name)}</span>
                    ${renderInlinePriceBadge(dropPrice, proto)}
                    <span class="rd-filter-ground-meta">${escapeHtml(d.rule)}</span>
                  </div>
                `;
              })
              .join('')}
          </div>
        </section>
      `;
    }

    /* ---------- 13. NOTEBOOK ---------- */
    if (section === 'notebook') {
      return `
        <div class="rd-group rd-group--fill">
          <div class="rd-row" data-el="Notebook › Editor Toolbar">
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-copy-btn="Saved">Save &amp; done</button>
              <div class="rd-tabs" role="group" aria-label="Editor text size">
                <button type="button" class="rd-tab-btn${proto.noteSize === 'sm' ? ' is-on' : ''}" data-rd-note-size="sm">S</button>
                <button type="button" class="rd-tab-btn${proto.noteSize === 'md' ? ' is-on' : ''}" data-rd-note-size="md">M</button>
                <button type="button" class="rd-tab-btn${proto.noteSize === 'lg' ? ' is-on' : ''}" data-rd-note-size="lg">L</button>
              </div>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">Open file</button>
            </div>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-copy-btn="Pinned">Pin HUD</button>
          </div>
          <textarea class="rd-notes-area rd-notes-area--${proto.noteSize}" aria-label="Notebook editor" data-el="Notebook › Text Area">Atlas & Crafting Checklist:
- Roll T15 Waystones avoiding -Max Res + Crit One-Shot Triangle
- Anoint Amulet with Open Mind: Distilled Greed -> Distilled Paranoia -> Distilled Paranoia
- Socket Soul Core of Azcapa (+15 Spirit) to fit Herald of Ash + Meta Gem
- Shorthand search: belt life 80 res 60 <=50ex !corrupted ilvl:75+ maxlvl:65</textarea>
        </div>
      `;
    }

    /* ---------- 14. SETTINGS › GENERAL ---------- */
    if (section === 'settings' && subtab === 'general') {
      return `
        <section class="rd-section" data-el="Settings General › Preferences Card">
          <h3 class="rd-sec-title">Preferences</h3>
          <div class="rd-setting-list">
            <div class="rd-setting-row">
              <div class="rd-setting-copy">
                <span class="rd-setting-label">Active PoE2 league</span>
                <span class="rd-setting-hint">Used for Trade2 price checks and live market searches</span>
              </div>
              <button type="button" class="rd-btn rd-btn--sm"><span>Conquerors of Wraeclast</span>${svg('chevDown', 'rd-svg rd-svg--xs')}</button>
            </div>
            <div class="rd-setting-row" data-el="Settings General › Show Smart Prices Toggle">
              <div class="rd-setting-copy">
                <span class="rd-setting-label">Show smart prices next to item names</span>
                <span class="rd-setting-hint">Shows live economy or evaluated prices on identified tradeable items; skips unidentified gear, quests, and mechanics</span>
              </div>
              <button type="button" role="switch" aria-checked="${Boolean(proto.showInlinePrices)}" aria-label="Show smart prices next to item names" class="rd-switch" data-rd-switch="showInlinePrices"><span class="rd-switch__knob"></span></button>
            </div>
            <div class="rd-setting-row">
              <div class="rd-setting-copy">
                <span class="rd-setting-label">Close button behavior</span>
                <span class="rd-setting-hint">Closes to system tray and hides the taskbar indicator</span>
              </div>
              <span class="rd-chip">Close to tray</span>
            </div>
            <div class="rd-setting-row">
              <div class="rd-setting-copy">
                <span class="rd-setting-label">Stash tab mouse wheel</span>
                <span class="rd-setting-hint">Scroll stash tabs with Ctrl + Mouse Wheel</span>
              </div>
              <button type="button" role="switch" aria-checked="${proto.stashWheel}" aria-label="Stash tab mouse wheel" class="rd-switch" data-rd-switch="stashWheel"><span class="rd-switch__knob"></span></button>
            </div>
            <div class="rd-setting-row">
              <div class="rd-setting-copy">
                <span class="rd-setting-label">Path of Exile 2 account</span>
                <span class="rd-setting-hint">Optional — only needed for one-click Instant Buyout Hideout travel</span>
              </div>
              <button type="button" class="rd-btn rd-btn--sm rd-btn--accent" data-rd-open-overlay="poe-consent" data-el="Settings General › Connect PoE2 Button">Connect PoE2</button>
            </div>
          </div>
        </section>

        <section class="rd-section" data-el="Settings General › Keyboard Shortcuts">
          <div class="rd-row">
            <h3 class="rd-sec-title">Keyboard shortcuts</h3>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-copy-btn="Reset">Reset defaults</button>
          </div>
          <div class="rd-kbd-grid">
            <div class="rd-kbd-item"><span>Price Check</span><span class="rd-keycap">Ctrl + D</span></div>
            <div class="rd-kbd-item"><span>Market Search</span><span class="rd-keycap">Ctrl + S</span></div>
            <div class="rd-kbd-item"><span>Database</span><span class="rd-keycap">Ctrl + W</span></div>
            <div class="rd-kbd-item"><span>Open / Hide Menu</span><span class="rd-keycap">Shift + Space</span></div>
            <div class="rd-kbd-item"><span>Gear Compare</span><span class="rd-keycap">F9</span></div>
            <div class="rd-kbd-item"><span>Save Equipped</span><span class="rd-keycap">F10</span></div>
            <div class="rd-kbd-item"><span>Dungeon Start / Pause</span><span class="rd-keycap">F7</span></div>
            <div class="rd-kbd-item"><span>End &amp; Save Dungeon</span><span class="rd-keycap">F8</span></div>
          </div>
        </section>

        <section class="rd-section" data-el="Settings General › Application Control">
          <h3 class="rd-sec-title">Application</h3>
          <div class="rd-setting-list">
            <div class="rd-setting-row">
              <div class="rd-setting-copy">
                <span class="rd-setting-label">Quit Exalted-UI</span>
                <span class="rd-setting-hint">Stops global hotkeys, Trade2 polling, and system tray sync</span>
              </div>
              <button type="button" class="rd-btn rd-btn--sm rd-btn--danger" data-el="Settings General › Exit Exalted-UI">Exit Exalted-UI</button>
            </div>
          </div>
        </section>
      `;
    }

    /* ---------- 15. SETTINGS › CUSTOMISATIONS ---------- */
    const curTheme = ctx.theme;
    const curAccent = ctx.accent;
    return `
      <section class="rd-section" data-el="Settings Customisations › Appearance Chooser">
        <h3 class="rd-sec-title">Appearance</h3>
        <div class="rd-appearance-grid">
          <button type="button" class="rd-theme-tile${curTheme === 'dark' ? ' is-on' : ''}" aria-pressed="${curTheme === 'dark'}" data-rd-set-theme="dark" data-el="Customisations › Appearance: Dark">
            <span class="rd-theme-preview">
              <span class="rd-theme-preview__rail"></span>
              <span class="rd-theme-preview__pane">
                <span class="rd-theme-preview__bar"></span>
                <span class="rd-theme-preview__line"></span>
              </span>
            </span>
            <span class="rd-style-name">Dark</span>
            <span class="rd-style-desc">Low-glare obsidian for PoE2 overlays</span>
          </button>
          <button type="button" class="rd-theme-tile${curTheme === 'light' ? ' is-on' : ''}" aria-pressed="${curTheme === 'light'}" data-rd-set-theme="light" data-el="Customisations › Appearance: Light">
            <span class="rd-theme-preview rd-theme-preview--light">
              <span class="rd-theme-preview__rail"></span>
              <span class="rd-theme-preview__pane">
                <span class="rd-theme-preview__bar"></span>
                <span class="rd-theme-preview__line"></span>
              </span>
            </span>
            <span class="rd-style-name">Light</span>
            <span class="rd-style-desc">Crisp alabaster daylight workspace</span>
          </button>
        </div>
      </section>

      <section class="rd-section" data-el="Settings Customisations › Accent Color">
        <h3 class="rd-sec-title">Accent color</h3>
        <div class="rd-swatches" data-el="Settings Customisations › Accent Color Swatches">
          ${ACCENTS.map(
            (a) => `
              <button type="button" class="rd-swatch${curAccent === a.id ? ' is-on' : ''}" aria-pressed="${curAccent === a.id}" data-rd-set-accent="${a.id}" data-el="Customisations › Accent: ${a.label}">
                <span class="rd-swatch__dot" data-swatch="${a.id}"></span>
                <span>${a.label}</span>
              </button>
            `,
          ).join('')}
        </div>
      </section>

      <section class="rd-section" data-el="Settings Customisations › Top Bar & Tray">
        <h3 class="rd-sec-title">Floating top bar and tray</h3>
        <div class="rd-setting-list">
          <div class="rd-setting-row">
            <div class="rd-setting-copy">
              <span class="rd-setting-label">Pin floating top bar</span>
              <span class="rd-setting-hint">Hidden by default and never shown inside the main window</span>
            </div>
            <button type="button" role="switch" aria-checked="${proto.pinTopBar}" aria-label="Pin floating top bar" class="rd-switch" data-rd-switch="pinTopBar"><span class="rd-switch__knob"></span></button>
          </div>
          <div class="rd-setting-row">
            <div class="rd-setting-copy">
              <span class="rd-setting-label">Floating bar orientation</span>
              <span class="rd-setting-hint">Layout when the optional floating bar is pinned</span>
            </div>
            <div class="rd-tabs">
              <button type="button" class="rd-tab-btn${proto.barOrient === 'horizontal' ? ' is-on' : ''}" data-rd-orient="horizontal">Horizontal</button>
              <button type="button" class="rd-tab-btn${proto.barOrient === 'vertical' ? ' is-on' : ''}" data-rd-orient="vertical">Vertical</button>
            </div>
          </div>
          <div class="rd-setting-row">
            <div class="rd-setting-copy">
              <span class="rd-setting-label">Show in taskbar always</span>
              <span class="rd-setting-hint">Off by default — closing hides taskbar indicator to tray</span>
            </div>
            <button type="button" role="switch" aria-checked="${proto.showTaskbar}" aria-label="Show in taskbar always" class="rd-switch" data-rd-switch="showTaskbar"><span class="rd-switch__knob"></span></button>
          </div>
        </div>
      </section>

      <section class="rd-section" data-el="Settings Customisations › About & Updates">
        <h3 class="rd-sec-title">About and updates</h3>
        <div class="rd-setting-list">
          <div class="rd-setting-row">
            <div class="rd-row rd-row--start rd-row--nowrap">
              <span class="rd-setting-label rd-kpi-inline">Exalted-UI v0.0.20</span>
              <span class="rd-chip rd-chip--good">Auto-update on</span>
            </div>
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-copy-btn="Up to date">Check updates</button>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">Changelog</button>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">Report issue</button>
            </div>
          </div>
        </div>
      </section>
    `;
  }

  /* ---------- Popovers & Consent Modal ---------- */

  function renderOverlayMarkup(overlayType, ctx) {
    const proto = getProto(ctx || {});

    if (overlayType === 'poe-consent') {
      return `
        <div class="rd-overlay-backdrop" data-rd-close-overlay data-el="Modal › PoE2 Privacy Consent Backdrop">
          <div class="rd-modal" role="dialog" aria-modal="true" aria-label="Connect Path of Exile 2 Account" data-el="Modal › PoE2 Privacy & Security Notice">
            <div class="rd-modal__head">
              <div class="rd-row rd-row--tight">
                <h3 class="rd-sec-title">Connect Path of Exile 2 account</h3>
                <span class="rd-chip rd-chip--warn">Optional</span>
              </div>
              <button type="button" class="rd-win-btn" data-rd-close-overlay aria-label="Close privacy dialog">${svg('winClose', 'rd-svg rd-svg--xs')}</button>
            </div>
            <p class="rd-modal__copy">
              Routine Price Checks and Market Searches stay anonymous (using automatic WEIGHT-to-COUNT anonymous fallback). Connecting is only needed for one-click Instant Buyout Hideout travel.
            </p>
            <div class="rd-band">
              <div class="rd-band__line">Encrypted locally via OS keyring / Windows DPAPI</div>
              <div class="rd-band__line">Strict HTTPS domain allowlist locked to official pathofexile.com Trade2</div>
              <div class="rd-band__line">Session tokens scrubbed from all logs and error banners</div>
            </div>
            <div class="rd-row rd-row--end">
              <button type="button" class="rd-btn rd-btn--sm" data-rd-close-overlay>Cancel</button>
              <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-close-overlay>I agree &amp; connect</button>
            </div>
          </div>
        </div>
      `;
    }

    if (overlayType === 'popovers') {
      return `
        <div class="rd-overlay-backdrop rd-overlay-backdrop--top" data-rd-close-overlay data-el="Popovers › Trade Status & Smart Sort">
          <div class="rd-pop" data-el="Popover › 5-Mode Trade Status">
            <div class="rd-pop__head">
              <span class="rd-pop__title">Trade status</span>
              <span class="rd-pop__sub">5 official modes</span>
            </div>
            <div class="rd-pop__body">
              <div class="rd-pop__list" role="radiogroup" aria-label="Trade status mode">
                ${TRADE_MODES.map(
                  (m) => `
                    <button type="button" role="radio" aria-checked="${proto.tradeMode === m.id}" class="rd-pop-opt${proto.tradeMode === m.id ? ' is-on' : ''}" data-rd-set-trademode="${m.id}">
                      <span class="rd-pop-radio">${proto.tradeMode === m.id ? '<span class="rd-pop-radio__dot"></span>' : ''}</span>
                      <span class="rd-pop-opt__copy">
                        <span class="rd-pop-opt__label">${escapeHtml(m.label)}</span>
                        <span class="rd-pop-opt__desc">${escapeHtml(m.desc)}</span>
                      </span>
                    </button>
                  `,
                ).join('')}
              </div>
            </div>
          </div>

          <div class="rd-pop rd-pop--wide" data-el="Popover › 0-HTTP Multi-Sort & Weighted Filter">
            <div class="rd-pop__head">
              <span class="rd-pop__title">0-HTTP sort &amp; weights</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-set-sortmode="Best Value">Reset</button>
            </div>
            <div class="rd-pop__body">
              <span class="rd-caption">Instant local re-sort (&lt;0.1ms, Ex-normalized)</span>
              <div class="rd-cat-strip">
                ${MARKET_SORT_MODES.map(
                  (m) => `
                    <button type="button" class="rd-filter-chip rd-filter-chip--sm${proto.sortMode === m.id ? ' is-on' : ''}" aria-pressed="${proto.sortMode === m.id}" data-rd-set-sortmode="${m.id}">
                      <span>${escapeHtml(m.short)}</span>
                    </button>
                  `,
                ).join('')}
              </div>
              <span class="rd-caption">Active weighted stat group (anonymous-safe)</span>
              <div class="rd-pop__list">
                <div class="rd-pop-stat">
                  <span class="rd-pop-stat__name">+# to maximum Life</span>
                  <span class="rd-stepper">
                    <button type="button" class="rd-stepper__btn" aria-label="Decrease Life weight">${svg('minus', 'rd-svg rd-svg--xs')}</button>
                    <span class="rd-stepper__val">1.0×</span>
                    <button type="button" class="rd-stepper__btn" aria-label="Increase Life weight">${svg('plus', 'rd-svg rd-svg--xs')}</button>
                  </span>
                </div>
                <div class="rd-pop-stat">
                  <span class="rd-pop-stat__name">+# to Spirit</span>
                  <span class="rd-stepper">
                    <button type="button" class="rd-stepper__btn" aria-label="Decrease Spirit weight">${svg('minus', 'rd-svg rd-svg--xs')}</button>
                    <span class="rd-stepper__val">1.8×</span>
                    <button type="button" class="rd-stepper__btn" aria-label="Increase Spirit weight">${svg('plus', 'rd-svg rd-svg--xs')}</button>
                  </span>
                </div>
              </div>
            </div>
            <div class="rd-pop__foot">
              <span class="rd-age-col">Outlier bait deprioritized</span>
              <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-close-overlay>Apply sort</button>
            </div>
          </div>
        </div>
      `;
    }
    return '';
  }

  /* ---------- Minimal Beside-Item Price Check Popup (396×244) ---------- */

  function renderMinimalPricePopupMarkup(proto) {
    const isUnid = proto.pricePopupVariant === 'unidentified';

    const tooltipHtml = isUnid
      ? `
        <div class="rd-poe-tooltip rd-poe-tooltip--unid" data-el="In-Game PoE2 Hovered Tooltip (Unidentified)">
          <div class="rd-poe-tooltip__head">
            <span class="rd-poe-tooltip__tag">Hovered PoE2 item</span>
            <span class="rd-poe-tooltip__name">Ornate Plate</span>
          </div>
          <div class="rd-poe-tooltip__specs">
            <span>Body Armour</span>
            <span>Armour: <strong>412</strong></span>
            <span>Item Level: <strong>79</strong></span>
          </div>
          <div class="rd-poe-tooltip__unid">Unidentified (Tier 4)</div>
        </div>
      `
      : `
        <div class="rd-poe-tooltip rd-poe-tooltip--rare" data-el="In-Game PoE2 Hovered Tooltip (Identified)">
          <div class="rd-poe-tooltip__head">
            <span class="rd-poe-tooltip__tag">Hovered PoE2 item</span>
            <span class="rd-poe-tooltip__name">Woe Wrap</span>
            <span class="rd-poe-tooltip__base">Ornate Plate</span>
          </div>
          <div class="rd-poe-tooltip__specs">
            <span>Body Armour</span>
            <span>Armour: <strong>486</strong></span>
            <span>Item Level: <strong>79</strong></span>
          </div>
          <div class="rd-poe-tooltip__mods">
            <span>+96 to maximum Life</span>
            <span>+34 to Spirit</span>
            <span>+42% to Fire Resistance</span>
            <span>+28% to Lightning Resistance</span>
          </div>
        </div>
      `;

    if (proto.pricePopupClosed) {
      return `
        <div class="rd-popup-scene">
          ${tooltipHtml}
          <div class="rd-price-popup__closed" role="status" data-el="Minimal Price Popup › Dismissed State">
            <span class="rd-subtext">Popup closed and focus returned to Path of Exile 2</span>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-popup-reopen>Press Ctrl + D to reopen</button>
          </div>
        </div>
      `;
    }

    if (isUnid) {
      const unidPrice = getSmartItemPrice({
        name: 'Ornate Plate — Unidentified (Tier 4)',
        identified: false,
        rarity: 'rare',
      });
      return `
        <div class="rd-popup-scene">
          ${tooltipHtml}
          <div class="rd-price-popup" role="dialog" aria-label="Minimal price check popup (unidentified item)" data-el="Minimal Beside-Item Price Check Popup (Unidentified · 396×244)">
            <div class="rd-price-popup__head">
              <span class="rd-match-thumb rd-match-thumb--bad rd-txt-bad">${svg('shield', 'rd-svg')}</span>
              <div class="rd-price-popup__title-wrap">
                <div class="rd-price-popup__title-row">
                  <h3 class="rd-price-popup__title">Ornate Plate — Unidentified (Tier 4)</h3>
                  ${renderInlinePriceBadge(unidPrice, proto)}
                </div>
                <div class="rd-price-popup__sub">
                  <span>Rare Body Armour</span>
                  <span>iLvl 79</span>
                </div>
              </div>
              <button type="button" class="rd-win-btn rd-win-btn--close" data-rd-popup-close title="Close popup (Esc)" aria-label="Close price check popup">
                ${svg('winClose', 'rd-svg rd-svg--xs')}
              </button>
            </div>

            <div class="rd-price-popup__unid-body" data-el="Minimal Price Popup › Unidentified Explanation">
              <p class="rd-price-popup__unid-title">Unidentified item — modifiers are hidden until identified, so no price is shown</p>
              <p class="rd-price-popup__unid-copy">Identify with a Scroll of Wisdom and press Ctrl + D again to price modifiers, or inspect unrolled Ornate Plate bases.</p>
            </div>

            <div class="rd-price-popup__actions" data-el="Minimal Price Popup › Unidentified Actions">
              <button type="button" class="rd-btn rd-btn--sm" data-rd-popup-expand="unidentified">Show More</button>
              <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-popup-shop="unidentified">Shop Base</button>
            </div>
          </div>
        </div>
      `;
    }

    const idSmartPrice = getSmartItemPrice({
      name: 'Woe Wrap',
      identified: true,
      rarity: 'rare',
      evaluatedPrice: '18–25 ex',
    });

    return `
      <div class="rd-popup-scene">
        ${tooltipHtml}
        <div class="rd-price-popup" role="dialog" aria-label="Minimal price check popup (Woe Wrap)" data-el="Minimal Beside-Item Price Check Popup (Identified · 396×244)">
          <div class="rd-price-popup__head">
            <span class="rd-match-thumb rd-match-thumb--warn rd-txt-rare">${svg('shield', 'rd-svg')}</span>
            <div class="rd-price-popup__title-wrap">
              <div class="rd-price-popup__title-row">
                <h3 class="rd-price-popup__title rd-txt-rare">Woe Wrap</h3>
                ${renderInlinePriceBadge(idSmartPrice, proto)}
              </div>
              <div class="rd-price-popup__sub">
                <span>Ornate Plate</span>
                <span>Rare</span>
                <span>iLvl 79</span>
              </div>
            </div>
            <button type="button" class="rd-win-btn rd-win-btn--close" data-rd-popup-close title="Close popup (Esc)" aria-label="Close price check popup">
              ${svg('winClose', 'rd-svg rd-svg--xs')}
            </button>
          </div>

          <div class="rd-price-popup__hero" data-el="Minimal Price Popup › Estimate Hero">
            <div class="rd-price-popup__hero-left">
              <span class="rd-price-popup__est">18–25 ex</span>
              <span class="rd-delta">+9.4% vs 7d</span>
            </div>
            <span class="rd-price-popup__sample">28 listings · 1 outlier trimmed</span>
          </div>

          <div class="rd-price-popup__rows" data-el="Minimal Price Popup › Live Floor Listings">
            <div class="rd-price-popup__row">
              <span class="rd-dot rd-dot--good" title="Instant Buyout"></span>
              <span class="rd-price-popup__row-price">18 ex</span>
              <span class="rd-price-popup__row-seller">IronBastion</span>
              <span class="rd-price-popup__row-age">Buyout · 6m</span>
            </div>
            <div class="rd-price-popup__row">
              <span class="rd-dot rd-dot--good" title="Instant Buyout"></span>
              <span class="rd-price-popup__row-price">20 ex</span>
              <span class="rd-price-popup__row-seller">WraeclastForge</span>
              <span class="rd-price-popup__row-age">Buyout · 24m</span>
            </div>
            <div class="rd-price-popup__row">
              <span class="rd-dot rd-dot--good" title="Instant Buyout"></span>
              <span class="rd-price-popup__row-price">23 ex</span>
              <span class="rd-price-popup__row-seller">OriathVault</span>
              <span class="rd-price-popup__row-age">Buyout · 1h</span>
            </div>
          </div>

          <div class="rd-price-popup__actions" data-el="Minimal Price Popup › Actions">
            <button type="button" class="rd-btn rd-btn--sm" data-rd-popup-expand="identified">Show More</button>
            <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-popup-shop="identified">Shop Now</button>
          </div>
        </div>
      </div>
    `;
  }

  /* ---------- Floating Live Search Watch Hit & 12×12 / 24×24 Quad Stash Cell Highlight ---------- */

  function renderWatchStashPopupMarkup(proto) {
    const isQuad = proto.stashGridMode === '24x24';
    const cols = isQuad ? 24 : 12;
    const rawCol = Number(proto.stashCellCol || (isQuad ? 14 : 7));
    const rawRow = Number(proto.stashCellRow || (isQuad ? 9 : 4));
    const col = Math.max(1, Math.min(cols - 1, rawCol));
    const row = Math.max(1, Math.min(cols, rawRow));

    const cellsHtml = [];
    for (let r = 1; r <= cols; r += 1) {
      for (let c = 1; c <= cols; c += 1) {
        const isHitPrimary = r === row && c === col;
        const isHitSecond = r === row && c === col + 1;
        const cls = isHitPrimary ? ' is-hit' : isHitSecond ? ' is-hit-alt' : '';
        cellsHtml.push(
          `<button type="button" class="rd-stash-cell${cls}" data-rd-stash-cell="${c}:${r}" aria-label="Stash column ${c}, row ${r}" title="Col ${c}, Row ${r}"></button>`,
        );
      }
    }

    const watchCardHtml = proto.watchDismissed
      ? `
        <div class="rd-price-popup__closed" role="status" data-el="Live Search Watch Hit › Dismissed State">
          <span class="rd-subtext">[WATCH] alert dismissed · Live Watch still listening (2/3 active)</span>
          <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-watch-reopen>Replay Watch Hit</button>
        </div>
      `
      : `
        <div class="rd-watch-card" role="dialog" aria-label="Live search watch hit alert" data-el="Floating [WATCH] Hit Card">
          <div class="rd-watch-card__head">
            <div class="rd-row rd-row--tight">
              <span class="rd-chip rd-chip--accent rd-chip--mono">[WATCH]</span>
              <span class="rd-setting-label">Endgame · Linen Belt</span>
            </div>
            <div class="rd-row rd-row--tight">
              <span class="rd-age-col">2s ago</span>
              <button type="button" class="rd-win-btn rd-win-btn--close" data-rd-watch-dismiss aria-label="Dismiss watch hit">
                ${svg('winClose', 'rd-svg rd-svg--xs')}
              </button>
            </div>
          </div>

          <div class="rd-watch-card__item">
            <span class="rd-match-thumb rd-match-thumb--warn rd-txt-rare">${svg('tag', 'rd-svg')}</span>
            <div class="rd-col rd-col--fill">
              <div class="rd-row">
                <span class="rd-detail-title rd-txt-rare">Pyre Buckle</span>
                <span class="rd-price-col rd-price-col--end">78 ex</span>
              </div>
              <div class="rd-row">
                <span class="rd-age-col">Linen Belt · iLvl 79</span>
                <span class="rd-delta">-14% vs floor</span>
              </div>
            </div>
          </div>

          <div class="rd-watch-card__mods" data-el="Floating [WATCH] Hit Card › Top Mods">
            <div class="rd-watch-card__mod"><span>+108 to maximum Life</span>${renderRollBadge('P1', 96)}</div>
            <div class="rd-watch-card__mod"><span>+34 to Spirit</span>${renderRollBadge('P1', 100)}</div>
            <div class="rd-watch-card__mod"><span>+46% to Fire Resistance</span>${renderRollBadge('S1', 94)}</div>
            <div class="rd-watch-card__mod"><span>26% increased Ignite Magnitude</span>${renderRollBadge('S2', 81)}</div>
          </div>

          <div class="rd-watch-card__foot">
            <div class="rd-col">
              <span class="rd-detail-sub rd-txt-strong">EmberKeep</span>
              <span class="rd-age-col">Instant buyout · Tab “Trade Dump”</span>
            </div>
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--xs ${proto.watchMuted ? 'rd-btn--danger' : 'rd-btn--ghost'}" data-rd-watch-mute>
                ${svg('volumeX', 'rd-svg rd-svg--xs')}
                <span>${proto.watchMuted ? 'Muted' : 'Mute'}</span>
              </button>
              <button type="button" class="rd-btn rd-btn--sm ${proto.watchTraveling ? 'rd-btn--good' : 'rd-btn--primary'}" data-rd-watch-hideout>
                <span>${proto.watchTraveling ? 'In Hideout' : 'Hideout'}</span>
              </button>
            </div>
          </div>
        </div>
      `;

    return `
      <div class="rd-watch-scene">
        ${watchCardHtml}
        <div class="rd-stash-card" role="region" aria-label="Stash cell highlight indicator" data-el="Floating Stash Cell Indicator (12×12 / 24×24 Quad)">
          <div class="rd-stash-card__head">
            <div class="rd-row rd-row--tight rd-row--nowrap">
              ${svg('grid', 'rd-svg rd-svg--xs rd-txt-accent')}
              <span class="rd-setting-label rd-kpi-inline">Stash highlight</span>
            </div>
            <div class="rd-tabs" role="tablist" aria-label="Stash grid size">
              <button type="button" role="tab" aria-selected="${!isQuad}" class="rd-tab-btn${!isQuad ? ' is-on' : ''}" data-rd-stash-mode="12x12">12×12</button>
              <button type="button" role="tab" aria-selected="${isQuad}" class="rd-tab-btn${isQuad ? ' is-on' : ''}" data-rd-stash-mode="24x24">24×24 Quad</button>
            </div>
          </div>

          <div class="rd-row">
            <span class="rd-detail-sub">Tab “Trade Dump” · <strong class="rd-txt-accent">Col ${col}, Row ${row}</strong></span>
            <span class="rd-chip rd-chip--mono">${isQuad ? '24×24 Quad' : '12×12'} · 2×1</span>
          </div>

          <div class="rd-stash-grid" style="--rd-stash-cols:${cols}" data-el="Stash Cell Grid (${isQuad ? '24×24 Quad' : '12×12'})">
            ${cellsHtml.join('')}
          </div>

          <div class="rd-stash-foot">
            <span class="rd-age-col">Pyre Buckle · 78 ex${proto.watchTraveling ? ' · Ready in Hideout' : ''}</span>
            <span class="rd-age-col">Click cell to move</span>
          </div>
        </div>
      </div>
    `;
  }

  /* ---------- Full Window Renderer & Live Action Wiring ---------- */

  function renderRedesignWindow(opts) {
    const {
      section,
      subtab,
      theme,
      accent,
      size,
      rail,
      overlay,
      interactive,
      activeDbEntry,
      dbQuery,
      dbFilter,
      proto,
      onAction,
    } = opts;

    const normalizedSection = section === 'runs' ? 'dungeons' : section;
    const activeGroup = NAV_TREE.find((g) => g.id === normalizedSection) || NAV_TREE[0];
    const activeTab =
      subtab === 'states'
        ? { id: 'states', label: 'Data States' }
        : activeGroup.tabs.find((t) => t.id === subtab) || activeGroup.tabs[0];
    const effectiveOverlay = proto?.liveOverlay !== undefined && proto?.liveOverlay !== null ? proto.liveOverlay : overlay;

    const curProto = getProto({ proto });
    const isWatchStage = Boolean(curProto.watchPopupMode);
    const isPopupStage = Boolean(curProto.pricePopupMode || isWatchStage);

    const win = document.createElement('div');
    win.className = `rd-win${rail ? ' is-rail' : ''}${isPopupStage ? ' rd-win--popup-stage' : ''}`;
    win.dataset.rdTheme = theme;
    win.dataset.rdAccent = accent;
    win.dataset.rdSize = size;
    win.dataset.el = isWatchStage
      ? 'Floating Watch Hit & Stash Cell Highlight'
      : isPopupStage
        ? `Beside-Item Price Popup (${curProto.pricePopupVariant === 'unidentified' ? 'Unidentified' : 'Identified'})`
        : `Window (${activeGroup.label} › ${activeTab.label})`;

    const renderGroupHtml = (g) => {
      const isActive = g.id === activeGroup.id;
      const hasTree = g.navStyle === 'tree' && g.tabs.length > 1;
      const tip = g.shortcut ? `${g.label} (${g.shortcut})` : g.label;
      return `
        <div class="rd-nav__branch">
          <button
            type="button"
            class="rd-nav__row${isActive ? ' is-on' : ''}${isActive && hasTree ? ' is-open' : ''}"
            data-rd-group="${g.id}"
            data-el="Sidebar › ${g.label}"
            title="${tip}"
          >
            <span class="rd-nav__ico">${svg(g.icon)}</span>
            <span class="rd-nav__label">${g.label}</span>
            ${hasTree ? `<span class="rd-nav__chev">${svg('chevRight', 'rd-svg rd-svg--xs')}</span>` : ''}
          </button>
          ${hasTree && isActive ? `
            <div class="rd-nav__sub" data-el="Sidebar Tree › ${g.label}">
              ${g.tabs
                .map(
                  (t) => `
                    <button
                      type="button"
                      class="rd-nav__leaf${t.id === activeTab.id ? ' is-on' : ''}"
                      data-rd-nav="${g.id}:${t.id}"
                      data-el="Sidebar Tree › ${g.label} › ${t.label}"
                      title="${g.label} › ${t.label}"
                    >
                      <span class="rd-nav__leaf-ico">${svg(t.icon, 'rd-svg rd-svg--xs')}</span>
                      <span class="rd-nav__leaf-label">${t.label}</span>
                    </button>
                  `,
                )
                .join('')}
            </div>
          ` : ''}
        </div>
      `;
    };

    const topGroups = NAV_TREE.filter((g) => g.placement === 'top').map(renderGroupHtml).join('');
    const bottomGroups = NAV_TREE.filter((g) => g.placement === 'bottom').map(renderGroupHtml).join('');
    const showTopTabs = activeGroup.navStyle === 'tabs' && activeGroup.tabs.length > 1;
    const isFillBody =
      (activeGroup.id === 'database' && activeTab.id === 'search') ||
      (activeGroup.id === 'market' && activeTab.id === 'results') ||
      activeGroup.id === 'notebook';
    const isDenseBody =
      (activeGroup.id === 'database' && activeTab.id === 'inspect') ||
      (activeGroup.id === 'market' && activeTab.id === 'search') ||
      (activeGroup.id === 'filters' && activeTab.id === 'customize');

    win.innerHTML = isWatchStage
      ? renderWatchStashPopupMarkup(curProto)
      : isPopupStage
        ? renderMinimalPricePopupMarkup(curProto)
        : `
      <div class="rd-shell">
        <aside class="rd-side" data-el="Left Sidebar (${rail ? 'Icon-Only Rail' : 'Expanded Tree'})">
          <div class="rd-side__brand" data-el="Sidebar › Brand & Collapse Header">
            <div class="rd-side__brand-left">
              <button
                type="button"
                class="rd-logo-btn"
                ${rail ? 'data-rd-toggle-rail' : ''}
                data-el="Sidebar › Brand Logo${rail ? ' (Hover to Expand)' : ''}"
                title="${rail ? 'Expand sidebar' : 'Exalted-UI'}"
                aria-label="${rail ? 'Expand sidebar' : 'Exalted-UI'}"
              >
                <img src="/assets/exalted-icon-64.png" alt="Exalted-UI" class="rd-side__logo" width="20" height="20" />
                <span class="rd-logo-btn__expand">${svg('chevRight', 'rd-svg')}</span>
              </button>
              <span class="rd-side__brand-name">Exalted-UI</span>
            </div>
            <button
              type="button"
              class="rd-collapse-btn"
              data-rd-toggle-rail
              data-el="Sidebar › Collapse Toggle"
              title="Collapse sidebar to icons only"
              aria-label="Collapse sidebar to icons only"
            >
              ${svg('chevLeft', 'rd-svg rd-svg--sm')}
            </button>
          </div>
          <nav class="rd-nav" aria-label="Exalted-UI navigation">
            ${topGroups}
            <div class="rd-nav__spacer"></div>
            ${bottomGroups}
          </nav>
        </aside>

        <section class="rd-main" data-el="Workspace Main Pane">
          <div class="rd-topbar" data-el="Window Header Bar">
            <div class="rd-topbar__right" data-el="Header › Window Controls">
              <button
                type="button"
                class="rd-win-pill${proto.pinOnTop ? ' is-pinned' : ''}"
                data-rd-toggle-pin-top
                aria-pressed="${Boolean(proto.pinOnTop)}"
                title="${proto.pinOnTop ? 'Pinned on top of all windows (click to show over PoE2 only)' : 'Pin on top of all windows (off: stays over PoE2 only and pops up on keystrokes)'}"
              >
                ${svg('pin', 'rd-svg rd-svg--xs')}
                <span>${proto.pinOnTop ? 'Pinned' : 'Pin'}</span>
              </button>
              <button
                type="button"
                class="rd-win-pill rd-win-pill--hide"
                title="Hide — minimizes Exalted-UI to the taskbar"
                aria-label="Hide window to taskbar"
              >
                <span>Hide</span>
              </button>
            </div>
          </div>

          ${showTopTabs ? `
            <div class="rd-page-head" data-el="Section Header & Top Tabs">
              <h2 class="rd-page-title">${activeGroup.label}</h2>
              <div class="rd-tabs" role="tablist" data-el="Top Tabs › ${activeGroup.label}">
                ${activeGroup.tabs
                  .map(
                    (t) => `
                      <button
                        type="button"
                        role="tab"
                        aria-selected="${t.id === activeTab.id}"
                        class="rd-tab-btn${t.id === activeTab.id ? ' is-on' : ''}"
                        data-rd-nav="${activeGroup.id}:${t.id}"
                        data-el="Top Tab › ${t.label}"
                      >${t.label}</button>
                    `,
                  )
                  .join('')}
              </div>
            </div>
          ` : ''}

          <div class="rd-body${isFillBody ? ' rd-body--fill' : isDenseBody ? ' rd-body--dense' : ''}">
            ${renderBodyContent(activeGroup.id, activeTab.id, { theme, accent, activeDbEntry, dbQuery, dbFilter, proto })}
          </div>

          <footer class="rd-foot" data-el="Window Status Footer">
            <div class="rd-foot__hints">
              <span class="rd-foot__item"><span class="rd-foot__key">Ctrl+D</span><span>Price</span></span>
              <span class="rd-foot__item"><span class="rd-foot__key">Ctrl+S</span><span>Market</span></span>
              <span class="rd-foot__item"><span class="rd-foot__key">Ctrl+W</span><span>Database</span></span>
              <span class="rd-foot__item"><span class="rd-foot__key">F7/F8</span><span>Dungeons</span></span>
            </div>
            <span class="rd-foot__ver">v0.0.20</span>
          </footer>
        </section>
      </div>
      ${effectiveOverlay ? renderOverlayMarkup(effectiveOverlay, { proto }) : ''}
    `;

    if (interactive && onAction) {
      win.addEventListener('click', (ev) => {
        if (document.getElementById('app')?.classList.contains('is-annotating')) return;

        // 0. Minimal Beside-Item Price Check Popup interactive actions
        if (ev.target.closest('[data-rd-popup-close]')) {
          onAction({ type: 'protoPatch', patch: { pricePopupClosed: true } });
          return;
        }
        if (ev.target.closest('[data-rd-popup-reopen]')) {
          onAction({ type: 'protoPatch', patch: { pricePopupClosed: false } });
          return;
        }
        const popupExpand = ev.target.closest('[data-rd-popup-expand]');
        if (popupExpand) {
          const variant = popupExpand.dataset.rdPopupExpand;
          onAction({
            type: 'protoPatch',
            patch: {
              pricePopupMode: false,
              pricePopupClosed: false,
              cameFromPopup: variant,
              priceCheckItem: variant === 'unidentified' ? 'unid_ornate_plate' : 'woe_wrap',
            },
          });
          onAction({ type: 'nav', section: 'market', subtab: 'price' });
          return;
        }
        const popupShop = ev.target.closest('[data-rd-popup-shop]');
        if (popupShop) {
          const variant = popupShop.dataset.rdPopupShop;
          onAction({
            type: 'protoPatch',
            patch: {
              pricePopupMode: false,
              pricePopupClosed: false,
              cameFromPopup: variant || curProto.cameFromPopup || null,
              marketResultId: 'azcapa_girdle',
              marketQuery:
                variant === 'unidentified'
                  ? 'armour Ornate Plate ilvl:79+ !corrupted'
                  : 'armour life 90 res 65 spirit 30 <=30ex !corrupted',
            },
          });
          onAction({ type: 'nav', section: 'market', subtab: 'results' });
          return;
        }
        if (ev.target.closest('[data-rd-popup-back]')) {
          const variant = curProto.cameFromPopup || curProto.pricePopupVariant || 'identified';
          onAction({
            type: 'protoPatch',
            patch: {
              pricePopupMode: true,
              pricePopupVariant: variant,
              pricePopupClosed: false,
            },
          });
          return;
        }
        const pcSample = ev.target.closest('[data-rd-pc-sample]');
        if (pcSample) {
          const nextItem = pcSample.dataset.rdPcSample;
          const nextStats =
            nextItem === 'stormstring_bow'
              ? [
                  { id: 'phys_pct', label: '#% increased Physical Damage (154%)', min: 135, step: 5, on: true, tier: 'P1', rollPct: 94 },
                  { id: 'aps', label: '#% increased Attack Speed (21%)', min: 17, step: 1, on: true, tier: 'S1', rollPct: 100 },
                  { id: 'flat_phys', label: 'Adds # to # Physical Damage (28–51)', min: 30, step: 2, on: true, tier: 'P2', rollPct: 81 },
                  { id: 'crit', label: '+#% to Critical Damage Bonus (38%)', min: 30, step: 2, on: false, tier: 'S2', rollPct: 78 },
                ]
              : [
                  { id: 'life', label: '+# to maximum Life (94)', min: 80, step: 5, on: true, tier: 'P1', rollPct: 94 },
                  { id: 'eleres', label: '+#% Total Elemental Resistance (Pseudo, 68%)', min: 55, step: 5, on: true, tier: 'S1', rollPct: 100 },
                  { id: 'spirit', label: '+# to Spirit (34)', min: 28, step: 2, on: true, tier: 'P2', rollPct: 81 },
                  { id: 'stun', label: '#% increased Stun Threshold against Heavy Stun (28%)', min: 22, step: 2, on: false, tier: 'S3', rollPct: 64 },
                ];
          onAction({ type: 'protoPatch', patch: { priceCheckItem: nextItem, stats: nextStats, pricePreset: 'smart' } });
          return;
        }
        if (ev.target.closest('[data-rd-toggle-potential]')) {
          onAction({ type: 'protoPatch', patch: { matchPotential: !curProto.matchPotential } });
          return;
        }
        const alvaTierBtn = ev.target.closest('[data-rd-alva-tier]');
        if (alvaTierBtn) {
          onAction({ type: 'protoPatch', patch: { alvaStackTier: alvaTierBtn.dataset.rdAlvaTier } });
          return;
        }
        const baseFilterBtn = ev.target.closest('[data-rd-base-filter]');
        if (baseFilterBtn) {
          const [mode, baseName] = baseFilterBtn.dataset.rdBaseFilter.split(':');
          const curPins = Array.isArray(curProto.filterPins) ? [...curProto.filterPins] : [...DEFAULT_PROTO.filterPins];
          const idx = curPins.findIndex((p) => p.name.toLowerCase() === baseName.toLowerCase());
          const targetAction = mode === 'hide' ? 'Hide' : 'Show';
          if (idx >= 0 && curPins[idx].action === targetAction) {
            curPins.splice(idx, 1);
          } else if (idx >= 0) {
            curPins[idx] = Object.assign({}, curPins[idx], {
              action: targetAction,
              tone: mode === 'hide' ? 'danger' : 'good',
            });
          } else {
            curPins.push({
              name: baseName,
              action: targetAction,
              tone: mode === 'hide' ? 'danger' : 'good',
              rarity: 'normal',
              scope: 'Any',
            });
          }
          onAction({ type: 'protoPatch', patch: { filterPins: curPins, filterInstalled: false } });
          return;
        }
        const muteSellerBtn = ev.target.closest('[data-rd-mute-seller]');
        if (muteSellerBtn) {
          const seller = muteSellerBtn.dataset.rdMuteSeller;
          const nextMuted = curProto.mutedSellers.includes(seller)
            ? curProto.mutedSellers.filter((s) => s !== seller)
            : [...curProto.mutedSellers, seller];
          onAction({ type: 'protoPatch', patch: { mutedSellers: nextMuted, lastMutedSeller: seller } });
          return;
        }
        if (ev.target.closest('[data-rd-unmute-all]')) {
          onAction({ type: 'protoPatch', patch: { mutedSellers: [], lastMutedSeller: null } });
          return;
        }
        if (ev.target.closest('[data-rd-toggle-pob]')) {
          onAction({ type: 'protoPatch', patch: { pobImportOpen: !curProto.pobImportOpen } });
          return;
        }
        if (ev.target.closest('[data-rd-pob-load]')) {
          onAction({
            type: 'protoPatch',
            patch: {
              pobImported: true,
              pobImportOpen: false,
              pobActiveSlot: 'belt',
              eqFilters: Object.assign({}, curProto.eqFilters, { maxLv: '88', maxStr: '96', maxDex: '212' }),
            },
          });
          return;
        }
        const pobSlotBtn = ev.target.closest('[data-rd-pob-slot]');
        if (pobSlotBtn) {
          const slot = POB2_SAMPLE_BUILD.slots.find((s) => s.id === pobSlotBtn.dataset.rdPobSlot);
          if (slot) {
            onAction({
              type: 'protoPatch',
              patch: {
                pobActiveSlot: slot.id,
                marketQuery: slot.query,
                smartPreset: slot.preset,
                statGroupMode: 'WEIGHT',
                eqFilters: Object.assign({}, curProto.eqFilters, slot.eq),
              },
            });
          }
          return;
        }
        const savedFolderBtn = ev.target.closest('[data-rd-saved-folder]');
        if (savedFolderBtn) {
          onAction({ type: 'protoPatch', patch: { savedFolder: savedFolderBtn.dataset.rdSavedFolder } });
          return;
        }
        if (ev.target.closest('[data-rd-toggle-share-folder]')) {
          onAction({ type: 'protoPatch', patch: { shareImportOpen: !curProto.shareImportOpen } });
          return;
        }
        if (ev.target.closest('[data-rd-import-folder]')) {
          const curSaved = Array.isArray(curProto.savedSearches) ? [...curProto.savedSearches] : [...DEFAULT_PROTO.savedSearches];
          const targetFolder = curProto.savedFolder && curProto.savedFolder !== 'All' ? curProto.savedFolder : 'Endgame';
          if (!curSaved.some((s) => s.id === 'ss_imported_shared')) {
            curSaved.unshift({
              id: 'ss_imported_shared',
              folder: targetFolder,
              title: 'Imported: Solar Amulet — +2 Projectile Skills + Spirit',
              meta: 'Imported folder code · Instant Buyout, max 2 div',
              watching: false,
            });
          }
          onAction({
            type: 'protoPatch',
            patch: { savedSearches: curSaved, shareImportOpen: false, shareImportDraft: '' },
          });
          return;
        }
        const toggleWatchBtn = ev.target.closest('[data-rd-toggle-watch]');
        if (toggleWatchBtn && !toggleWatchBtn.disabled) {
          const targetId = toggleWatchBtn.dataset.rdToggleWatch;
          const curSaved = Array.isArray(curProto.savedSearches) ? curProto.savedSearches.map((s) => Object.assign({}, s)) : [];
          const activeCount = curSaved.filter((s) => s.watching).length;
          const hit = curSaved.find((s) => s.id === targetId);
          if (hit) {
            if (hit.watching) {
              hit.watching = false;
            } else if (activeCount < 3) {
              hit.watching = true;
            }
          }
          onAction({ type: 'protoPatch', patch: { savedSearches: curSaved } });
          return;
        }
        if (ev.target.closest('[data-rd-watch-dismiss]')) {
          onAction({ type: 'protoPatch', patch: { watchDismissed: true } });
          return;
        }
        if (ev.target.closest('[data-rd-watch-reopen]')) {
          onAction({ type: 'protoPatch', patch: { watchDismissed: false, watchTraveling: false } });
          return;
        }
        if (ev.target.closest('[data-rd-watch-hideout]')) {
          onAction({ type: 'protoPatch', patch: { watchTraveling: !curProto.watchTraveling } });
          return;
        }
        if (ev.target.closest('[data-rd-watch-mute]')) {
          onAction({ type: 'protoPatch', patch: { watchMuted: !curProto.watchMuted } });
          return;
        }
        const stashModeBtn = ev.target.closest('[data-rd-stash-mode]');
        if (stashModeBtn) {
          const nextMode = stashModeBtn.dataset.rdStashMode;
          const nextCol = nextMode === '24x24' ? 14 : 7;
          const nextRow = nextMode === '24x24' ? 9 : 4;
          onAction({ type: 'protoPatch', patch: { stashGridMode: nextMode, stashCellCol: nextCol, stashCellRow: nextRow } });
          return;
        }
        const stashCellBtn = ev.target.closest('[data-rd-stash-cell]');
        if (stashCellBtn) {
          const [c, r] = stashCellBtn.dataset.rdStashCell.split(':').map(Number);
          onAction({ type: 'protoPatch', patch: { stashCellCol: c, stashCellRow: r } });
          return;
        }
        const pcOpen = ev.target.closest('[data-rd-pc-open]');
        if (pcOpen) {
          onAction({ type: 'protoPatch', patch: { priceCheckItem: pcOpen.dataset.rdPcOpen } });
          onAction({ type: 'nav', section: 'market', subtab: 'price' });
          return;
        }
        const quickPinBtn = ev.target.closest('[data-rd-quick-pin]');
        if (quickPinBtn) {
          const targetName = quickPinBtn.dataset.rdQuickPin;
          const curPins = Array.isArray(curProto.filterPins) ? [...curProto.filterPins] : [...DEFAULT_PROTO.filterPins];
          const existingIdx = curPins.findIndex((p) => p.name === targetName);
          if (existingIdx >= 0) {
            curPins.splice(existingIdx, 1);
          } else {
            const def = QUICK_PIN_ITEMS.find((q) => q.name === targetName) || {
              name: targetName,
              action: 'Show',
              tone: 'good',
              rarity: 'normal',
            };
            curPins.push(Object.assign({}, def, { scope: curProto.filterPinScope || 'Any' }));
          }
          onAction({ type: 'protoPatch', patch: { filterPins: curPins, filterInstalled: false } });
          return;
        }
        const cyclePinScopeBtn = ev.target.closest('[data-rd-cycle-pin-scope]');
        if (cyclePinScopeBtn) {
          ev.stopPropagation();
          const targetName = cyclePinScopeBtn.dataset.rdCyclePinScope;
          const order = ['Any', 'Chance', 'Unique/Rare'];
          const curPins = (Array.isArray(curProto.filterPins) ? curProto.filterPins : DEFAULT_PROTO.filterPins).map((p) => {
            if (p.name !== targetName) return p;
            const curSc = p.scope || 'Any';
            const nextSc = order[(order.indexOf(curSc) + 1) % order.length];
            return Object.assign({}, p, { scope: nextSc });
          });
          onAction({ type: 'protoPatch', patch: { filterPins: curPins, filterInstalled: false } });
          return;
        }
        const unpinBtn = ev.target.closest('[data-rd-unpin]');
        if (unpinBtn) {
          const targetName = unpinBtn.dataset.rdUnpin;
          const curPins = (Array.isArray(curProto.filterPins) ? curProto.filterPins : DEFAULT_PROTO.filterPins).filter(
            (p) => p.name !== targetName,
          );
          onAction({ type: 'protoPatch', patch: { filterPins: curPins, filterInstalled: false } });
          return;
        }

        // 1. Inline Wiki Hyperlink click (works across Market, Price Check, Database, Inspect, Dungeons)
        const wikiLink = ev.target.closest('[data-rd-wiki-link]');
        if (wikiLink) {
          ev.stopPropagation();
          onAction({
            type: 'wikiNavigate',
            targetId: wikiLink.dataset.rdWikiLink,
            fromSection: activeGroup.id,
            fromSubtab: activeTab.id,
            currentDbEntry: activeDbEntry,
          });
          return;
        }

        // 2. Wiki Navigation Strip controls (Back, Forward, Breadcrumb, Back to Market / Price Check)
        if (ev.target.closest('[data-rd-wiki-origin]')) {
          onAction({ type: 'wikiRestoreOrigin' });
          return;
        }
        if (ev.target.closest('[data-rd-wiki-back]')) {
          onAction({ type: 'wikiStep', delta: -1 });
          return;
        }
        if (ev.target.closest('[data-rd-wiki-fwd]')) {
          onAction({ type: 'wikiStep', delta: 1 });
          return;
        }
        const wikiCrumb = ev.target.closest('[data-rd-wiki-crumb]');
        if (wikiCrumb) {
          onAction({ type: 'wikiJumpCrumb', index: Number(wikiCrumb.dataset.rdWikiCrumb) });
          return;
        }

        // 3. Close overlay if clicking backdrop or close button
        const closeOv = ev.target.closest('[data-rd-close-overlay]');
        if (closeOv) {
          if (closeOv.classList.contains('rd-overlay-backdrop') && ev.target !== closeOv) {
            /* Clicked inside modal/popover body — do not close */
          } else {
            onAction({ type: 'closeOverlay' });
            return;
          }
        }

        // 4. Silent in-place button feedback (AS-W04)
        const testSoundBtn = ev.target.closest('[data-rd-test-sound]');
        if (testSoundBtn && !testSoundBtn.disabled) {
          playFilterPreviewSound(curProto.filterSound);
        }

        const dungeonRxBtn = ev.target.closest('[data-rd-dungeon-regex]');
        if (dungeonRxBtn) {
          const rxId = dungeonRxBtn.dataset.rdDungeonRegex;
          const rxObj = DUNGEON_STASH_REGEX_CHIPS.find((r) => r.id === rxId);
          if (rxObj) {
            try {
              navigator.clipboard?.writeText?.(rxObj.regex);
            } catch {
              /* clipboard optional */
            }
          }
          onAction({ type: 'protoPatch', patch: { activeDungeonRegex: rxId } });
          return;
        }

        const copyBtn = ev.target.closest('[data-rd-copy-btn]');
        if (copyBtn) {
          if (copyBtn.dataset.rdCopyText) {
            try {
              navigator.clipboard?.writeText?.(copyBtn.dataset.rdCopyText);
            } catch {
              /* clipboard optional */
            }
          }
          const doneLabel = copyBtn.dataset.rdCopyBtn;
          if (!copyBtn.dataset.origHtml) copyBtn.dataset.origHtml = copyBtn.innerHTML;
          copyBtn.classList.add('is-done');
          copyBtn.textContent = doneLabel;
          setTimeout(() => {
            copyBtn.classList.remove('is-done');
            if (copyBtn.dataset.origHtml) copyBtn.innerHTML = copyBtn.dataset.origHtml;
          }, 2200);
          if (copyBtn.dataset.rdQuickLog) {
            onAction({ type: 'addDrop', name: copyBtn.dataset.rdQuickLog, each: 90, kind: 'Rare', tone: 'warn', liquid: false });
          }
          return;
        }

        const openOv = ev.target.closest('[data-rd-open-overlay]');
        if (openOv) {
          onAction({ type: 'openOverlay', value: openOv.dataset.rdOpenOverlay });
          return;
        }

        const shopEntryBtn = ev.target.closest('[data-rd-shop-entry]');
        if (shopEntryBtn) {
          onAction({ type: 'shopEntry', query: shopEntryBtn.dataset.rdShopEntry });
          return;
        }

        const shorthandBtn = ev.target.closest('[data-rd-shorthand]');
        if (shorthandBtn) {
          onAction({ type: 'protoPatch', patch: { marketQuery: shorthandBtn.dataset.rdShorthand } });
          return;
        }

        const smartPresetBtn = ev.target.closest('[data-rd-smart-preset]');
        if (smartPresetBtn) {
          onAction({
            type: 'protoPatch',
            patch: {
              smartPreset: smartPresetBtn.dataset.rdSmartPreset,
              statGroupMode: 'WEIGHT',
              sortMode: 'Best Value',
            },
          });
          return;
        }

        const statGroupModeBtn = ev.target.closest('[data-rd-stat-group-mode]');
        if (statGroupModeBtn) {
          onAction({ type: 'protoPatch', patch: { statGroupMode: statGroupModeBtn.dataset.rdStatGroupMode } });
          return;
        }

        const pcGroupBtn = ev.target.closest('[data-rd-pc-group]');
        if (pcGroupBtn) {
          onAction({ type: 'protoPatch', patch: { priceGroupMode: pcGroupBtn.dataset.rdPcGroup } });
          return;
        }

        if (ev.target.closest('[data-rd-toggle-equip]')) {
          const cur = getProto({ proto });
          onAction({ type: 'protoPatch', patch: { showEquipFilters: !cur.showEquipFilters } });
          return;
        }

        if (ev.target.closest('[data-rd-cycle-age]')) {
          const cur = getProto({ proto });
          const idx = LISTED_AGES.indexOf(cur.listedAge);
          const next = LISTED_AGES[(idx + 1) % LISTED_AGES.length];
          onAction({ type: 'protoPatch', patch: { listedAge: next } });
          return;
        }

        if (ev.target.closest('[data-rd-cycle-sort]')) {
          const cur = getProto({ proto });
          const idx = MARKET_SORT_MODES.findIndex((m) => m.id === cur.sortMode);
          const next = MARKET_SORT_MODES[(idx + 1) % MARKET_SORT_MODES.length].id;
          onAction({ type: 'protoPatch', patch: { sortMode: next } });
          return;
        }

        const tradeModeBtn = ev.target.closest('[data-rd-set-trademode]');
        if (tradeModeBtn) {
          onAction({ type: 'protoPatch', patch: { tradeMode: tradeModeBtn.dataset.rdSetTrademode } });
          return;
        }

        const sortModeBtn = ev.target.closest('[data-rd-set-sortmode]');
        if (sortModeBtn) {
          onAction({ type: 'protoPatch', patch: { sortMode: sortModeBtn.dataset.rdSetSortmode } });
          return;
        }

        const presetBtn = ev.target.closest('[data-rd-preset]');
        if (presetBtn) {
          onAction({ type: 'pricePreset', value: presetBtn.dataset.rdPreset });
          return;
        }

        const statToggle = ev.target.closest('[data-rd-stat-toggle]');
        if (statToggle) {
          onAction({ type: 'statToggle', id: statToggle.dataset.rdStatToggle });
          return;
        }

        const statStep = ev.target.closest('[data-rd-stat-step]');
        if (statStep) {
          const [id, dir] = statStep.dataset.rdStatStep.split(':');
          onAction({ type: 'statStep', id, dir: Number(dir) });
          return;
        }

        const marketItem = ev.target.closest('[data-rd-market-item]');
        if (marketItem) {
          onAction({ type: 'protoPatch', patch: { marketResultId: marketItem.dataset.rdMarketItem } });
          return;
        }

        const archetypeBtn = ev.target.closest('[data-rd-archetype]');
        if (archetypeBtn) {
          onAction({ type: 'protoPatch', patch: { waystoneArchetype: archetypeBtn.dataset.rdArchetype } });
          return;
        }

        const rxPresetBtn = ev.target.closest('[data-rd-regex-preset]');
        if (rxPresetBtn) {
          onAction({ type: 'protoPatch', patch: { stashRegexPreset: rxPresetBtn.dataset.rdRegexPreset } });
          return;
        }

        if (ev.target.closest('[data-rd-db-tradeable]')) {
          const cur = getProto({ proto });
          onAction({ type: 'protoPatch', patch: { dbTradeable: !cur.dbTradeable } });
          return;
        }

        if (ev.target.closest('[data-rd-db-sort]')) {
          const cur = getProto({ proto });
          const idx = DB_SORT_MODES.findIndex((s) => s.id === cur.dbSort);
          const next = DB_SORT_MODES[(idx + 1) % DB_SORT_MODES.length].id;
          onAction({ type: 'protoPatch', patch: { dbSort: next } });
          return;
        }

        const addDrop = ev.target.closest('[data-rd-add-drop]');
        if (addDrop) {
          const [name, each, kind, tone, liq] = addDrop.dataset.rdAddDrop.split(':');
          onAction({ type: 'addDrop', name, each: Number(each), kind, tone, liquid: liq !== '0' });
          return;
        }

        if (ev.target.closest('[data-rd-toggle-snapshot]')) {
          onAction({ type: 'protoPatch', patch: { showListedSnapshot: !curProto.showListedSnapshot } });
          return;
        }
        const runCostBtn = ev.target.closest('[data-rd-run-cost]');
        if (runCostBtn) {
          const nextCost = Math.max(0, Math.min(500, (curProto.runCostEx || 0) + Number(runCostBtn.dataset.rdRunCost)));
          onAction({ type: 'protoPatch', patch: { runCostEx: nextCost } });
          return;
        }

        if (ev.target.closest('[data-rd-run-pause]')) {
          onAction({ type: 'toggleRunPause' });
          return;
        }
        if (ev.target.closest('[data-rd-run-discard]')) {
          onAction({ type: 'protoPatch', patch: { runDiscarded: true, runPaused: true } });
          return;
        }
        if (ev.target.closest('[data-rd-run-undo]')) {
          onAction({ type: 'protoPatch', patch: { runDiscarded: false, runPaused: false } });
          return;
        }

        const rankSort = ev.target.closest('[data-rd-rank-sort]');
        if (rankSort) {
          onAction({ type: 'protoPatch', patch: { rankingsSort: rankSort.dataset.rdRankSort } });
          return;
        }

        const noteSize = ev.target.closest('[data-rd-note-size]');
        if (noteSize) {
          onAction({ type: 'protoPatch', patch: { noteSize: noteSize.dataset.rdNoteSize } });
          return;
        }

        if (ev.target.closest('[data-rd-filter-install]')) {
          onAction({ type: 'protoPatch', patch: { filterInstalled: true } });
          return;
        }
        if (ev.target.closest('[data-rd-filter-cloud]')) {
          onAction({ type: 'protoPatch', patch: { filterCloudSynced: !curProto.filterCloudSynced } });
          return;
        }
        if (ev.target.closest('[data-rd-sync-build]')) {
          onAction({
            type: 'protoPatch',
            patch: {
              filterDefense: POB2_SAMPLE_BUILD.defense,
              filterWeapon: POB2_SAMPLE_BUILD.weapon,
              filterBuildSynced: true,
              filterInstalled: false,
            },
          });
          return;
        }
        if (ev.target.closest('[data-rd-filter-mod-only]')) {
          onAction({ type: 'protoPatch', patch: { filterModifiedOnly: !curProto.filterModifiedOnly } });
          return;
        }
        const fSet = ev.target.closest('[data-rd-filter-set]');
        if (fSet) {
          const sepIdx = fSet.dataset.rdFilterSet.indexOf(':');
          const key = fSet.dataset.rdFilterSet.slice(0, sepIdx);
          const val = fSet.dataset.rdFilterSet.slice(sepIdx + 1);
          onAction({ type: 'protoPatch', patch: { [key]: val, filterInstalled: false } });
          return;
        }
        const fUndo = ev.target.closest('[data-rd-filter-undo]');
        if (fUndo) {
          const key = fUndo.dataset.rdFilterUndo;
          const defs = FILTER_TEMPLATE_DEFAULTS[curProto.filterTemplate] || FILTER_TEMPLATE_DEFAULTS.endgame_mapper;
          if (Object.prototype.hasOwnProperty.call(defs, key)) {
            onAction({ type: 'protoPatch', patch: { [key]: defs[key], filterInstalled: false } });
          }
          return;
        }
        const fPinScope = ev.target.closest('[data-rd-pin-scope]');
        if (fPinScope) {
          onAction({ type: 'protoPatch', patch: { filterPinScope: fPinScope.dataset.rdPinScope } });
          return;
        }
        const fTpl = ev.target.closest('[data-rd-filter-tpl]');
        if (fTpl) {
          const tplId = fTpl.dataset.rdFilterTpl;
          const defs = FILTER_TEMPLATE_DEFAULTS[tplId] || FILTER_TEMPLATE_DEFAULTS.endgame_mapper;
          onAction({ type: 'protoPatch', patch: Object.assign({ filterTemplate: tplId, filterInstalled: false }, defs) });
          return;
        }
        const fCust = ev.target.closest('[data-rd-filter-customize]');
        if (fCust) {
          onAction({ type: 'protoPatch', patch: { filterTemplate: fCust.dataset.rdFilterCustomize } });
          onAction({ type: 'nav', section: 'filters', subtab: 'customize' });
          return;
        }
        const fDef = ev.target.closest('[data-rd-filter-def]');
        if (fDef) {
          onAction({ type: 'protoPatch', patch: { filterDefense: fDef.dataset.rdFilterDef, filterBuildSynced: false, filterInstalled: false } });
          return;
        }
        const fWeap = ev.target.closest('[data-rd-filter-weap]');
        if (fWeap) {
          onAction({ type: 'protoPatch', patch: { filterWeapon: fWeap.dataset.rdFilterWeap, filterBuildSynced: false, filterInstalled: false } });
          return;
        }
        const fGold = ev.target.closest('[data-rd-filter-gold]');
        if (fGold) {
          onAction({ type: 'protoPatch', patch: { filterGold: fGold.dataset.rdFilterGold, filterInstalled: false } });
          return;
        }
        const fWs = ev.target.closest('[data-rd-filter-ws]');
        if (fWs) {
          const next = Math.max(1, Math.min(15, (curProto.filterWaystoneMin || 11) + Number(fWs.dataset.rdFilterWs)));
          onAction({ type: 'protoPatch', patch: { filterWaystoneMin: next, filterInstalled: false } });
          return;
        }
        const fTheme = ev.target.closest('[data-rd-filter-theme]');
        if (fTheme) {
          onAction({ type: 'protoPatch', patch: { filterTheme: fTheme.dataset.rdFilterTheme, filterInstalled: false } });
          return;
        }
        const fBeams = ev.target.closest('[data-rd-filter-beams]');
        if (fBeams) {
          onAction({ type: 'protoPatch', patch: { filterBeams: fBeams.dataset.rdFilterBeams, filterInstalled: false } });
          return;
        }
        const fSound = ev.target.closest('[data-rd-filter-sound]');
        if (fSound) {
          onAction({ type: 'protoPatch', patch: { filterSound: fSound.dataset.rdFilterSound, filterInstalled: false } });
          return;
        }

        const swBtn = ev.target.closest('[data-rd-switch]');
        if (swBtn) {
          onAction({ type: 'toggleSwitch', key: swBtn.dataset.rdSwitch });
          return;
        }

        const orientBtn = ev.target.closest('[data-rd-orient]');
        if (orientBtn) {
          onAction({ type: 'protoPatch', patch: { barOrient: orientBtn.dataset.rdOrient } });
          return;
        }

        const togglePinTop = ev.target.closest('[data-rd-toggle-pin-top]');
        if (togglePinTop) {
          onAction({ type: 'protoPatch', patch: { pinOnTop: !proto.pinOnTop } });
          return;
        }

        const toggleRail = ev.target.closest('[data-rd-toggle-rail]');
        if (toggleRail) {
          onAction({ type: 'toggleRail' });
          return;
        }
        const navBtn = ev.target.closest('[data-rd-nav]');
        if (navBtn) {
          const [sec, sub] = navBtn.dataset.rdNav.split(':');
          onAction({ type: 'nav', section: sec, subtab: sub });
          return;
        }
        const grpBtn = ev.target.closest('[data-rd-group]');
        if (grpBtn) {
          const g = NAV_TREE.find((x) => x.id === grpBtn.dataset.rdGroup);
          if (g) onAction({ type: 'nav', section: g.id, subtab: g.tabs[0].id });
          return;
        }
        const themeBtn = ev.target.closest('[data-rd-set-theme]');
        if (themeBtn) {
          onAction({ type: 'theme', value: themeBtn.dataset.rdSetTheme });
          return;
        }
        const accentBtn = ev.target.closest('[data-rd-set-accent]');
        if (accentBtn) {
          onAction({ type: 'accent', value: accentBtn.dataset.rdSetAccent });
          return;
        }
        const dbFilterBtn = ev.target.closest('[data-rd-db-filter]');
        if (dbFilterBtn) {
          onAction({ type: 'dbFilter', value: dbFilterBtn.dataset.rdDbFilter });
          return;
        }
        const dbClearBtn = ev.target.closest('[data-rd-db-clear]');
        if (dbClearBtn) {
          onAction({ type: 'dbClear' });
          return;
        }
        const dbEntryBtn = ev.target.closest('[data-rd-db-entry]');
        if (dbEntryBtn) {
          onAction({ type: 'dbEntry', value: dbEntryBtn.dataset.rdDbEntry });
        }
      });

      win.querySelectorAll('[data-rd-stat-input]').forEach((inp) => {
        inp.addEventListener('change', () => {
          const parsed = Number(inp.value.trim());
          if (!Number.isNaN(parsed)) {
            onAction({ type: 'statSet', id: inp.dataset.rdStatInput, value: parsed });
          }
        });
      });

      win.querySelectorAll('[data-rd-eq]').forEach((inp) => {
        inp.addEventListener('change', () => {
          onAction({ type: 'eqSet', key: inp.dataset.rdEq, value: inp.value.trim() });
        });
      });

      const filterSearchInput = win.querySelector('.rd-filter-search-input');
      if (filterSearchInput) {
        filterSearchInput.addEventListener('input', () => {
          const raw = filterSearchInput.value;
          onAction({ type: 'filterQueryLive', value: raw });
          const lowQ = raw.trim().toLowerCase();
          const modOnly = Boolean(getProto({ proto }).filterModifiedOnly);
          win.querySelectorAll('.rd-filter-rule-list [data-rd-rule-tokens]').forEach((row) => {
            const tokens = (row.dataset.rdRuleTokens || '').toLowerCase();
            const isMod = row.dataset.rdRuleMod === '1';
            const visible = (!modOnly || isMod) && (!lowQ || tokens.includes(lowQ));
            row.classList.toggle('is-filtered-out', !visible);
          });
        });
      }

      const pobInput = win.querySelector('[data-rd-pob-input]');
      if (pobInput) {
        pobInput.addEventListener('input', () => {
          curProto.pobCodeDraft = pobInput.value;
        });
      }

      const shareInput = win.querySelector('[data-rd-share-input]');
      if (shareInput) {
        shareInput.addEventListener('input', () => {
          curProto.shareImportDraft = shareInput.value;
        });
      }

      const marketInput = win.querySelector('.rd-market-shorthand-input');
      if (marketInput) {
        marketInput.addEventListener('input', () => {
          onAction({ type: 'marketQueryLive', value: marketInput.value });
          const tokens = parseMarketShorthand(marketInput.value);
          let tokenStrip = win.querySelector('[data-el="Market Search › Parsed Shorthand Tokens"]');
          if (!tokens.length) {
            if (tokenStrip) tokenStrip.remove();
            return;
          }
          if (!tokenStrip) {
            tokenStrip = document.createElement('div');
            tokenStrip.className = 'rd-cat-strip';
            tokenStrip.dataset.el = 'Market Search › Parsed Shorthand Tokens';
            marketInput.closest('.rd-field')?.insertAdjacentElement('afterend', tokenStrip);
          }
          tokenStrip.innerHTML = tokens
            .map((t) => `<span class="rd-chip rd-chip--${t.tone}">${escapeHtml(t.label)}</span>`)
            .join('');
        });
      }

      const dbInput = win.querySelector('.rd-db-search-input');
      if (dbInput) {
        dbInput.addEventListener('input', () => {
          const raw = dbInput.value;
          onAction({ type: 'dbQuery', value: raw });
          const curProto = getProto({ proto });
          const { entries: list, matchingAnoints } = searchDbCatalog(
            raw,
            dbFilter || 'all',
            curProto.dbTradeable,
            curProto.dbSort,
          );
          const active = list.find((e) => e.id === activeDbEntry) || list[0] || null;
          const countEl = win.querySelector('.rd-db-count');
          const listEl = win.querySelector('.rd-db-match-list');
          const inspEl = win.querySelector('[data-el="Database Search › Rich Detail Inspector"]');
          if (countEl) countEl.textContent = `${list.length} ${list.length === 1 ? 'entry' : 'entries'}`;
          if (listEl) {
            const anointHtml = matchingAnoints.length
              ? `
                <div class="rd-band rd-band--warn" data-el="Database Search › Matching 3-Emotion Anoints">
                  <span class="rd-band__title rd-txt-warn">3-Emotion Amulet Anoint${matchingAnoints.length > 1 ? 's' : ''}</span>
                  ${matchingAnoints
                    .slice(0, 2)
                    .map(
                      (ar) => `
                        <div class="rd-band__line">
                          <strong>${linkExactOrText(ar.notable)}</strong>: ${ar.emotions.map((em) => linkExactOrText(em)).join(' + ')}
                        </div>
                      `,
                    )
                    .join('')}
                </div>
              `
              : '';
            const rowsHtml = list.length
              ? list.map((e) => renderDbMatchRow(e, Boolean(active && e.id === active.id), curProto)).join('')
              : `
                <div class="rd-empty-box">
                  <h4 class="rd-empty-box__title">No matches for “${escapeHtml(raw)}”</h4>
                  <p class="rd-empty-box__copy">Try an acronym (ci, mom, hoa) or clear active category and Tradeable filters.</p>
                  <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-db-clear>Clear filters</button>
                </div>
              `;
            listEl.innerHTML = anointHtml + rowsHtml;
          }
          if (inspEl) {
            inspEl.innerHTML = active
              ? renderDbInspector(active, curProto)
              : `
                <div class="rd-empty-box">
                  <h4 class="rd-empty-box__title">Select an entry to inspect</h4>
                  <p class="rd-empty-box__copy">Pick any unique, gem, mechanic, socketable, crafting recipe, passive, quest, boss, or base to view PoE2 1.0 details.</p>
                </div>
              `;
          }
        });
      }
    }

    return win;
  }

  window.ExaltedRedesign = {
    VERSION: WORKBENCH_VERSION,
    NAV_TREE,
    ACCENTS,
    DEFAULT_PROTO,
    DB_CATALOG,
    COLUMNS: REDESIGN_COLUMNS,
    SPECIMENS: REDESIGN_SPECIMENS,
    getSmartDbPrice,
    getSmartItemPrice,
    createSpecimenState,
    renderWindow: renderRedesignWindow,
  };
})();
