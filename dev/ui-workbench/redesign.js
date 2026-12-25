(() => {
  'use strict';

  /* =========================================================================
   * Exalted-UI Redesign Mock-up Engine (Workbench-Only)
   * Standard: ui-anti-slop v1.2.0 (Operate Mode — Wraeclast Appraisal Bench)
   *   - Flush single-canvas shell, zero breadcrumbs, pinned bar hidden by default
   *   - Zero card-in-card nesting (24px group space + 1 surface step max)
   *   - Zero uppercase eyebrows, zero raw Unicode glyph chrome, zero middle-dot chains
   *   - Genuine live interactivity: Price Check stat filters & steppers, Trade2
   *     popovers, Database real no-match empty state, Dungeons drop logger & Undo,
   *     silent in-place Copied/Saved feedback, live Settings switches & Consent modal
   * ========================================================================= */

  const ICONS = {
    scale:
      '<path d="m16 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="m2 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="M7 21h10"/><path d="M12 3v18"/><path d="M3 7h2c2 0 5-1 7-2 2 1 5 2 7 2h2"/>',
    database:
      '<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5V19A9 3 0 0 0 21 19V5"/><path d="M3 12A9 3 0 0 0 21 12"/>',
    swords:
      '<polyline points="14.5 17.5 3 6 3 3 6 3 17.5 14.5"/><line x1="13" y1="19" x2="19" y2="13"/><line x1="16" y1="16" x2="20" y2="20"/><line x1="19" y1="21" x2="21" y2="19"/><polyline points="14.5 6.5 18 3 21 3 21 6 17.5 9.5"/><line x1="5" y1="14" x2="9" y2="18"/><line x1="7" y1="17" x2="4" y2="20"/><line x1="3" y1="19" x2="5" y2="21"/>',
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

    chevRight: '<path d="m9 18 6-6-6-6"/>',
    chevLeft: '<path d="m15 18-6-6 6-6"/>',
    chevDown: '<path d="m6 9 6 6 6-6"/>',
    arrowRight: '<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>',
    arrowUp: '<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>',
    check: '<path d="M20 6 9 17l-5-5"/>',
    plus: '<path d="M12 5v14"/><path d="M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    alertTriangle: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
    rotateCcw: '<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/>',
    winMin: '<path d="M5 12h14"/>',
    winMax: '<rect x="5" y="5" width="14" height="14" rx="1.5"/>',
    winClose: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
  };

  function svg(name, cls = 'rd-svg') {
    return `<svg class="${cls}" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name] || ''}</svg>`;
  }

  function escapeAttr(s) {
    return String(s || '').replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');
  }

  function escapeHtml(s) {
    return String(s || '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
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
    { id: 'both', label: 'Instant Buyout & In Person', short: 'Buyout + In Person', desc: 'Merchant tabs plus live whispers' },
    { id: 'buyout', label: 'Instant Buyout only', short: 'Instant Buyout', desc: 'Direct hideout purchase without waiting' },
    { id: 'league', label: 'In Person (Online in League)', short: 'Online in League', desc: 'Active sellers currently in league' },
    { id: 'online', label: 'In Person (Online)', short: 'In Person Online', desc: 'Any online seller across realms' },
    { id: 'any', label: 'Any (include offline)', short: 'Any listing', desc: 'Historical and offline listings' },
  ];

  const MARKET_RESULTS_DATA = [
    {
      id: 'pyre_buckle',
      name: 'Pyre Buckle',
      base: 'Linen Belt',
      price: '85 ex',
      score: 144,
      seller: 'EmberKeep',
      age: '5d',
      ilvl: 76,
      reqLv: 62,
      quality: 'Q+20%',
      buyout: 'Instant buyout',
      mods: [
        ['Charm Slots: 2', 'Implicit'],
        ['+108 to maximum Life', 'P1'],
        ['+52 to Strength', 'S1'],
        ['+46% to Fire Resistance', 'S1'],
        ['+31% to Cold Resistance', 'S2'],
      ],
      gains: '+90 Eff. Life, +26% Fire Res, +1 Charm Slot',
      losses: 'No stat losses',
    },
    {
      id: 'wraeclast_coil',
      name: 'Wraeclast Coil',
      base: 'Linen Belt',
      price: '92 ex',
      score: 136,
      seller: 'WraeclastShop',
      age: '3d',
      ilvl: 78,
      reqLv: 64,
      quality: 'Q+16%',
      buyout: 'Instant buyout',
      mods: [
        ['Charm Slots: 2', 'Implicit'],
        ['+101 to maximum Life', 'P1'],
        ['+48 to Strength', 'S1'],
        ['+42% to Fire Resistance', 'S2'],
        ['+24% to Chaos Resistance', 'S2'],
      ],
      gains: '+82 Eff. Life, +24% Chaos Res, +1 Charm Slot',
      losses: '-6% Cold Res',
    },
    {
      id: 'titan_clasp',
      name: 'Titan Clasp',
      base: 'Linen Belt',
      price: '75 ex',
      score: 126,
      seller: 'CraftMaster',
      age: '1d',
      ilvl: 74,
      reqLv: 60,
      quality: 'Q+0%',
      buyout: 'In person',
      mods: [
        ['Charm Slots: 1', 'Implicit'],
        ['+96 to maximum Life', 'P2'],
        ['+54 to Strength', 'S1'],
        ['+38% to Fire Resistance', 'S2'],
        ['+112 to Armour', 'P3'],
      ],
      gains: '+68 Eff. Life, +18% Fire Res',
      losses: '1 fewer Charm Slot',
    },
  ];

  const DB_FILTERS = [
    { id: 'all', label: 'All' },
    { id: 'unique', label: 'Uniques' },
    { id: 'gem', label: 'Gems & Skills' },
    { id: 'quest', label: 'Quests' },
    { id: 'boss', label: 'Bosses' },
    { id: 'reward', label: 'Rewards' },
  ];

  const DB_CATALOG = [
    {
      id: 'coming_calamity',
      kind: 'item',
      filterKey: 'unique',
      tag: 'World drop',
      tagTone: 'good',
      tone: 'orange',
      txtTone: 'unique',
      name: 'The Coming Calamity',
      reason: 'Grants Level (14-20) Herald of Ash',
      specsInline: ['Body Armour', 'Heroic Armour', 'Req Lv 52', 'Drop Lv 52+'],
      art: '/renders/icons/wiki_coming_calamity.png',
      defences: 'Armour 257, Evasion 234, Movement -4%',
      buyable: true,
      grants: [
        'Level (14–20) Herald of Ash',
        'Level (14–20) Herald of Ice',
        'Level (14–20) Herald of Thunder',
      ],
      mods: [
        '+(30-40)% to all Elemental Resistances',
        'Herald Skills deal (50-100)% increased Damage',
      ],
      whereTitle: 'Where to find — World drop',
      whereTone: 'good',
      whereLines: [
        'Drops globally from monsters, chests, and bosses in Area Level 52+.',
        'Can also be chanced on a Heroic Armour base.',
      ],
    },
    {
      id: 'hammer_gods',
      kind: 'gem',
      filterKey: 'gem',
      tag: 'Gemcutting',
      tagTone: 'accent',
      tone: 'good',
      txtTone: 'good',
      name: 'Hammer of the Gods',
      reason: 'Uncut Skill Gem Lv 13+',
      specsInline: ['Skill Gem', 'Strength', 'Req Lv 52'],
      art: '/renders/icons/wiki_hotg.png',
      buyable: true,
      specs: [
        ['Cut gem', 'Uncut Skill Gem — Level 13+'],
        ['Level', 'Min Gem Lv 13, Char Lv 52+, Max Lv 20'],
        ['Mechanics', 'Cast 1.0s, Strength, 24s cooldown'],
        ['Requires', 'One Hand Mace or Two Hand Mace'],
        ['Tags', 'Attack, AoE, Melee, Slam, Payoff'],
      ],
      desc: 'Manifest a massive hammer that slams the ground after a short delay, dealing immense weapon damage.',
      mods: [
        'Attack Damage: 580% of base',
        'Requires Maximum Glory built via Heavy Stuns',
      ],
      whereTitle: 'Where to find — Gemcutting',
      whereTone: 'accent',
      whereLines: [
        'Cut from an Uncut Skill Gem Level 13+ (requires Character Level 52, scales to Gem Lv 20).',
      ],
    },
    {
      id: 'decompose',
      kind: 'gem',
      filterKey: 'gem',
      tag: 'Granted',
      tagTone: 'warn',
      tone: 'violet',
      txtTone: 'violet',
      name: 'Decompose',
      reason: 'Unique Boots: Corpsewade',
      specsInline: ['Granted Skill', 'Chaos', 'Triggered on step'],
      art: '/renders/icons/wiki_decompose.png',
      buyable: true,
      specs: [
        ['Source', 'Granted by Corpsewade (Unique Boots)'],
        ['Mechanics', 'Triggers automatically while walking'],
        ['Damage', 'Chaos Poison cloud scaling with Corpse Life'],
        ['Tags', 'Spell, Chaos, AoE, Poison, Corpse'],
      ],
      desc: 'Detonates nearby corpses underfoot into lingering toxic gas clouds that poison enemies.',
      mods: [
        'Deals Chaos Damage equal to 10% of Corpse Maximum Life',
        'Clouds explode if ignited by Fire skills',
      ],
      whereTitle: 'Where to find — Granted by item',
      whereTone: 'warn',
      whereLines: [
        'Cannot be cut from an Uncut Gem. Equip Corpsewade Unique Boots to unlock Decompose.',
      ],
    },
    {
      id: 'ominous_altars',
      kind: 'quest',
      filterKey: 'quest',
      tag: 'Quest',
      tagTone: 'accent',
      tone: 'accent',
      txtTone: 'accent',
      name: 'Ominous Altars',
      reason: 'Act 1 Freythorn — +30 Permanent Spirit',
      specsInline: ['Act 1', 'Optional Quest', 'Freythorn'],
      icon: 'scrollText',
      buyable: false,
      specs: [
        ['Quest giver', 'Finn (Clearfell Encampment)'],
        ['Location', 'Freythorn via Hunting Grounds'],
        ['Quest item', 'Gembloom Skull'],
      ],
      rewardTitle: 'Permanent reward — +30 Maximum Spirit',
      rewardLines: [
        'Consume the Gembloom Skull from your inventory for permanent +30 Maximum Spirit.',
      ],
      steps: [
        'Enter Freythorn from the Hunting Grounds and speak with Finn',
        'Activate and clear all three Ritual Altars across the forest',
        'Defeat The King in the Mists at the final altar to loot Gembloom Skull',
        'Consume Gembloom Skull from inventory for permanent +30 Spirit',
      ],
    },
    {
      id: 'king_mists',
      kind: 'boss',
      filterKey: 'boss',
      tag: 'Boss',
      tagTone: 'bad',
      tone: 'bad',
      txtTone: 'bad',
      name: 'The King in the Mists',
      reason: 'Ritual Pinnacle — drops Ingenuity',
      specsInline: ['Crux of Nothingness', 'Ritual Pinnacle'],
      icon: 'skull',
      buyable: false,
      specs: [
        ['Arena', 'Crux of Nothingness (Ritual Pinnacle)'],
        ['Access key', 'An Audience with the King'],
        ['Damage', 'Physical, Cold, Chaos'],
        ['Mechanic', 'Follow Wisp maze; stop moving on purple debuff'],
      ],
      drops: [
        { id: 'ingenuity', label: 'Ingenuity (Utility Belt)', price: '12.5 div' },
        { id: 'coming_calamity', label: 'From Nothing (Diamond Jewel)', price: '6.8 div' },
      ],
      whereTitle: 'Campaign encounter — Act 1',
      whereTone: 'good',
      whereLines: [
        'Also encountered in Freythorn during Ominous Altars (+30 Permanent Spirit).',
      ],
    },
    {
      id: 'ingenuity',
      kind: 'item',
      filterKey: 'unique',
      tag: 'Boss drop',
      tagTone: 'orange',
      tone: 'orange',
      txtTone: 'unique',
      name: 'Ingenuity',
      reason: 'Utility Belt — King in the Mists (12.5 div)',
      specsInline: ['Belt', 'Utility Belt', '2 Charm Slots', 'Req Lv 64'],
      art: '/renders/icons/wiki_ingenuity.png',
      defences: '2 Charm Slots, Market approx. 12.5 div',
      buyable: true,
      grants: [
        '(20-30)% increased bonuses gained from Left Equipped Ring',
        '(20-30)% increased bonuses gained from Right Equipped Ring',
      ],
      mods: [
        '20% of Flask Recovery applied Instantly',
        '(-20 to +20)% increased Charm Charges gained',
      ],
      whereTitle: 'Where to find — Ritual Pinnacle boss',
      whereTone: 'good',
      whereLines: [
        'Exclusive drop from The King in the Mists in Crux of Nothingness.',
      ],
    },
    {
      id: 'venom_reward',
      kind: 'reward',
      filterKey: 'reward',
      tag: 'Reward',
      tagTone: 'warn',
      tone: 'warn',
      txtTone: 'warn',
      name: 'Venom Crypts Draught',
      reason: 'Act 3 permanent choice — +5% Life, Stun, or Mana',
      specsInline: ['Act 3', 'Venom Crypts', 'NPC: Servi'],
      icon: 'award',
      buyable: false,
      specs: [
        ['Turn-in NPC', 'Servi (Ziggurat Encampment)'],
        ['Zone', 'Venom Crypts via Jungle Ruins'],
        ['Quest item', 'Corpse-Snake Venom'],
      ],
      rewardTitle: 'Permanent campaign choice (irreversible)',
      rewardLines: [
        'Select one permanent bonus: +5% Maximum Life, +25% Stun Threshold, or +25% Mana Regeneration.',
      ],
      steps: [
        'Enter Venom Crypts inside Jungle Ruins in Act 3',
        'Loot the Corpse-Snake Venom phial from the crypt chamber',
        'Return to Servi in the Ziggurat Encampment and select your permanent draught',
      ],
    },
  ];

  const DEFAULT_PROTO = {
    pricePreset: 'smart',
    tradeMode: 'both',
    sortMode: 'Best Value',
    stats: [
      { id: 'life', label: 'Maximum Life: +94', min: 75, step: 5, on: true },
      { id: 'fire', label: 'Fire Resistance: +38%', min: 30, step: 2, on: true },
      { id: 'str', label: 'Strength: +42', min: 33, step: 3, on: false },
      { id: 'charms', label: 'Has 2 Charm Slots', min: 2, step: 1, on: false },
    ],
    marketResultId: 'pyre_buckle',
    runPaused: false,
    runDiscarded: false,
    runDrops: [
      { kind: 'Currency', tone: 'warn', name: 'Exalted Orb', qty: 4, each: 1.0 },
      { kind: 'Currency', tone: 'warn', name: 'Chaos Orb', qty: 3, each: 2.0 },
      { kind: 'Currency', tone: 'warn', name: 'Orb of Annulment', qty: 1, each: 8.0 },
    ],
    rankingsSort: 'value',
    noteSize: 'md',
    stashWheel: true,
    pinTopBar: false,
    barOrient: 'horizontal',
    showTaskbar: false,
    liveOverlay: null,
  };

  function getProto(ctx) {
    return Object.assign({}, DEFAULT_PROTO, ctx.proto || {});
  }

  const REDESIGN_COLUMNS = [
    {
      id: 'rd-proto',
      num: 'R0',
      short: 'Interactive Prototype',
      title: 'Live Interactive Prototype (v1.2.0)',
      description: 'Flush obsidian/alabaster shell with live Price Check stat filters & popovers, real Database empty state, Dungeons drop logger with Undo, and silent in-place feedback',
    },
    {
      id: 'rd-market',
      num: 'R1',
      short: 'Market',
      title: 'Market (Price Check & Live Search)',
      description: 'Unboxed Appraisal Masthead, direct-labeled 7-day price curve, horizontal-only Trade2 listings, open Stat Filters, Search form, Results inspector, History & Catalog',
    },
    {
      id: 'rd-database',
      num: 'R2',
      short: 'Database',
      title: 'Database (Automatic Search & Inspect)',
      description: 'Open canvas match column beside a single elevated inspector sheet (zero card-in-card), real PoE2 artwork, borderless semantic callouts, and conditional Shop Market',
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
      title: 'Popovers, Security Gate & Data States',
      description: 'Grounded solid Trade Status & Smart Sort popovers (Apply filter), high-contrast PoE2 Privacy Consent modal, and v1.2.0 Loading Skeleton / Empty / Error states',
    },
  ];

  const REDESIGN_SPECIMENS = [
    {
      id: 'rd_interactive_live',
      column: 'rd-proto',
      name: 'Interactive Exalted-UI Window',
      filePath: 'Operate Mode / v1.2.0 Craft / Live Prototype',
      description: 'Try everything live: toggle Price Check stat filters & steppers, click Trade Status or Smart Sort popovers, search Database (type gibberish to test the typed Empty State), log drops or Discard + Undo in Dungeons, and switch themes/accents.',
      tag: 'Interactive',
      tagTone: 'good',
      scope: 'tabs',
      interactive: true,
      section: 'market',
      subtab: 'price',
    },
    {
      id: 'rd_market_price',
      column: 'rd-market',
      name: 'Market › Price Check (1-Column Appraisal)',
      filePath: 'Market / Price Check',
      description: 'Open Appraisal Masthead (20px standout title, zero gradient box), focal 24px estimate + direct-labeled 7-day trend, inset-divider Trade2 table, and open Stat Filters separated by 24px space.',
      tag: 'Ctrl + D',
      tagTone: 'info',
      scope: 'tabs',
      section: 'market',
      subtab: 'price',
    },
    {
      id: 'rd_market_price_rail',
      column: 'rd-market',
      name: 'Market › Price Check (Collapsed Icon Rail)',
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
      name: 'Market › Search Home',
      filePath: 'Market / Search',
      description: 'Single-column search form with visible label, >= 3:1 input border, open 4-column selector strip, and Advanced Filters.',
      tag: 'Ctrl + S',
      tagTone: 'info',
      scope: 'tabs',
      section: 'market',
      subtab: 'search',
    },
    {
      id: 'rd_market_results',
      column: 'rd-market',
      name: 'Market › Results & Equipped Comparison',
      filePath: 'Market / Results',
      description: 'Open match list (42%) beside single elevated listing inspector (58%), tier-annotated PoE2 mods, Equipped Gains/Tradeoffs bands, and Travel/Whisper actions.',
      tag: 'Smart Sort',
      tagTone: 'good',
      scope: 'tabs',
      section: 'market',
      subtab: 'results',
    },
    {
      id: 'rd_market_history',
      column: 'rd-market',
      name: 'Market › History & Saved Searches',
      filePath: 'Market / History',
      description: 'Full 1-column Saved Searches and Recent Searches separated by 24px whitespace with zero nested boxes.',
      tag: 'History',
      tagTone: 'neutral',
      scope: 'tabs',
      section: 'market',
      subtab: 'history',
    },
    {
      id: 'rd_market_catalog',
      column: 'rd-market',
      name: 'Market › Economy Catalog',
      filePath: 'Market / Catalog',
      description: 'Horizontal-only economy table with right-aligned tabular currency values and contextual 7d deltas.',
      tag: 'Economy',
      tagTone: 'neutral',
      scope: 'tabs',
      section: 'market',
      subtab: 'catalog',
    },
    {
      id: 'rd_db_search_item',
      column: 'rd-database',
      name: 'Database › Search (Unique Item — Buyable)',
      filePath: 'Database / Search / Unique',
      description: 'Open canvas match list with inset dividers beside rich single-sheet inspector, authentic PoE2 artwork, Grants Skill & Where to Find tonal bands, and Shop Market CTA.',
      tag: 'Buyable',
      tagTone: 'good',
      scope: 'tabs',
      section: 'database',
      subtab: 'search',
      dbEntry: 'coming_calamity',
      dbQuery: 'herald',
    },
    {
      id: 'rd_db_search_gem',
      column: 'rd-database',
      name: 'Database › Search (Skill Gem — Buyable)',
      filePath: 'Database / Search / Skill Gem',
      description: 'Gemcutting specification table, real gem art, Stats & Effects, Where to Find band, and Shop Market CTA.',
      tag: 'Skill Gem',
      tagTone: 'good',
      scope: 'tabs',
      section: 'database',
      subtab: 'search',
      dbEntry: 'hammer_gods',
      dbQuery: 'herald',
    },
    {
      id: 'rd_db_search_quest',
      column: 'rd-database',
      name: 'Database › Search (Quest — Walkthrough)',
      filePath: 'Database / Search / Quest',
      description: 'Quest inspector showing NPC giver, permanent +30 Spirit reward band, and numbered walkthrough steps (no Shop Market button).',
      tag: 'Quest',
      tagTone: 'info',
      scope: 'tabs',
      section: 'database',
      subtab: 'search',
      dbEntry: 'ominous_altars',
    },
    {
      id: 'rd_db_search_boss',
      column: 'rd-database',
      name: 'Database › Search (Boss — Drops & Mechanics)',
      filePath: 'Database / Search / Boss',
      description: 'Crimson boss inspector with arena, access key, mechanics, and clickable signature drops.',
      tag: 'Boss',
      tagTone: 'warn',
      scope: 'tabs',
      section: 'database',
      subtab: 'search',
      dbEntry: 'king_mists',
    },
    {
      id: 'rd_db_inspect',
      column: 'rd-database',
      name: 'Database › Inspect & Hardcore Waystone Checker',
      filePath: 'Database / Inspect',
      description: 'High-contrast Hardcore Waystone masthead with Deadly / Caution / Good breakdown and safe-map regex copy.',
      tag: 'HC Waystone',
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
      name: 'Dungeons › Live Run Monitor (1-Column)',
      filePath: 'Dungeons / Live Run',
      description: 'Open Active Map Masthead with 26px focal timer stacked cleanly above Session Loot open KPI strip, 1-row quick drops, and loot log.',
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
      id: 'rd_settings_general',
      column: 'rd-settings',
      name: 'Settings › General',
      filePath: 'Settings / General',
      description: '24px section gaps, clean 1-column setting rows, accessible toggle switch, open 2-col keyboard shortcuts table, and Exit control.',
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
      description: 'Dark/Light appearance tiles (zero legacy style clutter), 7 accents, Floating Top Bar off by default, and About & Updates.',
      tag: 'Customisations',
      tagTone: 'good',
      scope: 'tabs',
      section: 'settings',
      subtab: 'customisations',
    },
    {
      id: 'rd_popovers',
      column: 'rd-overlays',
      name: 'Market › Trade Status & Smart Sort Popovers',
      filePath: 'Solid Floating Popovers / Apply filter',
      description: 'Grounded opaque popovers using single-strategy depth shadow, header/footer tonal steps, radio options, weight steppers, and Apply filter CTA.',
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
      name: 'Data States › Skeleton, Empty & 3-Part Error',
      filePath: 'v1.2.0 State Contract (AS-W02)',
      description: 'Layout-matched loading skeleton, typed No-Match empty state with Clear filters CTA, and persistent 3-part Trade2 rate-limit recovery error.',
      tag: '4-State Contract',
      tagTone: 'accent',
      scope: 'states',
      section: 'database',
      subtab: 'states',
    },
  ];

  function renderDbMatchThumb(e) {
    if (e.art) {
      return `<span class="rd-match-thumb rd-match-thumb--${e.tone}"><img src="${e.art}" alt="" width="28" height="28" /></span>`;
    }
    return `<span class="rd-match-thumb rd-match-thumb--${e.tone} rd-txt-${e.txtTone}">${svg(e.icon || 'shield', 'rd-svg')}</span>`;
  }

  function renderDbInspector(e) {
    const header = `
      <div class="rd-detail-head">
        <div class="rd-row">
          <h4 class="rd-detail-title rd-txt-${e.txtTone}">${e.name}</h4>
          <span class="rd-chip rd-chip--${e.tagTone}">${e.tag}</span>
        </div>
        <div class="rd-spec-strip">
          ${e.specsInline.map((s) => `<span>${s}</span>`).join('')}
        </div>
      </div>
    `;

    if (e.kind === 'item') {
      return `
        ${header}
        <div class="rd-scroll-pane">
          <div class="rd-art-detail">
            <div class="rd-art-frame rd-art-frame--${e.tone}" data-el="Database Inspector › Large Artwork">
              <img src="${e.art}" alt="${escapeAttr(e.name)}" width="64" height="80" />
            </div>
            <div class="rd-col">
              <div class="rd-detail-sub rd-txt-strong">${e.defences}</div>
              <div class="rd-band rd-band--warn" data-el="Database Inspector › Grants Skill Box">
                <span class="rd-band__title rd-txt-warn">Grants skill</span>
                ${e.grants.map((g) => `<div class="rd-band__line">${g}</div>`).join('')}
              </div>
            </div>
          </div>
          <div class="rd-col">
            <span class="rd-caption">Stats and effects</span>
            <ul class="rd-mod-list">
              ${e.mods.map((m) => `<li class="rd-mod-line"><span>${m}</span></li>`).join('')}
            </ul>
          </div>
          <div class="rd-band rd-band--${e.whereTone}" data-el="Database Inspector › Where to Find">
            <span class="rd-band__title rd-txt-${e.whereTone}">${e.whereTitle}</span>
            ${e.whereLines.map((l) => `<div class="rd-band__line">${l}</div>`).join('')}
          </div>
        </div>
        <div class="rd-row rd-row--push" data-el="Database Inspector › Action Bar">
          <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-nav="market:results">
            <span>Shop Market</span>
            ${svg('arrowRight', 'rd-svg rd-svg--xs')}
          </button>
          <div class="rd-row rd-row--tight">
            <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">Wiki</button>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">PoE2DB</button>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">Stash</button>
          </div>
        </div>
      `;
    }

    if (e.kind === 'gem') {
      return `
        ${header}
        <div class="rd-scroll-pane">
          <div class="rd-art-detail">
            <div class="rd-art-frame rd-art-frame--${e.tone}" data-el="Database Inspector › Gem Artwork">
              <img src="${e.art}" alt="${escapeAttr(e.name)}" width="64" height="64" />
            </div>
            <div class="rd-spec-table">
              ${e.specs.map(([k, v]) => `
                <div class="rd-spec-row">
                  <span class="rd-spec-k">${k}</span>
                  <span class="rd-spec-v">${v}</span>
                </div>
              `).join('')}
            </div>
          </div>
          <p class="rd-subtext">${e.desc}</p>
          <div class="rd-col">
            <span class="rd-caption">Stats and effects</span>
            <ul class="rd-mod-list">
              ${e.mods.map((m) => `<li class="rd-mod-line"><span>${m}</span></li>`).join('')}
            </ul>
          </div>
          <div class="rd-band rd-band--${e.whereTone}">
            <span class="rd-band__title rd-txt-${e.whereTone === 'accent' ? 'accent' : e.whereTone}">${e.whereTitle}</span>
            ${e.whereLines.map((l) => `<div class="rd-band__line">${l}</div>`).join('')}
          </div>
        </div>
        <div class="rd-row rd-row--push" data-el="Database Inspector › Action Bar">
          <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-nav="market:search">
            <span>Shop Market</span>
            ${svg('arrowRight', 'rd-svg rd-svg--xs')}
          </button>
          <div class="rd-row rd-row--tight">
            <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">PoE2 Wiki</button>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">PoE2DB</button>
          </div>
        </div>
      `;
    }

    if (e.kind === 'quest' || e.kind === 'reward') {
      return `
        ${header}
        <div class="rd-scroll-pane">
          <div class="rd-spec-table">
            ${e.specs.map(([k, v]) => `
              <div class="rd-spec-row">
                <span class="rd-spec-k">${k}</span>
                <span class="rd-spec-v">${v}</span>
              </div>
            `).join('')}
          </div>
          <div class="rd-band rd-band--good">
            <span class="rd-band__title rd-txt-good">${e.rewardTitle}</span>
            ${e.rewardLines.map((l) => `<div class="rd-band__line">${l}</div>`).join('')}
          </div>
          <div class="rd-col">
            <span class="rd-caption">Walkthrough steps</span>
            <ol class="rd-step-list">
              ${e.steps.map((st, idx) => `<li class="rd-step-item"><span class="rd-step-num">${idx + 1}.</span><span>${st}</span></li>`).join('')}
            </ol>
          </div>
        </div>
        <div class="rd-row rd-row--push" data-el="Database Inspector › Action Bar">
          <button type="button" class="rd-btn rd-btn--sm" data-rd-copy-btn="Pinned">${e.kind === 'quest' ? 'Pin Quest HUD' : 'Pin Rewards HUD'}</button>
          <div class="rd-row rd-row--tight">
            <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">PoE2 Wiki</button>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">PoE2DB</button>
          </div>
        </div>
      `;
    }

    return `
      ${header}
      <div class="rd-scroll-pane">
        <div class="rd-spec-table">
          ${e.specs.map(([k, v]) => `
            <div class="rd-spec-row">
              <span class="rd-spec-k">${k}</span>
              <span class="rd-spec-v">${v}</span>
            </div>
          `).join('')}
        </div>
        <div class="rd-col">
          <span class="rd-caption">Signature drops (click to inspect and shop)</span>
          <div class="rd-list-rows">
            ${e.drops.map((d) => `
              <button type="button" class="rd-listing-row" data-rd-db-entry="${d.id}">
                <span class="rd-seller-col rd-txt-unique rd-txt-strong">${d.label}</span>
                <span class="rd-price-col rd-price-col--end">${d.price}</span>
              </button>
            `).join('')}
          </div>
        </div>
        <div class="rd-band rd-band--${e.whereTone}">
          <span class="rd-band__title rd-txt-good">${e.whereTitle}</span>
          ${e.whereLines.map((l) => `<div class="rd-band__line">${l}</div>`).join('')}
        </div>
      </div>
      <div class="rd-row rd-row--push" data-el="Database Inspector › Action Bar">
        <div class="rd-row rd-row--tight">
          <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">PoE2 Wiki</button>
          <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">PoE2DB</button>
        </div>
      </div>
    `;
  }

  function renderBodyContent(section, subtab, ctx) {
    const proto = getProto(ctx);

    /* ---------- MARKET › PRICE CHECK (Full 1-Column Appraisal — #26, #27, #28) ---------- */
    if (section === 'market' && subtab === 'price') {
      const enabledCount = proto.stats.filter((s) => s.on).length;
      const matchCount = Math.max(8, 64 - (enabledCount - 2) * 19);
      const estLow = 85 + (enabledCount - 2) * 14;
      const estHigh = estLow + 10;
      const tradeObj = TRADE_MODES.find((m) => m.id === proto.tradeMode) || TRADE_MODES[0];

      return `
        <header class="rd-masthead rd-masthead--rare" data-el="Price Check › Item Title Hero">
          <div class="rd-masthead__head">
            <span class="rd-masthead__art rd-masthead__art--rare">
              <img src="/renders/icons/b_linen_belt.png" alt="Linen Belt" width="40" height="40" />
            </span>
            <div class="rd-masthead__main">
              <div class="rd-masthead__top">
                <h2 class="rd-masthead__title rd-txt-rare">Bramble Bond</h2>
                <span class="rd-masthead__base">Linen Belt</span>
                <span class="rd-chip rd-chip--rare">RARE</span>
              </div>
              <div class="rd-spec-strip">
                <span>iLvl <strong>78</strong></span>
                <span>Q <strong>0%</strong></span>
                <span>Eff. Life <strong>178</strong></span>
                <span>EleRes <strong>38%</strong></span>
                <span><strong>3</strong> open affixes</span>
              </div>
            </div>
            <div class="rd-row rd-row--tight" data-el="Price Check › Quick Links">
              <button type="button" class="rd-btn rd-btn--xs rd-btn--good" data-rd-quick-log="Bramble Bond" data-rd-copy-btn="Logged">
                ${svg('plus', 'rd-svg rd-svg--xs')}
                <span>Log drop</span>
              </button>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">Wiki</button>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">PoE2DB</button>
            </div>
          </div>

          <div class="rd-masthead__constraints" data-el="Price Check › Item Constraints">
            <span class="rd-masthead__filters-lbl rd-txt-rare">Filters</span>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--good">iLvl 78+</button>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--bad">Corr: No</button>
            <button type="button" class="rd-btn rd-btn--xs">Currency: Any ▾</button>
            <button type="button" class="rd-btn rd-btn--xs">Q20%</button>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--accent">+ Add Slots</button>
          </div>
        </header>

        <section class="rd-sheet" data-el="Price Check › Full-Width Estimate & Seller Listings">
          <div class="rd-val-header">
            <div class="rd-val-primary">
              <div class="rd-row rd-row--start rd-row--nowrap">
                <span class="rd-caption">Estimate</span>
                <span class="rd-delta">+14.2% vs 7d</span>
              </div>
              <span class="rd-kpi-figure">${estLow}–${estHigh} ex</span>
            </div>
            <div class="rd-trend" data-el="Price Check › 7-Day Trend Graph">
              <span class="rd-trend__end">78 ex</span>
              <svg class="rd-trend__svg" viewBox="0 0 100 30" preserveAspectRatio="none" role="img" aria-label="7-day price trend rising from 78 ex to 92 ex">
                <title>7-day price rising from 78 ex to 92 ex (+14.2%)</title>
                <path d="M2,25 L22,22 L42,19 L62,14 L80,9 L98,5 L98,29 L2,29 Z" fill="var(--rd-good-soft)" />
                <polyline fill="none" stroke="var(--rd-good)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" points="2,25 22,22 42,19 62,14 80,9 98,5" />
                <circle cx="98" cy="5" r="2.6" fill="var(--rd-good)" />
              </svg>
              <span class="rd-trend__end rd-trend__end--now">92 ex</span>
            </div>
            <button type="button" class="rd-btn rd-btn--sm" data-rd-open-overlay="popovers" data-el="Price Check › Trade Status Selector">
              <span>${tradeObj.short}</span>
              ${svg('chevDown', 'rd-svg rd-svg--xs')}
            </button>
          </div>

          <div class="rd-list-rows rd-list-rows--inset-dot" data-el="Price Check › Full-Width Seller Listings">
            <div class="rd-listing-row">
              <span class="rd-leading-dot"><span class="rd-dot rd-dot--muted" title="Offline / Merchant tab"></span></span>
              <span class="rd-price-col">${estLow} ex</span>
              <span class="rd-seller-col rd-txt-strong">EmberKeep</span>
              <span class="rd-age-col">iLvl 76</span>
              <span class="rd-age-col">5d</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-copy-btn="Traveling">Travel</button>
            </div>
            <div class="rd-listing-row">
              <span class="rd-leading-dot"><span class="rd-dot rd-dot--good" title="Online"></span></span>
              <span class="rd-price-col">${estLow + 7} ex</span>
              <span class="rd-seller-col rd-txt-strong">WraeclastShop</span>
              <span class="rd-age-col">iLvl 78</span>
              <span class="rd-age-col">3d</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-copy-btn="Traveling">Travel</button>
            </div>
            <div class="rd-listing-row">
              <span class="rd-leading-dot"><span class="rd-dot rd-dot--good" title="Online"></span></span>
              <span class="rd-price-col">${estLow + 11} ex</span>
              <span class="rd-seller-col rd-txt-strong">CraftMaster</span>
              <span class="rd-age-col">iLvl 74</span>
              <span class="rd-age-col">1d</span>
              <button type="button" class="rd-btn rd-btn--xs" data-rd-copy-btn="Whisper sent">Whisper</button>
            </div>
            <div class="rd-listing-row">
              <span class="rd-leading-dot"><span class="rd-dot rd-dot--good" title="Online"></span></span>
              <span class="rd-price-col">${estLow + 13} ex</span>
              <span class="rd-seller-col rd-txt-strong">VaalMerchant</span>
              <span class="rd-age-col">iLvl 80</span>
              <span class="rd-age-col">18m</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-copy-btn="Traveling">Travel</button>
            </div>
          </div>

          <div class="rd-row">
            <span class="rd-age-col">Showing 4 of ${matchCount} live matches</span>
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">Load 10 more</button>
              <button type="button" class="rd-btn rd-btn--xs" data-rd-nav="market:results">
                <span>Shop Market</span>
                ${svg('arrowRight', 'rd-svg rd-svg--xs')}
              </button>
            </div>
          </div>
        </section>

        <section class="rd-section" data-el="Price Check › Structured Stat Filters">
          <div class="rd-row">
            <h3 class="rd-sec-title">Stat filters</h3>
            <div class="rd-row rd-row--tight">
              <div class="rd-tabs" role="tablist" aria-label="Filter preset">
                <button type="button" role="tab" aria-selected="${proto.pricePreset === 'smart'}" class="rd-tab-btn${proto.pricePreset === 'smart' ? ' is-on' : ''}" data-rd-preset="smart">Smart</button>
                <button type="button" role="tab" aria-selected="${proto.pricePreset === 'strict'}" class="rd-tab-btn${proto.pricePreset === 'strict' ? ' is-on' : ''}" data-rd-preset="strict">Strict</button>
                <button type="button" role="tab" aria-selected="${proto.pricePreset === 'base'}" class="rd-tab-btn${proto.pricePreset === 'base' ? ' is-on' : ''}" data-rd-preset="base">Base</button>
              </div>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost">
                ${svg('plus', 'rd-svg rd-svg--xs')}
                <span>Add stat</span>
              </button>
            </div>
          </div>

          <div class="rd-stat-list" data-el="Price Check › Stat Filter Rows">
            ${proto.stats.map((st) => `
              <div class="rd-stat-row${st.on ? ' is-on' : ''}">
                <button type="button" class="rd-stat-toggle" role="checkbox" aria-checked="${st.on}" data-rd-stat-toggle="${st.id}">
                  <span class="rd-chk">${st.on ? svg('check', 'rd-svg rd-svg--xs') : ''}</span>
                  <span class="rd-stat-txt">${st.label}</span>
                </button>
                <span class="rd-stepper">
                  <button type="button" class="rd-stepper__btn" data-rd-stat-step="${st.id}:-1" aria-label="Decrease minimum for ${escapeAttr(st.label)}">${svg('minus', 'rd-svg rd-svg--xs')}</button>
                  <input type="text" inputmode="numeric" class="rd-stepper__input" data-rd-stat-input="${st.id}" value="${st.min}" aria-label="Minimum value for ${escapeAttr(st.label)}" />
                  <button type="button" class="rd-stepper__btn" data-rd-stat-step="${st.id}:1" aria-label="Increase minimum for ${escapeAttr(st.label)}">${svg('plus', 'rd-svg rd-svg--xs')}</button>
                </span>
              </div>
            `).join('')}
          </div>

          <div class="rd-row rd-row--end">
            <button type="button" class="rd-btn rd-btn--primary" data-rd-nav="market:results">Search Trade2</button>
          </div>
        </section>
      `;
    }

    /* ---------- MARKET › SEARCH HOME ---------- */
    if (section === 'market' && subtab === 'search') {
      const tradeObj = TRADE_MODES.find((m) => m.id === proto.tradeMode) || TRADE_MODES[0];
      return `
        <header class="rd-col">
          <h2 class="rd-heading">Search Path of Exile 2 Market</h2>
          <p class="rd-subtext--muted">Query official Trade2 listings in-game with weighted stat ranking and live buyout availability.</p>
        </header>

        <section class="rd-sheet" data-el="Market Search › Hero Form">
          <div class="rd-field">
            <label class="rd-label" for="rdMarketQuery">Item name, base type, or unique</label>
            <input id="rdMarketQuery" type="text" class="rd-input" value="Ingenuity" placeholder="Example: Ingenuity or Linen Belt" data-el="Market Search › Query Input" />
          </div>

          <div class="rd-meta-grid" data-el="Market Search › Core Filter Bar">
            <div class="rd-meta-cell">
              <span class="rd-meta-cell__k">Category</span>
              <button type="button" class="rd-meta-select"><span>Belt</span>${svg('chevDown', 'rd-svg rd-svg--xs')}</button>
            </div>
            <div class="rd-meta-cell">
              <span class="rd-meta-cell__k">Rarity</span>
              <button type="button" class="rd-meta-select"><span>Any</span>${svg('chevDown', 'rd-svg rd-svg--xs')}</button>
            </div>
            <div class="rd-meta-cell">
              <span class="rd-meta-cell__k">Max price</span>
              <button type="button" class="rd-meta-select"><span>150 ex</span>${svg('chevDown', 'rd-svg rd-svg--xs')}</button>
            </div>
            <div class="rd-meta-cell">
              <span class="rd-meta-cell__k">Trade status</span>
              <button type="button" class="rd-meta-select rd-txt-accent" data-rd-open-overlay="popovers"><span>${tradeObj.short}</span>${svg('chevDown', 'rd-svg rd-svg--xs')}</button>
            </div>
          </div>

          <div class="rd-row" data-el="Market Search › Actions">
            <button type="button" class="rd-btn rd-btn--ghost">${svg('chevRight', 'rd-svg rd-svg--xs')}<span>Advanced filters (4,053+ stats)</span></button>
            <button type="button" class="rd-btn rd-btn--primary" data-rd-nav="market:results">Search Market</button>
          </div>
        </section>
      `;
    }

    /* ---------- MARKET › RESULTS (Open List 42% + Single Elevated Inspector 58%) ---------- */
    if (section === 'market' && subtab === 'results') {
      const sel = MARKET_RESULTS_DATA.find((x) => x.id === proto.marketResultId) || MARKET_RESULTS_DATA[0];
      const tradeObj = TRADE_MODES.find((m) => m.id === proto.tradeMode) || TRADE_MODES[0];

      return `
        <div class="rd-group rd-group--fill">
          <div class="rd-row" data-el="Market Results › Toolbar">
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-nav="market:search">${svg('chevLeft', 'rd-svg rd-svg--xs')}<span>Filters</span></button>
              <span class="rd-sec-meta">184 listings</span>
            </div>
            <div class="rd-row rd-row--tight">
              <button type="button" class="rd-btn rd-btn--xs" data-rd-open-overlay="popovers" data-el="Market Results › Trade Status Trigger">
                <span>${tradeObj.short}</span>
                ${svg('chevDown', 'rd-svg rd-svg--xs')}
              </button>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-open-overlay="popovers" data-el="Market Results › Smart Sort Trigger">
                <span>Sort: ${proto.sortMode}</span>
                ${svg('chevDown', 'rd-svg rd-svg--xs')}
              </button>
            </div>
          </div>

          <div class="rd-master-detail">
            <div class="rd-list-col" data-el="Market Results › Ranked Listings">
              <div class="rd-row">
                <span class="rd-caption">Ranked listings</span>
                <span class="rd-sec-meta">148ms</span>
              </div>
              <div class="rd-scroll-pane rd-scroll-pane--list">
                ${MARKET_RESULTS_DATA.map((item) => `
                  <button type="button" class="rd-match-row${item.id === sel.id ? ' is-selected' : ''}" data-rd-market-item="${item.id}" aria-pressed="${item.id === sel.id}">
                    <span class="rd-match-thumb rd-match-thumb--warn"><img src="/renders/icons/b_linen_belt.png" alt="" width="28" height="28" /></span>
                    <div class="rd-match-body">
                      <div class="rd-match-head">
                        <span class="rd-match-name rd-txt-rare">${item.name}</span>
                        <span class="rd-price-col rd-price-col--end">${item.price}</span>
                      </div>
                      <span class="rd-match-reason">Score ${item.score} — ${item.seller} (${item.age})</span>
                    </div>
                  </button>
                `).join('')}
              </div>
            </div>

            <div class="rd-inspector" data-el="Market Results › Listing Inspector">
              <div class="rd-detail-head">
                <div class="rd-row">
                  <h4 class="rd-detail-title rd-txt-rare">${sel.name}</h4>
                  <span class="rd-chip rd-chip--accent rd-chip--mono">Score ${sel.score}</span>
                </div>
                <div class="rd-spec-strip">
                  <span>${sel.base}</span>
                  <span>iLvl <strong>${sel.ilvl}</strong></span>
                  <span>Req Lv <strong>${sel.reqLv}</strong></span>
                  <span><strong>${sel.quality}</strong></span>
                </div>
              </div>
              <div class="rd-scroll-pane">
                <div class="rd-art-detail">
                  <div class="rd-art-frame"><img src="/renders/icons/b_linen_belt.png" alt="${escapeAttr(sel.base)}" width="64" height="64" /></div>
                  <ul class="rd-mod-list">
                    ${sel.mods.map(([txt, tier]) => `<li class="rd-mod-line"><span>${txt}</span><span class="rd-mod-tier">${tier}</span></li>`).join('')}
                  </ul>
                </div>
                <div class="rd-diff-grid" data-el="Market Results › Compare vs Equipped">
                  <div class="rd-band rd-band--good">
                    <span class="rd-band__title rd-txt-good">Gains vs equipped</span>
                    <div class="rd-band__line">${sel.gains}</div>
                  </div>
                  <div class="rd-band">
                    <span class="rd-band__title rd-txt-muted">Tradeoffs</span>
                    <div class="rd-band__line">${sel.losses}</div>
                  </div>
                </div>
              </div>
              <div class="rd-col rd-row--push" data-el="Market Results › Seller Actions">
                <div class="rd-row">
                  <span class="rd-detail-sub">${sel.seller} — ${sel.buyout}</span>
                  <span class="rd-price-col rd-price-col--end">${sel.price}</span>
                </div>
                <div class="rd-row rd-row--tight rd-row--start">
                  <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-copy-btn="Traveling">Travel to Hideout</button>
                  <button type="button" class="rd-btn rd-btn--sm" data-rd-copy-btn="Whisper sent">Whisper</button>
                </div>
              </div>
            </div>
          </div>
        </div>
      `;
    }

    /* ---------- MARKET › HISTORY (24px Group Gaps, Single Surface Step) ---------- */
    if (section === 'market' && subtab === 'history') {
      return `
        <section class="rd-section" data-el="Market History › Saved Searches">
          <h3 class="rd-sec-title">Saved searches</h3>
          <div class="rd-sheet rd-sheet--flush-list">
            <div class="rd-list-rows">
              <div class="rd-listing-row">
                <div class="rd-col rd-col--fill">
                  <div class="rd-seller-col rd-txt-strong">Belt — Strength + Fire Resistance (2×)</div>
                  <div class="rd-age-col">Instant Buyout, max 150 ex, sorted by Best Value</div>
                </div>
                <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-nav="market:results">Run search</button>
              </div>
              <div class="rd-listing-row">
                <div class="rd-col rd-col--fill">
                  <div class="rd-seller-col rd-txt-strong">Two-Hand Sword — ≥ 400 pDPS</div>
                  <div class="rd-age-col">Buyout + In Person, max 2 div, sorted by DPS</div>
                </div>
                <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-nav="market:results">Run search</button>
              </div>
            </div>
          </div>
        </section>

        <section class="rd-section" data-el="Market History › Recent Searches">
          <h3 class="rd-sec-title">Recent searches</h3>
          <div class="rd-sheet rd-sheet--flush-list">
            <div class="rd-list-rows">
              <div class="rd-listing-row">
                <span class="rd-seller-col rd-txt-unique rd-txt-strong">Ingenuity (Utility Belt)</span>
                <span class="rd-price-col rd-price-col--end">12.5 div</span>
                <span class="rd-age-col">Dec 24</span>
                <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-nav="market:results">Open</button>
              </div>
              <div class="rd-listing-row">
                <span class="rd-seller-col rd-txt-unique rd-txt-strong">The Coming Calamity (Heroic Armour)</span>
                <span class="rd-price-col rd-price-col--end">4.2 div</span>
                <span class="rd-age-col">Dec 24</span>
                <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-nav="market:results">Open</button>
              </div>
            </div>
          </div>
        </section>
      `;
    }

    /* ---------- MARKET › CATALOG ---------- */
    if (section === 'market' && subtab === 'catalog') {
      return `
        <header class="rd-row">
          <h2 class="rd-heading">League economy catalog</h2>
          <span class="rd-sec-meta">Conquerors of Wraeclast</span>
        </header>
        <section class="rd-sheet rd-sheet--compact" data-el="Market Catalog › Economy Table">
          <table class="rd-table">
            <thead>
              <tr><th>Item</th><th>Category</th><th class="rd-num">Value</th><th class="rd-num">Change vs 7d</th></tr>
            </thead>
            <tbody>
              <tr><td class="rd-txt-strong">Divine Orb</td><td>Currency</td><td class="rd-num">300 ex</td><td class="rd-num rd-txt-good">+4.5%</td></tr>
              <tr><td class="rd-txt-unique rd-txt-strong">Ingenuity</td><td>Unique Belt</td><td class="rd-num">12.5 div</td><td class="rd-num rd-txt-good">+8.4%</td></tr>
              <tr><td class="rd-txt-unique rd-txt-strong">Headhunter</td><td>Unique Belt</td><td class="rd-num">45.0 div</td><td class="rd-num rd-txt-bad">-2.1%</td></tr>
              <tr><td class="rd-txt-unique rd-txt-strong">The Coming Calamity</td><td>Unique Armour</td><td class="rd-num">4.2 div</td><td class="rd-num rd-txt-good">+11.2%</td></tr>
            </tbody>
          </table>
        </section>
      `;
    }

    /* ---------- DATABASE › DATA STATES SPECIMEN (AS-W02) ---------- */
    if (section === 'database' && subtab === 'states') {
      return `
        <header class="rd-col">
          <h2 class="rd-heading">Async data states &amp; error recovery</h2>
          <p class="rd-subtext--muted">Every data view implements layout-matched skeletons, typed empty states with recovery actions, and persistent 3-part errors.</p>
        </header>

        <div class="rd-states-grid">
          <section class="rd-sheet" data-el="Data States › Loading Skeleton">
            <div class="rd-row">
              <h3 class="rd-sec-title">Loading skeleton</h3>
              <span class="rd-sec-meta">Fetching Trade2…</span>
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
                <p class="rd-empty-box__copy">No Path of Exile 2 uniques, gems, quests, or bosses match both your query and the Uniques filter.</p>
                <button type="button" class="rd-btn rd-btn--sm rd-btn--accent" data-rd-nav="database:search">Clear filters</button>
              </div>
            </section>

            <section class="rd-sheet rd-sheet--bad" data-el="Data States › 3-Part Error Recovery">
              <div class="rd-row rd-row--start">
                ${svg('alertTriangle', 'rd-svg rd-svg--sm rd-txt-bad')}
                <span class="rd-band__title rd-txt-bad">Trade2 search paused by rate limit</span>
              </div>
              <p class="rd-band__line">Official pathofexile.com asked Exalted-UI to wait 12 seconds before sending the next query. Your previous results stay visible.</p>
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

    /* ---------- DATABASE › SEARCH (Open Match List + Single Inspector + Real Empty State) ---------- */
    if (section === 'database' && subtab === 'search') {
      const activeFilter = ctx.dbFilter || 'all';
      const rawQuery = ctx.dbQuery || '';
      const q = rawQuery.trim().toLowerCase();
      let list = DB_CATALOG;
      if (activeFilter !== 'all') {
        list = list.filter((e) => e.filterKey === activeFilter);
      }
      if (q && q !== 'herald') {
        list = list.filter((e) => `${e.name} ${e.tag} ${e.reason} ${e.specsInline.join(' ')}`.toLowerCase().includes(q));
      }
      const selected = list.find((e) => e.id === ctx.activeDbEntry) || list[0] || null;

      return `
        <div class="rd-group rd-group--fill">
          <div class="rd-search-bar" data-el="Database Search › Search Bar">
            <input
              type="text"
              class="rd-input rd-db-search-input"
              value="${escapeAttr(rawQuery)}"
              placeholder="Search items, gems, skills, quests, bosses, or campaign rewards"
              aria-label="Database search"
            />
            <button type="button" class="rd-btn rd-btn--primary">Search</button>
            <button type="button" class="rd-btn rd-btn--ghost" data-rd-db-clear>Clear</button>
          </div>

          <div class="rd-row rd-row--start rd-row--tight" data-el="Database Search › Automatic Type Filter">
            ${DB_FILTERS.map((f) => `
              <button type="button" class="rd-filter-chip${activeFilter === f.id ? ' is-on' : ''}" aria-pressed="${activeFilter === f.id}" data-rd-db-filter="${f.id}">${f.label}</button>
            `).join('')}
          </div>

          <div class="rd-master-detail">
            <div class="rd-list-col" data-el="Database Search › Matches Column">
              <div class="rd-row">
                <span class="rd-caption rd-db-count">${list.length} ${list.length === 1 ? 'match' : 'matches'}</span>
                <span class="rd-sec-meta">142ms</span>
              </div>
              <div class="rd-scroll-pane rd-scroll-pane--list rd-db-match-list">
                ${list.length ? list.map((e) => `
                  <button type="button" class="rd-match-row${selected && e.id === selected.id ? ' is-selected' : ''}" data-rd-db-entry="${e.id}" aria-pressed="${Boolean(selected && e.id === selected.id)}">
                    ${renderDbMatchThumb(e)}
                    <div class="rd-match-body">
                      <span class="rd-match-name rd-txt-${e.txtTone}">${e.name}</span>
                      <div class="rd-match-meta">
                        <span class="rd-match-tag rd-chip--${e.tagTone}">${e.tag}</span>
                        <span class="rd-match-reason">${e.reason}</span>
                      </div>
                    </div>
                  </button>
                `).join('') : `
                  <div class="rd-empty-box">
                    <h4 class="rd-empty-box__title">No matches for “${escapeHtml(rawQuery)}”</h4>
                    <p class="rd-empty-box__copy">Try a shorter keyword or reset active category filters to browse the full Path of Exile 2 catalog.</p>
                    <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-db-clear>Clear filters</button>
                  </div>
                `}
              </div>
            </div>

            <div class="rd-inspector" data-el="Database Search › Rich Detail Inspector">
              ${selected ? renderDbInspector(selected) : `
                <div class="rd-empty-box">
                  <h4 class="rd-empty-box__title">Select a result to inspect</h4>
                  <p class="rd-empty-box__copy">Pick any unique, gem, quest, boss, or campaign reward from the list to inspect stats, walkthrough steps, and market availability.</p>
                </div>
              `}
            </div>
          </div>
        </div>
      `;
    }

    /* ---------- DATABASE › HISTORY ---------- */
    if (section === 'database' && subtab === 'history') {
      return `
        <section class="rd-section" data-el="Database History › Combined History">
          <h3 class="rd-sec-title">Recent lookups and inspections</h3>
          <div class="rd-sheet rd-sheet--flush-list">
            <div class="rd-list-rows rd-list-rows--inset-badge">
              <button type="button" class="rd-listing-row" data-rd-db-open="coming_calamity"><span class="rd-chip rd-chip--orange rd-leading-badge">Unique</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-unique">The Coming Calamity</span> — Grants Heralds (4.2 div)</span><span class="rd-age-col">Dec 24</span></button>
              <button type="button" class="rd-listing-row" data-rd-db-open="ominous_altars"><span class="rd-chip rd-chip--accent rd-leading-badge">Quest</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-accent">Ominous Altars</span> — Act 1, +30 Spirit</span><span class="rd-age-col">Dec 24</span></button>
              <button type="button" class="rd-listing-row" data-rd-db-open="hammer_gods"><span class="rd-chip rd-chip--good rd-leading-badge">Skill</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-good">Hammer of the Gods</span> — Uncut Lv 13</span><span class="rd-age-col">Dec 24</span></button>
              <button type="button" class="rd-listing-row" data-rd-db-open="king_mists"><span class="rd-chip rd-chip--bad rd-leading-badge">Boss</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-bad">The King in the Mists</span> — Drops Ingenuity</span><span class="rd-age-col">Dec 23</span></button>
              <button type="button" class="rd-listing-row" data-rd-db-open="venom_reward"><span class="rd-chip rd-chip--warn rd-leading-badge">Reward</span><span class="rd-seller-col"><span class="rd-txt-strong rd-txt-warn">Venom Crypts Draught</span> — Permanent +5% Life</span><span class="rd-age-col">Dec 23</span></button>
              <button type="button" class="rd-listing-row" data-rd-nav="database:inspect"><span class="rd-chip rd-chip--bad rd-leading-badge">Waystone</span><span class="rd-seller-col"><span class="rd-txt-strong">Deadly Core (Tier 15)</span> — 2 deadly mods</span><span class="rd-age-col">Dec 23</span></button>
            </div>
          </div>
        </section>
      `;
    }

    /* ---------- DATABASE › INSPECT (Hardcore Waystone Safety Gate) ---------- */
    if (section === 'database' && subtab === 'inspect') {
      return `
        <header class="rd-masthead" data-el="Database Inspect › Waystone Title Hero">
          <div class="rd-masthead__main">
            <div class="rd-masthead__top">
              <h2 class="rd-masthead__title rd-txt-bad">Deadly Core</h2>
              <span class="rd-masthead__base">Waystone (Tier 15)</span>
              <span class="rd-chip rd-chip--bad">Deadly — 2 flags</span>
            </div>
            <div class="rd-spec-strip">
              <span>Monster Lv <strong>79</strong></span>
              <span>Drop <strong>+180%</strong></span>
              <span>Pack <strong>+28%</strong></span>
              <span>Rarity <strong>+74%</strong></span>
            </div>
          </div>
          <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-copy-btn="Copied regex" data-el="Database Inspect › Safe Stash Regex">Copy safe regex</button>
        </header>

        <section class="rd-section" data-el="Database Inspect › Mod Danger Breakdown">
          <h3 class="rd-sec-title">Hardcore safety breakdown</h3>
          <div class="rd-sheet rd-sheet--flush-list">
            <div class="rd-list-rows rd-list-rows--inset-badge">
              <div class="rd-listing-row"><span class="rd-chip rd-chip--bad rd-leading-badge">Deadly</span><span class="rd-seller-col">Players have -12% to all Maximum Player Resistances</span></div>
              <div class="rd-listing-row"><span class="rd-chip rd-chip--bad rd-leading-badge">Deadly</span><span class="rd-seller-col">Monsters deal 28% of Damage as Extra Chaos</span></div>
              <div class="rd-listing-row"><span class="rd-chip rd-chip--warn rd-leading-badge">Caution</span><span class="rd-seller-col">Monsters fire 2 additional Projectiles</span></div>
              <div class="rd-listing-row"><span class="rd-chip rd-chip--good rd-leading-badge">Good</span><span class="rd-seller-col">Area contains 2 additional Shrines</span></div>
            </div>
          </div>
        </section>
      `;
    }

    /* ---------- DUNGEONS › LIVE RUN (Full 1-Column + Live Drop Logger & Undo — #30) ---------- */
    if (section === 'dungeons' && subtab === 'live') {
      const totalVal = proto.runDrops.reduce((acc, d) => acc + d.qty * d.each, 0);
      const totalItems = proto.runDrops.reduce((acc, d) => acc + d.qty, 0);
      const exPerHr = Math.round((totalVal / 168) * 3600);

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
              <span class="rd-chip rd-chip--good">Auto-detect</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-copy-btn="Pinned">Pin HUD</button>
            </div>
          </div>
        </header>

        <section class="rd-sheet" data-el="Dungeons Live › Session Loot & Quick Drop Logger">
          <div class="rd-kpi-strip">
            <div class="rd-kpi-cell">
              <span class="rd-kpi-cell__k">Run value</span>
              <span class="rd-kpi-cell__v rd-txt-warn">${totalVal.toFixed(1)} ex</span>
            </div>
            <div class="rd-kpi-cell">
              <span class="rd-kpi-cell__k">Rate per hour</span>
              <span class="rd-kpi-cell__v rd-txt-good">${exPerHr.toLocaleString()} ex/hr</span>
            </div>
            <div class="rd-kpi-cell">
              <span class="rd-kpi-cell__k">Drops logged</span>
              <span class="rd-kpi-cell__v">${totalItems} items</span>
            </div>
          </div>

          <div class="rd-row rd-row--start rd-row--tight">
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Divine Orb:300:Currency:orange">+ Divine</button>
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Exalted Orb:1:Currency:warn">+ Exalted</button>
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Chaos Orb:2:Currency:warn">+ Chaos</button>
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Orb of Annulment:8:Currency:warn">+ Annul</button>
            <button type="button" class="rd-btn rd-btn--xs" data-rd-add-drop="Regal Orb:0.5:Currency:warn">+ Regal</button>
            <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-add-drop="Unique Drop:45:Unique:orange">+ Unique</button>
          </div>

          <div class="rd-list-rows rd-list-rows--inset-badge">
            ${proto.runDrops.map((d) => `
              <div class="rd-listing-row">
                <span class="rd-chip rd-chip--${d.tone} rd-leading-badge">${d.kind}</span>
                <span class="rd-seller-col rd-txt-strong">${d.qty}× ${d.name}</span>
                <span class="rd-price-col rd-price-col--end">${(d.qty * d.each).toFixed(1)} ex</span>
              </div>
            `).join('')}
          </div>
        </section>
      `;
    }

    /* ---------- DUNGEONS › RANKINGS ---------- */
    if (section === 'dungeons' && subtab === 'rankings') {
      const zones = [
        { name: 'Savannah', badge: 'Best farm', badgeTone: 'good', runs: 12, avgSec: 214, avg: '3m 34s', xp: 100, valHr: 2321, total: 1656 },
        { name: 'Steaming Springs', badge: 'Fastest', badgeTone: 'accent', runs: 8, avgSec: 118, avg: '1m 58s', xp: 100, valHr: 732, total: 192 },
        { name: 'Mausoleum of the Praetor', badge: '', badgeTone: '', runs: 4, avgSec: 240, avg: '4m 00s', xp: 84, valHr: 75, total: 20 },
      ];
      const sorted = [...zones].sort((a, b) => {
        if (proto.rankingsSort === 'fastest') return a.avgSec - b.avgSec;
        if (proto.rankingsSort === 'xp') return b.xp - a.xp || b.valHr - a.valHr;
        if (proto.rankingsSort === 'total') return b.total - a.total;
        return b.valHr - a.valHr;
      });

      return `
        <header class="rd-row">
          <h2 class="rd-heading">Farming rankings</h2>
          <div class="rd-row rd-row--tight">
            <button type="button" class="rd-filter-chip${proto.rankingsSort === 'value' ? ' is-on' : ''}" aria-pressed="${proto.rankingsSort === 'value'}" data-rd-rank-sort="value">Value / hr</button>
            <button type="button" class="rd-filter-chip${proto.rankingsSort === 'fastest' ? ' is-on' : ''}" aria-pressed="${proto.rankingsSort === 'fastest'}" data-rd-rank-sort="fastest">Fastest</button>
            <button type="button" class="rd-filter-chip${proto.rankingsSort === 'xp' ? ' is-on' : ''}" aria-pressed="${proto.rankingsSort === 'xp'}" data-rd-rank-sort="xp">Best XP</button>
            <button type="button" class="rd-filter-chip${proto.rankingsSort === 'total' ? ' is-on' : ''}" aria-pressed="${proto.rankingsSort === 'total'}" data-rd-rank-sort="total">Total loot</button>
          </div>
        </header>

        <section class="rd-sheet rd-sheet--compact" data-el="Dungeons Rankings › Farming Leaderboard">
          <table class="rd-table">
            <thead>
              <tr><th>Zone</th><th class="rd-num">Runs</th><th class="rd-num">Avg time</th><th class="rd-num">XP %</th><th class="rd-num">Value / hr</th></tr>
            </thead>
            <tbody>
              ${sorted.map((z) => `
                <tr>
                  <td><span class="rd-txt-strong">${z.name}</span>${z.badge ? ` <span class="rd-chip rd-chip--${z.badgeTone}">${z.badge}</span>` : ''}</td>
                  <td class="rd-num">${z.runs}</td>
                  <td class="rd-num">${z.avg}</td>
                  <td class="rd-num">${z.xp}%</td>
                  <td class="rd-num${z.valHr > 1000 ? ' rd-txt-good rd-txt-strong' : ''}">${z.valHr.toLocaleString()} ex</td>
                </tr>
              `).join('')}
            </tbody>
          </table>
        </section>
      `;
    }

    /* ---------- DUNGEONS › HISTORY ---------- */
    if (section === 'dungeons' && subtab === 'history') {
      return `
        <section class="rd-section" data-el="Dungeons History › Completed Runs">
          <h3 class="rd-sec-title">Completed runs</h3>
          <div class="rd-sheet rd-sheet--compact">
            <table class="rd-table">
              <thead>
                <tr><th>Zone</th><th class="rd-num">Duration</th><th class="rd-num">Result</th><th class="rd-num">Loot value</th></tr>
              </thead>
              <tbody>
                <tr><td class="rd-txt-strong">Savannah (T15)</td><td class="rd-num">3m 34s</td><td class="rd-num rd-txt-good">1 portal</td><td class="rd-num rd-txt-warn">138 ex</td></tr>
                <tr><td class="rd-txt-strong">Steaming Springs (T12)</td><td class="rd-num">1m 58s</td><td class="rd-num rd-txt-good">0 deaths</td><td class="rd-num rd-txt-warn">24 ex</td></tr>
                <tr><td>Mausoleum of the Praetor</td><td class="rd-num">4m 00s</td><td class="rd-num">Completed</td><td class="rd-num rd-txt-warn">5 ex</td></tr>
              </tbody>
            </table>
          </div>
        </section>
      `;
    }

    /* ---------- NOTEBOOK ---------- */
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
          <textarea class="rd-notes-area rd-notes-area--${proto.noteSize}" aria-label="Notebook editor" data-el="Notebook › Text Area">Atlas Farming Checklist:
- Roll T15 Waystones avoiding -Max Res and Extra Chaos
- Keep 2x Iron Rune ready for endgame Greatsword upgrade
- Target Belt: +90 Life, +40 Str, +40% Fire Res, 2 Charm Slots

Trade Notes:
- Ingenuity 30%/30% hovering around 12–14 div</textarea>
        </div>
      `;
    }

    /* ---------- SETTINGS › GENERAL (24px Gaps, Clean 1-Column Setting Lists) ---------- */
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

    /* ---------- SETTINGS › CUSTOMISATIONS (24px Gaps, Dark/Light + 7 Accents ONLY) ---------- */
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
          ${ACCENTS.map((a) => `
            <button type="button" class="rd-swatch${curAccent === a.id ? ' is-on' : ''}" aria-pressed="${curAccent === a.id}" data-rd-set-accent="${a.id}" data-el="Customisations › Accent: ${a.label}">
              <span class="rd-swatch__dot" data-swatch="${a.id}"></span>
              <span>${a.label}</span>
            </button>
          `).join('')}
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
              <span class="rd-setting-label rd-kpi-inline">Exalted-UI v0.0.17</span>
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
              Routine Price Checks and Market Searches stay anonymous. Connecting is only needed for one-click Instant Buyout Hideout travel.
            </p>
            <div class="rd-band">
              <div class="rd-band__line">Encrypted locally via OS keyring / Windows DPAPI</div>
              <div class="rd-band__line">Domain-locked strictly to official pathofexile.com Trade2 requests</div>
              <div class="rd-band__line">Disconnect wipes your saved session immediately</div>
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
                ${TRADE_MODES.map((m) => `
                  <button type="button" role="radio" aria-checked="${proto.tradeMode === m.id}" class="rd-pop-opt${proto.tradeMode === m.id ? ' is-on' : ''}" data-rd-set-trademode="${m.id}">
                    <span class="rd-pop-radio">${proto.tradeMode === m.id ? '<span class="rd-pop-radio__dot"></span>' : ''}</span>
                    <span class="rd-pop-opt__copy">
                      <span class="rd-pop-opt__label">${m.label}</span>
                      <span class="rd-pop-opt__desc">${m.desc}</span>
                    </span>
                  </button>
                `).join('')}
              </div>
            </div>
          </div>

          <div class="rd-pop rd-pop--wide" data-el="Popover › Smart Sort & Stat Filter">
            <div class="rd-pop__head">
              <span class="rd-pop__title">Smart sort &amp; stat filter</span>
              <button type="button" class="rd-btn rd-btn--xs rd-btn--ghost" data-rd-set-sortmode="Best Value">Reset</button>
            </div>
            <div class="rd-pop__body">
              <span class="rd-caption">Ranking preset</span>
              <div class="rd-pop-modes">
                <button type="button" class="rd-pop-mode${proto.sortMode === 'Price' ? ' is-on' : ''}" data-rd-set-sortmode="Price"><span>Price</span>${svg('arrowUp', 'rd-svg rd-svg--xs')}</button>
                <button type="button" class="rd-pop-mode${proto.sortMode === 'Best Value' ? ' is-on' : ''}" data-rd-set-sortmode="Best Value">Best Value</button>
                <button type="button" class="rd-pop-mode${proto.sortMode === 'DPS' ? ' is-on' : ''}" data-rd-set-sortmode="DPS">DPS</button>
                <button type="button" class="rd-pop-mode${proto.sortMode === 'Armour' ? ' is-on' : ''}" data-rd-set-sortmode="Armour">Armour</button>
                <button type="button" class="rd-pop-mode${proto.sortMode === 'Evasion' ? ' is-on' : ''}" data-rd-set-sortmode="Evasion">Evasion</button>
                <button type="button" class="rd-pop-mode${proto.sortMode === 'iLvl' ? ' is-on' : ''}" data-rd-set-sortmode="iLvl">iLvl</button>
              </div>
              <span class="rd-caption">Weighted stat filters</span>
              <div class="rd-pop__list">
                <div class="rd-pop-stat">
                  <span class="rd-pop-stat__name">+# total to Strength</span>
                  <span class="rd-stepper">
                    <button type="button" class="rd-stepper__btn" aria-label="Decrease Strength weight">${svg('minus', 'rd-svg rd-svg--xs')}</button>
                    <span class="rd-stepper__val">1×</span>
                    <button type="button" class="rd-stepper__btn" aria-label="Increase Strength weight">${svg('plus', 'rd-svg rd-svg--xs')}</button>
                  </span>
                </div>
                <div class="rd-pop-stat">
                  <span class="rd-pop-stat__name">+#% total Fire Resistance</span>
                  <span class="rd-stepper">
                    <button type="button" class="rd-stepper__btn" aria-label="Decrease Fire Resistance weight">${svg('minus', 'rd-svg rd-svg--xs')}</button>
                    <span class="rd-stepper__val">2×</span>
                    <button type="button" class="rd-stepper__btn" aria-label="Increase Fire Resistance weight">${svg('plus', 'rd-svg rd-svg--xs')}</button>
                  </span>
                </div>
              </div>
            </div>
            <div class="rd-pop__foot">
              <span class="rd-age-col">2 weighted stats active</span>
              <button type="button" class="rd-btn rd-btn--sm rd-btn--primary" data-rd-close-overlay>Apply filter</button>
            </div>
          </div>
        </div>
      `;
    }
    return '';
  }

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
    const effectiveOverlay = interactive ? (proto?.liveOverlay || null) : overlay;

    const win = document.createElement('div');
    win.className = `rd-win${rail ? ' is-rail' : ''}`;
    win.dataset.rdTheme = theme;
    win.dataset.rdAccent = accent;
    win.dataset.rdSize = size;
    win.dataset.el = `Window (${activeGroup.label} › ${activeTab.label})`;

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
              ${g.tabs.map((t) => `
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
              `).join('')}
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

    win.innerHTML = `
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
              <button type="button" class="rd-win-btn" title="Minimize" aria-label="Minimize window">${svg('winMin', 'rd-svg rd-svg--xs')}</button>
              <button type="button" class="rd-win-btn" title="Maximize" aria-label="Maximize window">${svg('winMax', 'rd-svg rd-svg--xs')}</button>
              <button type="button" class="rd-win-btn rd-win-btn--close" title="Close to tray (hides taskbar indicator)" aria-label="Close to tray">${svg('winClose', 'rd-svg rd-svg--xs')}</button>
            </div>
          </div>

          ${showTopTabs ? `
            <div class="rd-page-head" data-el="Section Header & Top Tabs">
              <h2 class="rd-page-title">${activeGroup.label}</h2>
              <div class="rd-tabs" role="tablist" data-el="Top Tabs › ${activeGroup.label}">
                ${activeGroup.tabs.map((t) => `
                  <button
                    type="button"
                    role="tab"
                    aria-selected="${t.id === activeTab.id}"
                    class="rd-tab-btn${t.id === activeTab.id ? ' is-on' : ''}"
                    data-rd-nav="${activeGroup.id}:${t.id}"
                    data-el="Top Tab › ${t.label}"
                  >${t.label}</button>
                `).join('')}
              </div>
            </div>
          ` : ''}

          <div class="rd-body${isFillBody ? ' rd-body--fill' : ''}">
            ${renderBodyContent(activeGroup.id, activeTab.id, { theme, accent, activeDbEntry, dbQuery, dbFilter, proto })}
          </div>

          <footer class="rd-foot" data-el="Window Status Footer">
            <div class="rd-foot__hints">
              <span class="rd-foot__item"><span class="rd-foot__key">Ctrl+D</span><span>Price</span></span>
              <span class="rd-foot__item"><span class="rd-foot__key">Ctrl+S</span><span>Market</span></span>
              <span class="rd-foot__item"><span class="rd-foot__key">Ctrl+W</span><span>Database</span></span>
              <span class="rd-foot__item"><span class="rd-foot__key">F7/F8</span><span>Dungeons</span></span>
            </div>
            <span class="rd-foot__ver">v0.0.17</span>
          </footer>
        </section>
      </div>
      ${effectiveOverlay ? renderOverlayMarkup(effectiveOverlay, { proto }) : ''}
    `;

    if (interactive && onAction) {
      win.addEventListener('click', (ev) => {
        if (document.getElementById('app')?.classList.contains('is-annotating')) return;

        // Close overlay if clicking backdrop or close button
        const closeOv = ev.target.closest('[data-rd-close-overlay]');
        if (closeOv) {
          if (closeOv.classList.contains('rd-overlay-backdrop') && ev.target !== closeOv) {
            /* Clicked inside modal/popover body — do not close */
          } else {
            onAction({ type: 'protoPatch', patch: { liveOverlay: null } });
            return;
          }
        }

        // Silent in-place button feedback (AS-W04)
        const copyBtn = ev.target.closest('[data-rd-copy-btn]');
        if (copyBtn) {
          const doneLabel = copyBtn.dataset.rdCopyBtn;
          if (!copyBtn.dataset.origHtml) copyBtn.dataset.origHtml = copyBtn.innerHTML;
          copyBtn.classList.add('is-done');
          copyBtn.textContent = doneLabel;
          setTimeout(() => {
            copyBtn.classList.remove('is-done');
            if (copyBtn.dataset.origHtml) copyBtn.innerHTML = copyBtn.dataset.origHtml;
          }, 2200);
          if (copyBtn.dataset.rdQuickLog) {
            onAction({ type: 'addDrop', name: copyBtn.dataset.rdQuickLog, each: 90, kind: 'Rare', tone: 'warn' });
          }
          return;
        }

        const openOv = ev.target.closest('[data-rd-open-overlay]');
        if (openOv) {
          onAction({ type: 'protoPatch', patch: { liveOverlay: openOv.dataset.rdOpenOverlay } });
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

        const addDrop = ev.target.closest('[data-rd-add-drop]');
        if (addDrop) {
          const [name, each, kind, tone] = addDrop.dataset.rdAddDrop.split(':');
          onAction({ type: 'addDrop', name, each: Number(each), kind, tone });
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
          onAction({ type: 'dbEntry', value: dbEntryBtn.dataset.rdDbEntry, openSearch: false });
          return;
        }
        const dbOpenBtn = ev.target.closest('[data-rd-db-open]');
        if (dbOpenBtn) {
          onAction({ type: 'dbEntry', value: dbOpenBtn.dataset.rdDbOpen, openSearch: true });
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

      const dbInput = win.querySelector('.rd-db-search-input');
      if (dbInput) {
        dbInput.addEventListener('input', () => {
          const raw = dbInput.value;
          const q = raw.trim().toLowerCase();
          onAction({ type: 'dbQuery', value: raw });
          let list = DB_CATALOG;
          if (dbFilter && dbFilter !== 'all') {
            list = list.filter((e) => e.filterKey === dbFilter);
          }
          if (q) {
            list = list.filter((e) => `${e.name} ${e.tag} ${e.reason} ${e.specsInline.join(' ')}`.toLowerCase().includes(q));
          }
          const active = list.find((e) => e.id === activeDbEntry) || list[0] || null;
          const countEl = win.querySelector('.rd-db-count');
          const listEl = win.querySelector('.rd-db-match-list');
          const inspEl = win.querySelector('[data-el="Database Search › Rich Detail Inspector"]');
          if (countEl) countEl.textContent = `${list.length} ${list.length === 1 ? 'match' : 'matches'}`;
          if (listEl) {
            listEl.innerHTML = list.length
              ? list
                  .map(
                    (e) => `
                      <button type="button" class="rd-match-row${active && e.id === active.id ? ' is-selected' : ''}" data-rd-db-entry="${e.id}" aria-pressed="${Boolean(active && e.id === active.id)}">
                        ${renderDbMatchThumb(e)}
                        <div class="rd-match-body">
                          <span class="rd-match-name rd-txt-${e.txtTone}">${e.name}</span>
                          <div class="rd-match-meta">
                            <span class="rd-match-tag rd-chip--${e.tagTone}">${e.tag}</span>
                            <span class="rd-match-reason">${e.reason}</span>
                          </div>
                        </div>
                      </button>
                    `,
                  )
                  .join('')
              : `
                <div class="rd-empty-box">
                  <h4 class="rd-empty-box__title">No matches for “${escapeHtml(raw)}”</h4>
                  <p class="rd-empty-box__copy">Try a shorter keyword or reset active category filters to browse the full Path of Exile 2 catalog.</p>
                  <button type="button" class="rd-btn rd-btn--xs rd-btn--accent" data-rd-db-clear>Clear filters</button>
                </div>
              `;
          }
          if (inspEl) {
            inspEl.innerHTML = active
              ? renderDbInspector(active)
              : `
                <div class="rd-empty-box">
                  <h4 class="rd-empty-box__title">Select a result to inspect</h4>
                  <p class="rd-empty-box__copy">Pick any unique, gem, quest, boss, or campaign reward from the list to inspect stats, walkthrough steps, and market availability.</p>
                </div>
              `;
          }
        });
      }
    }

    return win;
  }

  window.ExaltedRedesign = {
    NAV_TREE,
    ACCENTS,
    DEFAULT_PROTO,
    COLUMNS: REDESIGN_COLUMNS,
    SPECIMENS: REDESIGN_SPECIMENS,
    renderWindow: renderRedesignWindow,
  };
})();
