(() => {
  'use strict';

  const CANVAS_PAD = 64;
  const MIN_ZOOM = 0.15;
  const MAX_ZOOM = 1.5;

  const app = document.getElementById('app');
  const versionPill = document.getElementById('versionPill');
  const countPill = document.getElementById('countPill');
  const filterInput = document.getElementById('filterInput');
  const filterClear = document.getElementById('filterClear');
  const annotateToggle = document.getElementById('annotateToggle');
  const annotateBar = document.getElementById('annotateBar');
  const annotateDoneBtn = document.getElementById('annotateDoneBtn');
  const rerenderBtn = document.getElementById('rerenderBtn');
  const rerenderLabel = document.getElementById('rerenderLabel');
  const redesignControls = document.getElementById('redesignControls');
  const currentControls = document.getElementById('currentControls');
  const accentDots = document.getElementById('accentDots');
  const inlinePricesToggle = document.getElementById('inlinePricesToggle');
  const hitboxToggle = document.getElementById('hitboxToggle');
  const columnNav = document.getElementById('columnNav');
  const canvasViewport = document.getElementById('canvasViewport');
  const canvasSizer = document.getElementById('canvasSizer');
  const canvasTransform = document.getElementById('canvasTransform');
  const board = document.getElementById('board');
  const zoomOutBtn = document.getElementById('zoomOutBtn');
  const zoomResetBtn = document.getElementById('zoomResetBtn');
  const zoomInBtn = document.getElementById('zoomInBtn');
  const zoomFitBtn = document.getElementById('zoomFitBtn');
  const originBtn = document.getElementById('originBtn');
  const hitboxTip = document.getElementById('hitboxTip');
  const toastEl = document.getElementById('toast');
  const toastText = document.getElementById('toastText');

  // Lightbox elements
  const lightbox = document.getElementById('lightbox');
  const lbTitle = document.getElementById('lbTitle');
  const lbPath = document.getElementById('lbPath');
  const lbDims = document.getElementById('lbDims');
  const lbBody = document.getElementById('lbBody');
  const lbDesc = document.getElementById('lbDesc');
  const lbHitInfo = document.getElementById('lbHitInfo');
  const lbPrev = document.getElementById('lbPrev');
  const lbNext = document.getElementById('lbNext');
  const lbThemeBtn = document.getElementById('lbThemeBtn');
  const lbSizeBtn = document.getElementById('lbSizeBtn');
  const lbHitboxBtn = document.getElementById('lbHitboxBtn');
  const lbClose = document.getElementById('lbClose');

  const state = {
    mode: 'redesign', // 'redesign' | 'current'
    manifest: null,
    cacheBust: Date.now(),
    themeView: 'dark', // 'dark' | 'light' | 'compare'
    sizeMode: 'std', // 'std' | 'compact'
    scope: 'all', // 'all' | 'tabs' | 'modals' | 'overlays' | 'states'
    layout: window.innerWidth <= 760 ? 'list' : 'canvas',
    showHitboxes: false,
    filterQuery: '',
    // Redesign workbench state (Aperture dark/light theme)
    redesignAccent: 'blue',
    redesignRail: false, // false = expanded tree, true = icon-only rail
    showInlinePrices: true, // enabled by default; synced with Settings -> General across all views
    specimenStates: new Map(), // specimenId -> live interactive per-window state
    specimenHosts: new Map(), // specimenId -> Array<{ host, specimen, themeKey, sizeKey }>
    // Canvas state
    zoom: 1,
    boardSize: { w: 4800, h: 2400 },
    spacePanning: false,
    dragging: false,
    panStart: { x: 0, y: 0, scrollLeft: 0, scrollTop: 0 },
    activeColId: null,
    toastTimer: null,
    lightbox: {
      open: false,
      specimenId: null,
      theme: 'dark',
      size: 'std',
      hitboxes: false,
    },
  };

  function getSpecimenState(specimen) {
    if (!state.specimenStates.has(specimen.id)) {
      const fresh = window.ExaltedRedesign.createSpecimenState(specimen);
      if (specimen.protoInit?.showInlinePrices === undefined) {
        fresh.proto.showInlinePrices = state.showInlinePrices;
      }
      state.specimenStates.set(specimen.id, fresh);
    }
    return state.specimenStates.get(specimen.id);
  }

  function setGlobalShowInlinePrices(nextVal) {
    state.showInlinePrices = Boolean(nextVal);
    state.specimenStates.forEach((sp) => {
      if (sp.proto) sp.proto.showInlinePrices = state.showInlinePrices;
    });
    syncDocumentState();
    state.specimenHosts.forEach((_, specId) => {
      rerenderSpecimenHosts(specId);
    });
  }

  function clampZoom(z) {
    return Math.round(Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, z)) * 100) / 100;
  }

  function showToast(msg) {
    toastText.textContent = msg;
    toastEl.hidden = false;
    if (state.toastTimer) clearTimeout(state.toastTimer);
    state.toastTimer = setTimeout(() => {
      toastEl.hidden = true;
    }, 2600);
  }

  function escapeHtml(str) {
    return String(str)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  const annotations = window.ExaltedAnnotations.create({
    toast: showToast,
    getContext: () => ({
      theme: state.themeView === 'light' ? 'light' : 'dark',
      accent: state.mode === 'redesign' ? state.redesignAccent : null,
      size: state.sizeMode,
      sidebarCollapsed: state.mode === 'redesign' ? state.redesignRail : false,
    }),
    jumpToAnnotation: (ann) => {
      let needRender = false;
      if (ann.mode && ann.mode !== state.mode) {
        state.mode = ann.mode;
        needRender = true;
      }
      if (ann.context?.theme && state.themeView !== 'compare' && ann.context.theme !== state.themeView) {
        state.themeView = ann.context.theme;
        needRender = true;
      }
      if (needRender) {
        syncDocumentState();
        updateToolbarButtons();
        renderBoard();
      }
      requestAnimationFrame(() => {
        const card = board.querySelector(`[data-specimen-id="${ann.specimenId}"]`);
        if (card) {
          if (state.layout === 'list') {
            card.scrollIntoView({ behavior: 'smooth', block: 'center' });
          } else {
            const col = card.closest('.exw__col');
            const left = Math.max(0, (col ? col.offsetLeft : 0) * state.zoom + CANVAS_PAD - 32);
            const top = Math.max(0, ((col ? col.offsetTop : 0) + card.offsetTop) * state.zoom + CANVAS_PAD - 40);
            canvasViewport.scrollTo({ left, top, behavior: 'smooth' });
          }
        }
      });
    },
  });

  function applyUrlParams() {
    const p = new URLSearchParams(window.location.search);
    const m = p.get('mode');
    if (m === 'redesign' || m === 'current') state.mode = m;
    const t = p.get('theme');
    if (t === 'dark' || t === 'light' || t === 'compare') state.themeView = t;
    const s = p.get('size');
    if (s === 'std' || s === 'compact') state.sizeMode = s;
    const sc = p.get('scope');
    if (['all', 'tabs', 'modals', 'overlays', 'states'].includes(sc)) state.scope = sc;
    const lay = p.get('layout');
    if (lay === 'canvas' || lay === 'list') state.layout = lay;
    if (p.get('hitboxes') === '1') state.showHitboxes = true;
    const ac = p.get('accent');
    if (ac && window.ExaltedRedesign.ACCENTS.some((a) => a.id === ac)) {
      state.redesignAccent = ac;
    }
    if (p.get('rail') === '1') state.redesignRail = true;
    if (p.get('prices') === '0') state.showInlinePrices = false;
    const q = p.get('q');
    if (q) {
      state.filterQuery = q;
      filterInput.value = q;
      filterClear.hidden = false;
    }
  }

  function syncDocumentState() {
    const docTheme = state.themeView === 'light' ? 'light' : 'dark';
    document.documentElement.setAttribute('data-theme', docTheme);
    app.dataset.mode = state.mode;
    app.dataset.themeView = state.themeView;
    app.dataset.sizeMode = state.sizeMode;
    app.dataset.layout = state.layout;
    app.classList.toggle('exw--canvas', state.layout === 'canvas');
    app.classList.toggle('exw--list', state.layout === 'list');
    app.classList.toggle('is-hitboxes', state.showHitboxes && state.mode === 'current');

    const isRedesign = state.mode === 'redesign';
    redesignControls.hidden = !isRedesign;
    currentControls.hidden = isRedesign;
    rerenderBtn.hidden = isRedesign;

    if (inlinePricesToggle) {
      inlinePricesToggle.classList.toggle('is-on', state.showInlinePrices);
      inlinePricesToggle.setAttribute('aria-pressed', String(state.showInlinePrices));
    }
    hitboxToggle.classList.toggle('is-on', state.showHitboxes);
    hitboxToggle.setAttribute('aria-pressed', String(state.showHitboxes));
    annotateToggle.classList.toggle('is-on', annotations.ctrl.enabled);
    annotateToggle.setAttribute('aria-pressed', String(annotations.ctrl.enabled));
    annotateBar.hidden = !annotations.ctrl.enabled;
  }

  function buildAccentDots() {
    accentDots.innerHTML = '';
    for (const acc of window.ExaltedRedesign.ACCENTS) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `exw__accent-dot${state.redesignAccent === acc.id ? ' is-on' : ''}`;
      btn.style.background = acc.hex;
      btn.dataset.accentDot = acc.id;
      btn.title = `Accent: ${acc.label}`;
      btn.setAttribute('aria-label', `Accent color ${acc.label}`);
      btn.setAttribute('aria-pressed', String(state.redesignAccent === acc.id));
      btn.addEventListener('click', () => {
        state.redesignAccent = acc.id;
        updateAccentDots();
        renderBoard();
      });
      accentDots.appendChild(btn);
    }
  }

  function updateAccentDots() {
    accentDots.querySelectorAll('[data-accent-dot]').forEach((btn) => {
      const on = btn.dataset.accentDot === state.redesignAccent;
      btn.classList.toggle('is-on', on);
      btn.setAttribute('aria-pressed', String(on));
    });
  }

  function updateSlidingSegs() {
    document.querySelectorAll('.exw__seg').forEach((seg) => {
      if (seg.closest('[hidden]')) return;
      const thumb = seg.querySelector('.exw__seg-thumb');
      const active = seg.querySelector('.exw__seg-btn.is-on');
      if (!thumb || !active || !active.offsetWidth) return;
      thumb.style.width = `${active.offsetWidth}px`;
      thumb.style.transform = `translate3d(${active.offsetLeft}px, 0, 0)`;
      seg.classList.add('has-thumb');
    });
  }

  function updateToolbarButtons() {
    const sync = (attr, val) => {
      document.querySelectorAll(`[data-${attr}]`).forEach((btn) => {
        const key = attr.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
        const on = btn.dataset[key] === val;
        btn.classList.toggle('is-on', on);
        btn.setAttribute('aria-pressed', String(on));
      });
    };
    sync('mode-btn', state.mode);
    sync('theme-btn', state.themeView);
    sync('size-btn', state.sizeMode);
    sync('scope-btn', state.scope);
    sync('layout-btn', state.layout);
    sync('rail-btn', state.redesignRail ? 'rail' : 'expanded');
    updateAccentDots();
    requestAnimationFrame(updateSlidingSegs);
  }

  function pickVariant(specimen, themeKey, sizeKey) {
    const byTheme = specimen.variants?.[themeKey] || specimen.variants?.dark || specimen.variants?.light;
    if (!byTheme) return null;
    return byTheme[sizeKey] || byTheme.std || byTheme.compact || Object.values(byTheme)[0] || null;
  }

  function matchesFilter(specimen) {
    if (state.mode === 'current' && state.scope !== 'all' && specimen.scope !== state.scope) {
      return false;
    }
    const q = state.filterQuery.trim().toLowerCase();
    if (!q) return true;
    const hay = `${specimen.name} ${specimen.filePath} ${specimen.tag || ''} ${specimen.description || ''} ${specimen.column}`.toLowerCase();
    return q.split(/\s+/).every((tok) => hay.includes(tok));
  }

  function getActiveCatalog() {
    if (state.mode === 'redesign') {
      return {
        version: window.ExaltedRedesign?.VERSION || '0.0.21',
        columns: window.ExaltedRedesign.COLUMNS,
        specimens: window.ExaltedRedesign.SPECIMENS,
      };
    }
    return state.manifest || { version: '0.0.21', columns: [], specimens: [] };
  }

  function getVisibleSpecimens() {
    return getActiveCatalog().specimens.filter(matchesFilter);
  }

  function buildHitboxLayer(variant, onHoverHit) {
    const layer = document.createElement('div');
    layer.className = 'exw__hitbox-layer';
    const hbs = variant.hitboxes || [];
    if (!hbs.length || !variant.width || !variant.height) return layer;

    const frag = document.createDocumentFragment();
    for (const hb of hbs) {
      const box = document.createElement('div');
      box.className = 'exw__hb';
      box.style.left = `${(hb.x / variant.width) * 100}%`;
      box.style.top = `${(hb.y / variant.height) * 100}%`;
      box.style.width = `${(hb.w / variant.width) * 100}%`;
      box.style.height = `${(hb.h / variant.height) * 100}%`;
      box.addEventListener('pointerenter', (ev) => {
        const text = `${hb.action} · (${Math.round(hb.x)}, ${Math.round(hb.y)} · ${Math.round(hb.w)}×${Math.round(hb.h)})`;
        if (onHoverHit) onHoverHit(text);
        hitboxTip.textContent = text;
        hitboxTip.hidden = false;
        positionTooltip(ev.clientX, ev.clientY);
      });
      box.addEventListener('pointermove', (ev) => {
        positionTooltip(ev.clientX, ev.clientY);
      });
      box.addEventListener('pointerleave', () => {
        hitboxTip.hidden = true;
      });
      frag.appendChild(box);
    }
    layer.appendChild(frag);
    return layer;
  }

  function positionTooltip(cx, cy) {
    const pad = 12;
    const w = hitboxTip.offsetWidth || 220;
    const h = hitboxTip.offsetHeight || 28;
    const left = Math.min(window.innerWidth - w - 8, Math.max(8, cx + pad));
    const top = Math.min(window.innerHeight - h - 8, Math.max(8, cy + pad));
    hitboxTip.style.left = `${left}px`;
    hitboxTip.style.top = `${top}px`;
  }

  function buildCurrentFrameEl(specimen, themeKey, sizeKey, showHitboxes, clickOpensLightbox) {
    const variant = pickVariant(specimen, themeKey, sizeKey);
    if (!variant) return null;

    const wrap = document.createElement('div');
    wrap.className = 'exw__frame-wrap exw__annot-surface';
    if (clickOpensLightbox) {
      wrap.addEventListener('click', (ev) => {
        if (state.spacePanning || state.dragging || annotations.ctrl.enabled) return;
        if (state.showHitboxes && ev.target.classList.contains('exw__hb')) return;
        openLightbox(specimen.id, themeKey, sizeKey);
      });
    }

    const img = document.createElement('img');
    img.className = 'exw__frame-img';
    img.src = `/renders/${variant.src}?v=${state.cacheBust}`;
    img.alt = `${specimen.name} (${themeKey})`;
    img.width = variant.width;
    img.height = variant.height;
    img.loading = 'lazy';
    img.decoding = 'async';
    wrap.appendChild(img);

    if (showHitboxes) {
      wrap.appendChild(
        buildHitboxLayer(variant, clickOpensLightbox ? null : (txt) => {
          lbHitInfo.textContent = txt;
        }),
      );
    }

    annotations.attachSurface(
      wrap,
      {
        mode: 'current',
        specimenId: specimen.id,
        specimenName: specimen.name,
        columnId: specimen.column,
      },
      variant.hitboxes || [],
    );

    return { wrap, variant };
  }

  function handleSpecimenAction(specimen, act) {
    const sp = getSpecimenState(specimen);
    const p = sp.proto;

    // Global workbench actions (affect theme / accent / sidebar rail across the board)
    if (act.type === 'toggleRail') {
      state.redesignRail = !state.redesignRail;
      updateToolbarButtons();
      renderBoard();
      return;
    }
    if (act.type === 'theme') {
      state.themeView = act.value;
      syncDocumentState();
      updateToolbarButtons();
      renderBoard();
      return;
    }
    if (act.type === 'accent') {
      state.redesignAccent = act.value;
      updateToolbarButtons();
      renderBoard();
      return;
    }

    // Per-window interactive actions (update in-place without jumping scroll/zoom)
    if (act.type === 'wikiNavigate') {
      const targetId = act.targetId;
      if (!p.wikiNav) {
        p.wikiNav = { stack: [], index: -1, origin: null };
      }
      if (act.fromSection !== 'database' || act.fromSubtab !== 'search') {
        let originLabel = 'Back to Previous';
        if (act.fromSection === 'market' && act.fromSubtab === 'price') {
          originLabel = 'Back to Price Check';
        } else if (act.fromSection === 'market') {
          originLabel = 'Back to Market';
        } else if (act.fromSection === 'database' && act.fromSubtab === 'inspect') {
          originLabel = 'Back to Inspect';
        } else if (act.fromSection === 'dungeons') {
          originLabel = 'Back to Dungeons';
        }
        p.wikiNav.origin = {
          section: act.fromSection,
          subtab: act.fromSubtab,
          label: originLabel,
          marketResultId: p.marketResultId,
        };
        p.wikiNav.stack = [targetId];
        p.wikiNav.index = 0;
      } else {
        if (!p.wikiNav.stack.length && act.currentDbEntry) {
          p.wikiNav.stack = [act.currentDbEntry];
          p.wikiNav.index = 0;
        }
        const curHead = p.wikiNav.stack[p.wikiNav.index];
        if (curHead !== targetId) {
          p.wikiNav.stack = p.wikiNav.stack.slice(0, p.wikiNav.index + 1);
          p.wikiNav.stack.push(targetId);
          p.wikiNav.index = p.wikiNav.stack.length - 1;
        }
      }
      sp.section = 'database';
      sp.subtab = 'search';
      sp.activeDbEntry = targetId;
      sp.dbFilter = 'all';
      sp.dbQuery = '';
      sp.overlay = null;
      p.liveOverlay = null;
    } else if (act.type === 'wikiRestoreOrigin') {
      const orig = p.wikiNav?.origin;
      if (orig) {
        sp.section = orig.section;
        sp.subtab = orig.subtab;
        if (orig.marketResultId) p.marketResultId = orig.marketResultId;
        p.wikiNav = { stack: [], index: -1, origin: null };
      }
    } else if (act.type === 'wikiStep') {
      const nav = p.wikiNav;
      if (nav && nav.stack.length) {
        const nextIdx = nav.index + act.delta;
        if (nextIdx >= 0 && nextIdx < nav.stack.length) {
          nav.index = nextIdx;
          sp.activeDbEntry = nav.stack[nextIdx];
          sp.dbFilter = 'all';
          sp.dbQuery = '';
        }
      }
    } else if (act.type === 'wikiJumpCrumb') {
      const nav = p.wikiNav;
      if (nav && act.index >= 0 && act.index < nav.stack.length) {
        nav.index = act.index;
        sp.activeDbEntry = nav.stack[act.index];
        sp.dbFilter = 'all';
        sp.dbQuery = '';
      }
    } else if (act.type === 'shopEntry') {
      sp.section = 'market';
      sp.subtab = 'search';
      p.marketQuery = act.query;
      sp.overlay = null;
      p.liveOverlay = null;
    } else if (act.type === 'nav') {
      sp.section = act.section;
      sp.subtab = act.subtab;
      sp.overlay = null;
      p.liveOverlay = null;
    } else if (act.type === 'openOverlay') {
      p.liveOverlay = act.value;
    } else if (act.type === 'closeOverlay') {
      sp.overlay = null;
      p.liveOverlay = null;
    } else if (act.type === 'dbEntry') {
      sp.activeDbEntry = act.value;
      if (p.wikiNav && p.wikiNav.stack.length) {
        const curHead = p.wikiNav.stack[p.wikiNav.index];
        if (curHead !== act.value) {
          p.wikiNav.stack = p.wikiNav.stack.slice(0, p.wikiNav.index + 1);
          p.wikiNav.stack.push(act.value);
          p.wikiNav.index = p.wikiNav.stack.length - 1;
        }
      }
    } else if (act.type === 'dbFilter') {
      sp.dbFilter = act.value;
    } else if (act.type === 'dbClear') {
      sp.dbQuery = '';
      sp.dbFilter = 'all';
      p.dbTradeable = false;
    } else if (act.type === 'dbQuery') {
      sp.dbQuery = act.value;
      return; // handled incrementally inside input listener without losing cursor
    } else if (act.type === 'marketQueryLive') {
      p.marketQuery = act.value;
      return; // handled incrementally inside input listener without losing cursor
    } else if (act.type === 'filterQueryLive') {
      p.filterSearchQuery = act.value;
      return; // handled incrementally inside input listener without losing cursor
    } else if (act.type === 'eqSet') {
      p.eqFilters = Object.assign({}, p.eqFilters, { [act.key]: act.value });
      return;
    } else if (act.type === 'protoPatch') {
      Object.assign(p, act.patch);
    } else if (act.type === 'pricePreset') {
      p.pricePreset = act.value;
      const isBow = p.priceCheckItem === 'stormstring_bow';
      if (act.value === 'strict') {
        p.stats = isBow
          ? [
              { id: 'phys_pct', label: '#% increased Physical Damage (154%)', min: 145, step: 5, on: true, tier: 'P1', rollPct: 94 },
              { id: 'flat_phys', label: 'Adds # to # Physical Damage (28–51)', min: 36, step: 2, on: true, tier: 'P2', rollPct: 81 },
              { id: 'aps', label: '#% increased Attack Speed (21%)', min: 19, step: 1, on: true, tier: 'S1', rollPct: 100 },
              { id: 'crit', label: '+#% to Critical Damage Bonus (38%)', min: 34, step: 2, on: true, tier: 'S2', rollPct: 78 },
            ]
          : [
              { id: 'life', label: '+# to maximum Life (94)', min: 85, step: 5, on: true, tier: 'P1', rollPct: 94 },
              { id: 'fire', label: '+#% to Fire Resistance (42%)', min: 38, step: 2, on: true, tier: 'S1', rollPct: 100 },
              { id: 'cold', label: '+#% to Cold Resistance (26%)', min: 22, step: 2, on: true, tier: 'S2', rollPct: 81 },
              { id: 'spirit', label: '+# to Spirit (34)', min: 30, step: 2, on: true, tier: 'P2', rollPct: 84 },
            ];
      } else if (act.value === 'base') {
        p.stats.forEach((s) => {
          s.on = false;
        });
      } else {
        p.stats = isBow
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
      }
    } else if (act.type === 'statToggle') {
      const st = p.stats.find((s) => s.id === act.id);
      if (st) st.on = !st.on;
    } else if (act.type === 'statStep') {
      const st = p.stats.find((s) => s.id === act.id);
      if (st) st.min = Math.max(1, st.min + act.dir * st.step);
    } else if (act.type === 'statSet') {
      const st = p.stats.find((s) => s.id === act.id);
      if (st) {
        st.min = act.value;
        st.on = true;
      }
    } else if (act.type === 'addDrop') {
      const existing = p.runDrops.find((d) => d.name === act.name);
      if (existing) {
        existing.qty += 1;
      } else {
        p.runDrops.unshift({
          kind: act.kind,
          tone: act.tone,
          name: act.name,
          qty: 1,
          each: act.each,
          liquid: act.liquid !== false,
        });
      }
    } else if (act.type === 'toggleRunPause') {
      p.runPaused = !p.runPaused;
    } else if (act.type === 'toggleSwitch') {
      if (act.key === 'showInlinePrices') {
        setGlobalShowInlinePrices(!p.showInlinePrices);
        return;
      }
      p[act.key] = !p[act.key];
    }

    rerenderSpecimenHosts(specimen.id);
  }

  function mountSpecimenWindow(host, specimen, themeKey, sizeKey) {
    const sp = getSpecimenState(specimen);
    host.innerHTML = '';
    const win = window.ExaltedRedesign.renderWindow({
      section: sp.section,
      subtab: sp.subtab,
      theme: themeKey,
      accent: specimen.forceAccent || state.redesignAccent,
      size: sizeKey,
      rail: specimen.forceRail !== undefined ? specimen.forceRail : state.redesignRail,
      overlay: sp.overlay,
      interactive: true,
      activeDbEntry: sp.activeDbEntry,
      dbQuery: sp.dbQuery,
      dbFilter: sp.dbFilter,
      proto: sp.proto,
      onAction: (act) => handleSpecimenAction(specimen, act),
    });
    host.appendChild(win);
  }

  function rerenderSpecimenHosts(specimenId) {
    const hosts = state.specimenHosts.get(specimenId) || [];
    for (const entry of hosts) {
      mountSpecimenWindow(entry.host, entry.specimen, entry.themeKey, entry.sizeKey);
    }
    const first = hosts[0];
    if (first && state.mode === 'redesign') {
      const card = board.querySelector(`[data-specimen-id="${specimenId}"]`);
      const dimsEl = card?.querySelector('.exw__dims');
      if (dimsEl) {
        const sp = getSpecimenState(first.specimen);
        dimsEl.textContent =
          (sp.proto?.pricePopupMode || sp.proto?.watchPopupMode) && first.specimen.dims
            ? first.specimen.dims
            : state.sizeMode === 'compact'
              ? '680×520'
              : '760×560';
      }
    }
    requestAnimationFrame(measureCanvasBoard);
  }

  function buildRedesignFrameEl(specimen, themeKey, sizeKey) {
    const wrap = document.createElement('div');
    wrap.className = 'exw__annot-surface';

    const host = document.createElement('div');
    host.className = 'exw__win-host';
    mountSpecimenWindow(host, specimen, themeKey, sizeKey);
    wrap.appendChild(host);

    if (!state.specimenHosts.has(specimen.id)) {
      state.specimenHosts.set(specimen.id, []);
    }
    state.specimenHosts.get(specimen.id).push({ host, specimen, themeKey, sizeKey });

    annotations.attachSurface(wrap, {
      mode: 'redesign',
      specimenId: specimen.id,
      specimenName: specimen.name,
      columnId: specimen.column,
    });

    return wrap;
  }

  function renderBoard() {
    const catalog = getActiveCatalog();
    const { columns, specimens, version } = catalog;
    annotations.clearSurfaces();
    state.specimenHosts.clear();

    versionPill.textContent = `v${version}`;
    const visibleSpecimens = getVisibleSpecimens();
    const totalCount = specimens.length;
    const shownCount = visibleSpecimens.length;
    const unit = state.mode === 'redesign' ? 'interactive views' : 'windows & modals';
    countPill.textContent =
      shownCount === totalCount
        ? `${totalCount} ${unit} · ${columns.length} artboards`
        : `${shownCount} of ${totalCount} matching`;

    // Build jump nav
    columnNav.innerHTML = '';
    const navFrag = document.createDocumentFragment();
    for (const col of columns) {
      const colItems = visibleSpecimens.filter((s) => s.column === col.id);
      if (!colItems.length) continue;
      const a = document.createElement('a');
      a.className = `exw__nav-link${state.activeColId === col.id ? ' is-active' : ''}`;
      a.href = `#${col.id}`;
      a.innerHTML = `<span class="exw__nav-num">${col.num}</span><span>${escapeHtml(col.short)}</span>`;
      a.addEventListener('click', (ev) => {
        ev.preventDefault();
        state.activeColId = col.id;
        window.history.replaceState(null, '', `#${col.id}`);
        panToColumn(col.id, 'smooth');
        updateNavActive();
      });
      navFrag.appendChild(a);
    }
    columnNav.appendChild(navFrag);

    // Build columns & specimens
    board.innerHTML = '';
    if (!visibleSpecimens.length) {
      const empty = document.createElement('div');
      empty.className = 'exw__empty';
      empty.innerHTML = `<h2>No matching views</h2><p>Clear your filter to inspect all ${totalCount} views.</p>`;
      board.appendChild(empty);
      measureCanvasBoard();
      return;
    }

    const boardFrag = document.createDocumentFragment();
    for (const col of columns) {
      const colSpecs = visibleSpecimens.filter((s) => s.column === col.id);
      if (!colSpecs.length) continue;

      const sec = document.createElement('section');
      sec.id = col.id;
      sec.className = 'exw__col';
      sec.dataset.colId = col.id;

      const head = document.createElement('div');
      head.className = 'exw__col-head';
      head.innerHTML = `
        <span class="exw__col-num">${col.num}</span>
        <div class="exw__col-titles">
          <h2 class="exw__col-title">${escapeHtml(col.title)}</h2>
          <p class="exw__col-desc">${escapeHtml(col.description)}</p>
        </div>
        <span class="exw__col-count">${colSpecs.length} ${colSpecs.length === 1 ? 'view' : 'views'}</span>
      `;
      sec.appendChild(head);

      for (const spec of colSpecs) {
        const card = document.createElement('article');
        card.className = 'exw__specimen';
        card.dataset.specimenId = spec.id;

        const primaryTheme = state.themeView === 'light' ? 'light' : 'dark';
        const tagClass = spec.tagTone && spec.tagTone !== 'neutral' ? ` exw__tag--${spec.tagTone}` : '';

        let dimLabel = state.sizeMode === 'compact' ? '680×520' : '760×560';
        if (state.mode === 'current') {
          const pv = pickVariant(spec, primaryTheme, state.sizeMode);
          const hbCount = pv?.hitboxes?.length || 0;
          dimLabel = pv ? `${pv.width}×${pv.height}${hbCount ? ` · ${hbCount} hits` : ''}` : '';
        } else if (spec.dims) {
          const sp = getSpecimenState(spec);
          if (sp.proto?.pricePopupMode || sp.proto?.watchPopupMode) {
            dimLabel = spec.dims;
          }
        }

        const bar = document.createElement('div');
        bar.className = 'exw__label-bar';
        bar.innerHTML = `
          <div class="exw__label-main">
            <span class="exw__comp-name">${escapeHtml(spec.name)}</span>
            <span class="exw__label-dot" aria-hidden="true">·</span>
            <code class="exw__file-path">${escapeHtml(spec.filePath)}</code>
          </div>
          <div class="exw__label-right">
            ${dimLabel ? `<span class="exw__dims">${dimLabel}</span>` : ''}
            ${spec.tag ? `<span class="exw__tag${tagClass}">${escapeHtml(spec.tag)}</span>` : ''}
          </div>
        `;

        const right = bar.querySelector('.exw__label-right');

        if (state.mode === 'current') {
          const inspectBtn = document.createElement('button');
          inspectBtn.type = 'button';
          inspectBtn.className = 'exw__mini-btn';
          inspectBtn.textContent = 'Inspect';
          inspectBtn.addEventListener('click', () => openLightbox(spec.id, primaryTheme, state.sizeMode));
          right.appendChild(inspectBtn);
        } else {
          const resetBtn = document.createElement('button');
          resetBtn.type = 'button';
          resetBtn.className = 'exw__mini-btn';
          resetBtn.textContent = 'Reset view';
          resetBtn.title = 'Restore this specimen to its initial state';
          resetBtn.addEventListener('click', () => {
            const fresh = window.ExaltedRedesign.createSpecimenState(spec);
            fresh.proto.showInlinePrices = state.showInlinePrices;
            state.specimenStates.set(spec.id, fresh);
            rerenderSpecimenHosts(spec.id);
          });
          right.appendChild(resetBtn);
        }

        const copyBtn = document.createElement('button');
        copyBtn.type = 'button';
        copyBtn.className = 'exw__mini-btn';
        copyBtn.textContent = 'Copy ref';
        copyBtn.addEventListener('click', async () => {
          const ref = `${spec.name} · ${spec.filePath}`;
          try {
            await navigator.clipboard.writeText(ref);
            copyBtn.classList.add('is-copied');
            copyBtn.textContent = 'Copied';
            setTimeout(() => {
              copyBtn.classList.remove('is-copied');
              copyBtn.textContent = 'Copy ref';
            }, 1300);
          } catch {
            showToast(ref);
          }
        });
        right.appendChild(copyBtn);

        card.appendChild(bar);

        const stage = document.createElement('div');
        stage.className = state.themeView === 'compare' ? 'exw__stage exw__stage--compare' : 'exw__stage';

        if (state.themeView === 'compare') {
          for (const t of ['dark', 'light']) {
            const cell = document.createElement('div');
            cell.className = 'exw__compare-cell';
            const lbl = document.createElement('span');
            lbl.className = 'exw__compare-label';
            lbl.textContent = t === 'dark' ? 'Dark theme' : 'Light theme';
            cell.appendChild(lbl);
            if (state.mode === 'redesign') {
              cell.appendChild(buildRedesignFrameEl(spec, t, state.sizeMode));
            } else {
              const built = buildCurrentFrameEl(spec, t, state.sizeMode, state.showHitboxes, true);
              if (built) cell.appendChild(built.wrap);
            }
            stage.appendChild(cell);
          }
        } else if (state.mode === 'redesign') {
          stage.appendChild(buildRedesignFrameEl(spec, state.themeView, state.sizeMode));
        } else {
          const built = buildCurrentFrameEl(spec, state.themeView, state.sizeMode, state.showHitboxes, true);
          if (built) stage.appendChild(built.wrap);
        }

        card.appendChild(stage);
        sec.appendChild(card);
      }

      boardFrag.appendChild(sec);
    }

    board.appendChild(boardFrag);
    requestAnimationFrame(measureCanvasBoard);
  }

  function updateNavActive() {
    columnNav.querySelectorAll('.exw__nav-link').forEach((el) => {
      el.classList.toggle('is-active', el.getAttribute('href') === `#${state.activeColId}`);
    });
  }

  function measureCanvasBoard() {
    if (state.layout !== 'canvas') return;
    const w = Math.max(board.scrollWidth, board.offsetWidth, 800);
    const h = Math.max(board.scrollHeight, board.offsetHeight, 640);
    state.boardSize = { w, h };
    applyCanvasTransform();
  }

  function applyCanvasTransform() {
    if (state.layout !== 'canvas') return;
    canvasSizer.style.width = `${state.boardSize.w * state.zoom + CANVAS_PAD * 2}px`;
    canvasSizer.style.height = `${state.boardSize.h * state.zoom + CANVAS_PAD * 2}px`;
    canvasTransform.style.left = `${CANVAS_PAD}px`;
    canvasTransform.style.top = `${CANVAS_PAD}px`;
    canvasTransform.style.transform = state.zoom === 1 ? 'none' : `scale(${state.zoom})`;
    zoomResetBtn.textContent = `${Math.round(state.zoom * 100)}%`;
  }

  function panToColumn(colId, behavior = 'smooth') {
    const target = document.getElementById(colId);
    if (!target) return;
    if (state.layout === 'list') {
      target.scrollIntoView({ behavior, block: 'start' });
      return;
    }
    const left = Math.max(0, target.offsetLeft * state.zoom + CANVAS_PAD - 28);
    const top = Math.max(0, target.offsetTop * state.zoom + CANVAS_PAD - 24);
    canvasViewport.scrollTo({ left, top, behavior });
  }

  function fitCanvasToViewport() {
    if (state.layout !== 'canvas') return;
    measureCanvasBoard();
    const availW = Math.max(320, canvasViewport.clientWidth - CANVAS_PAD * 2);
    state.zoom = clampZoom(Math.min(1, availW / Math.max(state.boardSize.w, 1)));
    applyCanvasTransform();
    requestAnimationFrame(() => {
      canvasViewport.scrollTo({ left: 0, top: 0, behavior: 'smooth' });
    });
  }

  function resetOrigin() {
    state.zoom = 1;
    applyCanvasTransform();
    requestAnimationFrame(() => {
      canvasViewport.scrollTo({ left: 0, top: 0, behavior: 'smooth' });
    });
  }

  /* ---------- Lightbox 1:1 Inspector (Current Cairo PNGs) ---------- */

  function openLightbox(specimenId, themeKey, sizeKey) {
    state.lightbox.open = true;
    state.lightbox.specimenId = specimenId;
    state.lightbox.theme = themeKey === 'light' ? 'light' : 'dark';
    state.lightbox.size = sizeKey || state.sizeMode;
    state.lightbox.hitboxes = state.showHitboxes;
    renderLightbox();
    lightbox.hidden = false;
  }

  function closeLightbox() {
    state.lightbox.open = false;
    lightbox.hidden = true;
    hitboxTip.hidden = true;
  }

  function stepLightbox(delta) {
    const visible = getVisibleSpecimens();
    if (!visible.length) return;
    const idx = visible.findIndex((s) => s.id === state.lightbox.specimenId);
    const nextIdx = (idx + delta + visible.length) % visible.length;
    state.lightbox.specimenId = visible[nextIdx].id;
    renderLightbox();
  }

  function renderLightbox() {
    if (!state.manifest || !state.lightbox.specimenId) return;
    const spec = state.manifest.specimens.find((s) => s.id === state.lightbox.specimenId);
    if (!spec) return;

    const variant = pickVariant(spec, state.lightbox.theme, state.lightbox.size);
    lbTitle.textContent = spec.name;
    lbPath.textContent = spec.filePath;
    lbDims.textContent = variant
      ? `${variant.width}×${variant.height} · ${(variant.hitboxes || []).length} hitboxes`
      : '';
    lbDesc.textContent = spec.description || '';
    lbHitInfo.textContent = state.lightbox.hitboxes
      ? 'Hover any highlighted hitbox to inspect its Rust UiAction'
      : 'Enable Hitboxes to inspect interactive click regions';

    lbThemeBtn.textContent = state.lightbox.theme === 'dark' ? 'Dark' : 'Light';
    const hasCompact = Boolean(spec.variants?.[state.lightbox.theme]?.compact);
    lbSizeBtn.hidden = !hasCompact;
    lbSizeBtn.textContent = state.lightbox.size === 'compact' ? '680×520' : '760×560';
    lbHitboxBtn.classList.toggle('is-on', state.lightbox.hitboxes);

    lbBody.innerHTML = '';
    const built = buildCurrentFrameEl(spec, state.lightbox.theme, state.lightbox.size, state.lightbox.hitboxes, false);
    if (built) {
      built.wrap.style.cursor = 'default';
      if (state.lightbox.hitboxes) {
        built.wrap.querySelector('.exw__hitbox-layer').style.pointerEvents = 'auto';
      }
      lbBody.appendChild(built.wrap);
    }
  }

  /* ---------- Canvas Pan & Zoom ---------- */

  canvasViewport.addEventListener(
    'wheel',
    (ev) => {
      if (state.layout !== 'canvas') return;
      if (ev.ctrlKey || ev.metaKey) {
        ev.preventDefault();
        const oldZ = state.zoom;
        const factor = ev.deltaY < 0 ? 1.09 : 0.91;
        const nextZ = clampZoom(oldZ * factor);
        if (nextZ === oldZ) return;
        const rect = canvasViewport.getBoundingClientRect();
        const px = ev.clientX - rect.left;
        const py = ev.clientY - rect.top;
        const worldX = (canvasViewport.scrollLeft + px - CANVAS_PAD) / oldZ;
        const worldY = (canvasViewport.scrollTop + py - CANVAS_PAD) / oldZ;
        state.zoom = nextZ;
        applyCanvasTransform();
        requestAnimationFrame(() => {
          canvasViewport.scrollLeft = Math.max(0, worldX * nextZ + CANVAS_PAD - px);
          canvasViewport.scrollTop = Math.max(0, worldY * nextZ + CANVAS_PAD - py);
        });
        return;
      }
      if (ev.shiftKey && Math.abs(ev.deltaY) > Math.abs(ev.deltaX)) {
        ev.preventDefault();
        canvasViewport.scrollLeft += ev.deltaY;
      }
    },
    { passive: false },
  );

  canvasViewport.addEventListener('pointerdown', (ev) => {
    if (state.layout !== 'canvas') return;
    const isMiddle = ev.button === 1;
    const isPrimary = ev.button === 0;
    if (!isMiddle && !isPrimary) return;

    if (!isMiddle && !state.spacePanning) {
      if (ev.target.closest('button, a, input, textarea, .exw__annot-surface, .exw__frame-wrap')) {
        return;
      }
    }
    ev.preventDefault();
    state.dragging = true;
    state.panStart = {
      x: ev.clientX,
      y: ev.clientY,
      scrollLeft: canvasViewport.scrollLeft,
      scrollTop: canvasViewport.scrollTop,
    };
    canvasViewport.classList.add('is-dragging');
    canvasViewport.setPointerCapture?.(ev.pointerId);
  });

  canvasViewport.addEventListener('pointermove', (ev) => {
    if (!state.dragging) return;
    canvasViewport.scrollLeft = state.panStart.scrollLeft - (ev.clientX - state.panStart.x);
    canvasViewport.scrollTop = state.panStart.scrollTop - (ev.clientY - state.panStart.y);
  });

  function endPan(ev) {
    if (!state.dragging) return;
    state.dragging = false;
    canvasViewport.classList.remove('is-dragging');
    canvasViewport.releasePointerCapture?.(ev.pointerId);
  }
  canvasViewport.addEventListener('pointerup', endPan);
  canvasViewport.addEventListener('pointercancel', endPan);

  /* ---------- Keyboard Shortcuts ---------- */

  window.addEventListener('keydown', (ev) => {
    const tag = ev.target?.tagName;
    const typing = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';

    if (state.lightbox.open) {
      if (ev.key === 'Escape') closeLightbox();
      else if (ev.key === 'ArrowLeft') stepLightbox(-1);
      else if (ev.key === 'ArrowRight') stepLightbox(1);
      return;
    }

    if (ev.key === 'Escape' && !typing) {
      let closedAny = false;
      state.specimenStates.forEach((sp, id) => {
        if (sp.proto?.liveOverlay) {
          sp.proto.liveOverlay = null;
          rerenderSpecimenHosts(id);
          closedAny = true;
        } else if (sp.proto?.pricePopupMode && !sp.proto?.pricePopupClosed) {
          sp.proto.pricePopupClosed = true;
          rerenderSpecimenHosts(id);
          closedAny = true;
        }
      });
      if (closedAny) return;
    }

    if (ev.key === 'Escape' && !typing && annotations.ctrl.enabled) {
      annotations.setEnabled(false);
      syncDocumentState();
      return;
    }

    if (ev.code === 'Space' && !ev.repeat && !typing && state.layout === 'canvas') {
      ev.preventDefault();
      state.spacePanning = true;
      canvasViewport.classList.add('is-space-pan');
      return;
    }

    if (ev.key === '/' && !typing) {
      ev.preventDefault();
      filterInput.focus();
      filterInput.select();
    } else if (ev.key === 'Escape' && typing && document.activeElement === filterInput) {
      filterInput.value = '';
      state.filterQuery = '';
      filterClear.hidden = true;
      filterInput.blur();
      renderBoard();
    }
  });

  window.addEventListener('keyup', (ev) => {
    if (ev.code === 'Space') {
      state.spacePanning = false;
      canvasViewport.classList.remove('is-space-pan');
    }
  });

  window.addEventListener('blur', () => {
    state.spacePanning = false;
    canvasViewport.classList.remove('is-space-pan');
  });

  /* ---------- Toolbar Event Wiring ---------- */

  document.querySelectorAll('[data-mode-btn]').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.mode = btn.dataset.modeBtn;
      state.activeColId = null;
      syncDocumentState();
      updateToolbarButtons();
      renderBoard();
      resetOrigin();
    });
  });

  document.querySelectorAll('[data-theme-btn]').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.themeView = btn.dataset.themeBtn;
      syncDocumentState();
      updateToolbarButtons();
      renderBoard();
    });
  });

  document.querySelectorAll('[data-size-btn]').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.sizeMode = btn.dataset.sizeBtn;
      syncDocumentState();
      updateToolbarButtons();
      renderBoard();
    });
  });

  document.querySelectorAll('[data-scope-btn]').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.scope = btn.dataset.scopeBtn;
      updateToolbarButtons();
      renderBoard();
    });
  });

  document.querySelectorAll('[data-layout-btn]').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.layout = btn.dataset.layoutBtn;
      syncDocumentState();
      updateToolbarButtons();
      requestAnimationFrame(measureCanvasBoard);
    });
  });

  document.querySelectorAll('[data-rail-btn]').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.redesignRail = btn.dataset.railBtn === 'rail';
      updateToolbarButtons();
      renderBoard();
    });
  });

  if (inlinePricesToggle) {
    inlinePricesToggle.addEventListener('click', () => {
      setGlobalShowInlinePrices(!state.showInlinePrices);
    });
  }

  hitboxToggle.addEventListener('click', () => {
    state.showHitboxes = !state.showHitboxes;
    syncDocumentState();
    renderBoard();
  });

  annotateToggle.addEventListener('click', () => {
    annotations.setEnabled(!annotations.ctrl.enabled);
    syncDocumentState();
  });

  annotateDoneBtn.addEventListener('click', () => {
    annotations.setEnabled(false);
    syncDocumentState();
  });

  document.querySelectorAll('[data-annot-tool]').forEach((btn) => {
    btn.addEventListener('click', () => {
      annotations.setTool(btn.dataset.annotTool);
      document.querySelectorAll('[data-annot-tool]').forEach((b) => {
        b.classList.toggle('is-on', b.dataset.annotTool === btn.dataset.annotTool);
      });
    });
  });

  filterInput.addEventListener('input', () => {
    state.filterQuery = filterInput.value;
    filterClear.hidden = !state.filterQuery;
    renderBoard();
  });

  filterClear.addEventListener('click', () => {
    filterInput.value = '';
    state.filterQuery = '';
    filterClear.hidden = true;
    filterInput.focus();
    renderBoard();
  });

  zoomOutBtn.addEventListener('click', () => {
    state.zoom = clampZoom(state.zoom - 0.15);
    applyCanvasTransform();
  });
  zoomInBtn.addEventListener('click', () => {
    state.zoom = clampZoom(state.zoom + 0.15);
    applyCanvasTransform();
  });
  zoomResetBtn.addEventListener('click', () => {
    state.zoom = 1;
    applyCanvasTransform();
  });
  zoomFitBtn.addEventListener('click', fitCanvasToViewport);
  originBtn.addEventListener('click', resetOrigin);

  // Lightbox controls
  lbClose.addEventListener('click', closeLightbox);
  lightbox.addEventListener('mousedown', (ev) => {
    if (ev.target === lightbox) closeLightbox();
  });
  lbPrev.addEventListener('click', () => stepLightbox(-1));
  lbNext.addEventListener('click', () => stepLightbox(1));
  lbThemeBtn.addEventListener('click', () => {
    state.lightbox.theme = state.lightbox.theme === 'dark' ? 'light' : 'dark';
    renderLightbox();
  });
  lbSizeBtn.addEventListener('click', () => {
    state.lightbox.size = state.lightbox.size === 'std' ? 'compact' : 'std';
    renderLightbox();
  });
  lbHitboxBtn.addEventListener('click', () => {
    state.lightbox.hitboxes = !state.lightbox.hitboxes;
    renderLightbox();
  });

  // Live Rust re-render trigger
  rerenderBtn.addEventListener('click', async () => {
    rerenderBtn.disabled = true;
    rerenderBtn.classList.add('is-busy');
    rerenderLabel.textContent = 'Rendering…';
    try {
      const res = await fetch('/api/rerender', { method: 'POST' });
      const data = await res.json();
      if (!res.ok || !data.ok) {
        throw new Error(data.error || `HTTP ${res.status}`);
      }
      state.manifest = data.manifest;
      state.cacheBust = Date.now();
      renderBoard();
      if (state.lightbox.open) renderLightbox();
      showToast(`Re-rendered ${data.manifest.specimens.length} windows from Rust in ${(data.elapsedMs / 1000).toFixed(1)}s`);
    } catch (err) {
      showToast(`Re-render failed: ${err.message}`);
    } finally {
      rerenderBtn.disabled = false;
      rerenderBtn.classList.remove('is-busy');
      rerenderLabel.textContent = 'Re-render';
    }
  });

  window.addEventListener('resize', () => {
    updateSlidingSegs();
    measureCanvasBoard();
  });

  if (typeof ResizeObserver !== 'undefined') {
    const ro = new ResizeObserver(() => measureCanvasBoard());
    ro.observe(board);
  }

  async function init() {
    buildAccentDots();
    applyUrlParams();
    syncDocumentState();
    updateToolbarButtons();
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(() => {
        updateSlidingSegs();
        measureCanvasBoard();
      });
    }

    try {
      const res = await fetch('/api/manifest', { cache: 'no-store' });
      if (res.ok) state.manifest = await res.json();
    } catch {
      /* Interactive Workbench works standalone even without Cairo PNG renders */
    }

    renderBoard();
    await annotations.load();

    const hash = window.location.hash.replace(/^#/, '');
    if (hash) {
      state.activeColId = hash;
      updateNavActive();
      requestAnimationFrame(() => panToColumn(hash, 'auto'));
    }
  }

  init();
})();
