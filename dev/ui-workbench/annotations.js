(() => {
  'use strict';

  /* =========================================================================
   * Exalted-UI Workbench Visual Review Annotations
   * Supports:
   *   - Click-to-Pin exact elements (captures `data-el` or Rust HitBox action)
   *   - Click-and-Drag to draw freehand Circles/Loops around any UI area
   *   - Server-side persistence (`dev/ui-workbench/annotations.json`)
   *   - Slide-over Comments Drawer with Jump-to-spot, Edit, Resolve & Delete
   * ========================================================================= */

  const SVG_NS = 'http://www.w3.org/2000/svg';

  function createAnnotationsController(hooks) {
    const drawer = document.getElementById('commentsDrawer');
    const drawerList = document.getElementById('commentsList');
    const drawerCount = document.getElementById('commentsDrawerCount');
    const drawerClose = document.getElementById('commentsDrawerClose');
    const commentsBtn = document.getElementById('commentsBtn');
    const commentsBadge = document.getElementById('commentsBadge');
    const copyAllBtn = document.getElementById('copyCommentsBtn');
    const clearResolvedBtn = document.getElementById('clearResolvedBtn');
    const composer = document.getElementById('commentComposer');
    const composerTarget = document.getElementById('composerTarget');
    const composerKind = document.getElementById('composerKind');
    const composerInput = document.getElementById('composerInput');
    const composerSave = document.getElementById('composerSave');
    const composerCancel = document.getElementById('composerCancel');

    const ctrl = {
      enabled: false,
      tool: 'auto', // 'auto' (click=pin, drag=circle) | 'pin' | 'circle'
      drawerOpen: false,
      drawerFilter: 'open', // 'open' | 'resolved' | 'all'
      store: { version: 1, nextNumber: 1, updatedAt: null, items: [] },
      activeId: null,
      pendingDraft: null, // { surfaceEl, meta, kind, geometry, targetElement, clientX, clientY }
      surfaces: new Map(), // specimenId -> Set<{ el, meta, hitboxes }>
    };

    function escapeHtml(s) {
      return String(s || '')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;');
    }

    async function load() {
      try {
        const res = await fetch('/api/annotations', { cache: 'no-store' });
        if (res.ok) {
          ctrl.store = await res.json();
        }
      } catch {
        /* ignore offline */
      }
      refreshAll();
    }

    function openCount() {
      return ctrl.store.items.filter((i) => i.status !== 'resolved').length;
    }

    function updateBadge() {
      const open = openCount();
      const total = ctrl.store.items.length;
      commentsBadge.textContent = String(open);
      commentsBadge.hidden = open === 0;
      drawerCount.textContent = `${open} open · ${total} total`;
    }

    function clearSurfaces() {
      ctrl.surfaces.clear();
    }

    function detectTargetAt(surfaceEl, clientX, clientY, hitboxes, rect) {
      // 1. Check semantic `data-el` inside Redesign Mock-up DOM
      const layer = surfaceEl.querySelector('.exw__annot-layer');
      const prevPtr = layer ? layer.style.pointerEvents : '';
      if (layer) layer.style.pointerEvents = 'none';
      const stack = document.elementsFromPoint(clientX, clientY);
      if (layer) layer.style.pointerEvents = prevPtr;

      for (const el of stack) {
        if (!surfaceEl.contains(el)) continue;
        const tagged = el.closest('[data-el]');
        if (tagged && surfaceEl.contains(tagged)) {
          return tagged.dataset.el;
        }
      }

      // 2. Check Rust Cairo HitBox list on Current v0.0.14 PNGs
      if (Array.isArray(hitboxes) && hitboxes.length && rect.width > 0 && rect.height > 0) {
        const img = surfaceEl.querySelector('.exw__frame-img');
        const natW = img?.naturalWidth || img?.width || rect.width;
        const natH = img?.naturalHeight || img?.height || rect.height;
        const px = ((clientX - rect.left) / rect.width) * natW;
        const py = ((clientY - rect.top) / rect.height) * natH;
        for (let i = hitboxes.length - 1; i >= 0; i -= 1) {
          const hb = hitboxes[i];
          if (px >= hb.x && px <= hb.x + hb.w && py >= hb.y && py <= hb.y + hb.h) {
            return `HitBox: ${hb.action}`;
          }
        }
      }

      return 'General window area';
    }

    function detectTargetsInBox(surfaceEl, minX, minY, maxX, maxY, hitboxes, rect) {
      const found = new Set();
      // Sample 5 points (center + 4 quadrants) to collect semantic targets inside the circle
      const pts = [
        [(minX + maxX) / 2, (minY + maxY) / 2],
        [minX + (maxX - minX) * 0.25, minY + (maxY - minY) * 0.25],
        [minX + (maxX - minX) * 0.75, minY + (maxY - minY) * 0.25],
        [minX + (maxX - minX) * 0.25, minY + (maxY - minY) * 0.75],
        [minX + (maxX - minX) * 0.75, minY + (maxY - minY) * 0.75],
      ];
      for (const [px, py] of pts) {
        const cx = rect.left + (px / 100) * rect.width;
        const cy = rect.top + (py / 100) * rect.height;
        const t = detectTargetAt(surfaceEl, cx, cy, hitboxes, rect);
        if (t && t !== 'General window area' && !t.startsWith('Window (')) {
          found.add(t);
        }
      }
      if (!found.size) {
        const cx = rect.left + (((minX + maxX) / 2) / 100) * rect.width;
        const cy = rect.top + (((minY + maxY) / 2) / 100) * rect.height;
        return detectTargetAt(surfaceEl, cx, cy, hitboxes, rect);
      }
      return Array.from(found).slice(0, 3).join(' + ');
    }

    function pointsToSvgPath(pts) {
      if (!pts || pts.length < 2) return '';
      const d = [`M ${pts[0][0].toFixed(2)} ${pts[0][1].toFixed(2)}`];
      for (let i = 1; i < pts.length; i += 1) {
        d.push(`L ${pts[i][0].toFixed(2)} ${pts[i][1].toFixed(2)}`);
      }
      if (pts.length >= 6) d.push('Z');
      return d.join(' ');
    }

    function attachSurface(surfaceEl, meta, hitboxes = []) {
      surfaceEl.dataset.annotSurface = meta.specimenId;
      let layer = surfaceEl.querySelector('.exw__annot-layer');
      if (!layer) {
        layer = document.createElement('div');
        layer.className = 'exw__annot-layer';
        const svgEl = document.createElementNS(SVG_NS, 'svg');
        svgEl.setAttribute('class', 'exw__annot-svg');
        svgEl.setAttribute('viewBox', '0 0 100 100');
        svgEl.setAttribute('preserveAspectRatio', 'none');
        layer.appendChild(svgEl);
        const markersEl = document.createElement('div');
        markersEl.className = 'exw__annot-markers';
        layer.appendChild(markersEl);
        surfaceEl.appendChild(layer);
      }

      if (!ctrl.surfaces.has(meta.specimenId)) {
        ctrl.surfaces.set(meta.specimenId, new Set());
      }
      const entry = { el: surfaceEl, layer, meta, hitboxes };
      ctrl.surfaces.get(meta.specimenId).add(entry);

      // Wire pointer interactions for Pinning & Circling
      let drawing = null;

      layer.addEventListener('pointerdown', (ev) => {
        if (!ctrl.enabled || ev.button !== 0) return;
        if (ev.target.closest('.exw__annot-badge')) return;
        ev.preventDefault();
        ev.stopPropagation();

        const rect = surfaceEl.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return;
        const xPct = Math.max(0, Math.min(100, ((ev.clientX - rect.left) / rect.width) * 100));
        const yPct = Math.max(0, Math.min(100, ((ev.clientY - rect.top) / rect.height) * 100));

        const svgEl = layer.querySelector('.exw__annot-svg');
        const livePath = document.createElementNS(SVG_NS, 'path');
        livePath.setAttribute('class', 'exw__annot-live-path');
        svgEl.appendChild(livePath);

        drawing = {
          pointerId: ev.pointerId,
          startClientX: ev.clientX,
          startClientY: ev.clientY,
          rect,
          points: [[xPct, yPct]],
          livePath,
          maxDistPx: 0,
        };
        layer.setPointerCapture?.(ev.pointerId);
      });

      layer.addEventListener('pointermove', (ev) => {
        if (!drawing) return;
        ev.preventDefault();
        const dx = ev.clientX - drawing.startClientX;
        const dy = ev.clientY - drawing.startClientY;
        const dist = Math.hypot(dx, dy);
        if (dist > drawing.maxDistPx) drawing.maxDistPx = dist;

        const { rect } = drawing;
        const xPct = Math.max(0, Math.min(100, ((ev.clientX - rect.left) / rect.width) * 100));
        const yPct = Math.max(0, Math.min(100, ((ev.clientY - rect.top) / rect.height) * 100));
        const last = drawing.points[drawing.points.length - 1];
        if (Math.hypot(xPct - last[0], yPct - last[1]) >= 0.6) {
          drawing.points.push([xPct, yPct]);
          if (ctrl.tool !== 'pin' && drawing.maxDistPx >= 10) {
            drawing.livePath.setAttribute('d', pointsToSvgPath(drawing.points));
          }
        }
      });

      const finishDraw = (ev) => {
        if (!drawing) return;
        const d = drawing;
        drawing = null;
        layer.releasePointerCapture?.(d.pointerId);
        d.livePath.remove();

        const isCircle =
          ctrl.tool === 'circle'
            ? d.maxDistPx >= 8
            : ctrl.tool === 'pin'
              ? false
              : d.maxDistPx >= 14;

        let kind = 'pin';
        let geometry;
        let targetElement;

        if (isCircle && d.points.length >= 3) {
          kind = 'circle';
          const xs = d.points.map((p) => p[0]);
          const ys = d.points.map((p) => p[1]);
          const minX = Math.min(...xs);
          const maxX = Math.max(...xs);
          const minY = Math.min(...ys);
          const maxY = Math.max(...ys);
          // Thin points to <= 48 vertices for clean JSON storage
          const step = Math.max(1, Math.floor(d.points.length / 44));
          const compactPts = [];
          for (let i = 0; i < d.points.length; i += step) {
            compactPts.push([
              Math.round(d.points[i][0] * 10) / 10,
              Math.round(d.points[i][1] * 10) / 10,
            ]);
          }
          geometry = {
            xPct: Math.round(minX * 10) / 10,
            yPct: Math.round(minY * 10) / 10,
            wPct: Math.round((maxX - minX) * 10) / 10,
            hPct: Math.round((maxY - minY) * 10) / 10,
            points: compactPts,
          };
          targetElement = detectTargetsInBox(surfaceEl, minX, minY, maxX, maxY, hitboxes, d.rect);
        } else {
          const [xPct, yPct] = d.points[0];
          geometry = {
            xPct: Math.round(xPct * 10) / 10,
            yPct: Math.round(yPct * 10) / 10,
          };
          targetElement = detectTargetAt(surfaceEl, d.startClientX, d.startClientY, hitboxes, d.rect);
        }

        openComposer({
          surfaceEl,
          meta,
          kind,
          geometry,
          targetElement,
          clientX: ev.clientX,
          clientY: ev.clientY,
        });
      };

      layer.addEventListener('pointerup', finishDraw);
      layer.addEventListener('pointercancel', () => {
        if (drawing) {
          drawing.livePath.remove();
          drawing = null;
        }
      });

      renderSurfaceAnnotations(entry);
    }

    function renderSurfaceAnnotations(entry) {
      const { layer, meta } = entry;
      const svgEl = layer.querySelector('.exw__annot-svg');
      const markersEl = layer.querySelector('.exw__annot-markers');
      svgEl.innerHTML = '';
      markersEl.innerHTML = '';

      const showResolved = ctrl.drawerOpen && ctrl.drawerFilter !== 'open';
      const items = ctrl.store.items.filter(
        (it) =>
          it.specimenId === meta.specimenId &&
          it.mode === meta.mode &&
          (showResolved || it.status !== 'resolved'),
      );

      // Also draw pending draft outline while composer is open
      const drafts = [];
      if (ctrl.pendingDraft && ctrl.pendingDraft.meta.specimenId === meta.specimenId && ctrl.pendingDraft.surfaceEl === entry.el) {
        drafts.push({
          id: '__draft__',
          number: '+',
          kind: ctrl.pendingDraft.kind,
          geometry: ctrl.pendingDraft.geometry,
          status: 'draft',
          comment: '',
        });
      }

      for (const it of [...items, ...drafts]) {
        const isResolved = it.status === 'resolved';
        const isDraft = it.status === 'draft';
        const isActive = it.id === ctrl.activeId;
        const g = it.geometry || {};

        if (it.kind === 'circle') {
          if (Array.isArray(g.points) && g.points.length >= 3) {
            const path = document.createElementNS(SVG_NS, 'path');
            path.setAttribute('d', pointsToSvgPath(g.points));
            path.setAttribute(
              'class',
              `exw__annot-circle${isResolved ? ' is-resolved' : ''}${isDraft ? ' is-draft' : ''}${isActive ? ' is-active' : ''}`,
            );
            svgEl.appendChild(path);
          } else if (g.wPct && g.hPct) {
            const ell = document.createElementNS(SVG_NS, 'ellipse');
            ell.setAttribute('cx', String((g.xPct || 0) + g.wPct / 2));
            ell.setAttribute('cy', String((g.yPct || 0) + g.hPct / 2));
            ell.setAttribute('rx', String(g.wPct / 2));
            ell.setAttribute('ry', String(g.hPct / 2));
            ell.setAttribute(
              'class',
              `exw__annot-circle${isResolved ? ' is-resolved' : ''}${isDraft ? ' is-draft' : ''}${isActive ? ' is-active' : ''}`,
            );
            svgEl.appendChild(ell);
          }
        }

        const badge = document.createElement('button');
        badge.type = 'button';
        badge.className = `exw__annot-badge${isResolved ? ' is-resolved' : ''}${isDraft ? ' is-draft' : ''}${isActive ? ' is-active' : ''}`;
        badge.textContent = String(it.number);
        const bx = it.kind === 'circle' ? Math.min(98, (g.xPct || 0) + (g.wPct || 0)) : (g.xPct || 0);
        const by = g.yPct || 0;
        badge.style.left = `${bx}%`;
        badge.style.top = `${by}%`;
        if (!isDraft) {
          badge.title = `#${it.number} (${it.targetElement || it.kind}): ${it.comment}`;
          badge.addEventListener('click', (ev) => {
            ev.stopPropagation();
            ctrl.activeId = it.id;
            setDrawerOpen(true);
            refreshAll();
            scrollDrawerTo(it.id);
          });
        }
        markersEl.appendChild(badge);
      }
    }

    function refreshSurfaces() {
      for (const set of ctrl.surfaces.values()) {
        for (const entry of set) {
          renderSurfaceAnnotations(entry);
        }
      }
    }

    function openComposer(draft) {
      ctrl.pendingDraft = draft;
      refreshSurfaces();

      composerKind.textContent = draft.kind === 'circle' ? 'Circled area' : 'Pinned element';
      composerTarget.textContent = `${draft.meta.specimenName} · ${draft.targetElement}`;
      composerInput.value = '';
      composer.hidden = false;

      const cw = 320;
      const ch = 180;
      const left = Math.min(window.innerWidth - cw - 12, Math.max(12, draft.clientX + 14));
      const top = Math.min(window.innerHeight - ch - 12, Math.max(12, draft.clientY - 24));
      composer.style.left = `${left}px`;
      composer.style.top = `${top}px`;

      requestAnimationFrame(() => composerInput.focus());
    }

    function closeComposer() {
      ctrl.pendingDraft = null;
      composer.hidden = true;
      refreshSurfaces();
    }

    async function saveDraft() {
      if (!ctrl.pendingDraft) return;
      const text = composerInput.value.trim();
      if (!text) {
        composerInput.focus();
        return;
      }
      const d = ctrl.pendingDraft;
      composerSave.disabled = true;
      try {
        const res = await fetch('/api/annotations', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            mode: d.meta.mode,
            specimenId: d.meta.specimenId,
            specimenName: d.meta.specimenName,
            columnId: d.meta.columnId,
            kind: d.kind,
            geometry: d.geometry,
            targetElement: d.targetElement,
            context: hooks.getContext(),
            comment: text,
          }),
        });
        const data = await res.json();
        if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
        ctrl.store = data.store;
        ctrl.activeId = data.item.id;
        closeComposer();
        refreshAll();
        hooks.toast(`Saved comment #${data.item.number} on ${d.targetElement}`);
      } catch (err) {
        hooks.toast(`Could not save comment: ${err.message}`);
      } finally {
        composerSave.disabled = false;
      }
    }

    async function patchAnnotation(id, payload) {
      try {
        const res = await fetch(`/api/annotations/${encodeURIComponent(id)}`, {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(payload),
        });
        const data = await res.json();
        if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
        ctrl.store = data.store;
        refreshAll();
      } catch (err) {
        hooks.toast(`Update failed: ${err.message}`);
      }
    }

    async function deleteAnnotation(id) {
      try {
        const res = await fetch(`/api/annotations/${encodeURIComponent(id)}`, { method: 'DELETE' });
        const data = await res.json();
        if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
        ctrl.store = data.store;
        if (ctrl.activeId === id) ctrl.activeId = null;
        refreshAll();
      } catch (err) {
        hooks.toast(`Delete failed: ${err.message}`);
      }
    }

    function scrollDrawerTo(id) {
      requestAnimationFrame(() => {
        const el = drawerList.querySelector(`[data-ann-id="${id}"]`);
        el?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
      });
    }

    function renderDrawer() {
      const filtered = ctrl.store.items.filter((it) => {
        if (ctrl.drawerFilter === 'open') return it.status !== 'resolved';
        if (ctrl.drawerFilter === 'resolved') return it.status === 'resolved';
        return true;
      });

      drawerList.innerHTML = '';
      if (!filtered.length) {
        drawerList.innerHTML = `
          <div class="exw__drawer-empty">
            <strong>No ${ctrl.drawerFilter === 'all' ? '' : `${ctrl.drawerFilter} `}comments yet</strong>
            <p>Turn on <strong>Comment</strong> in the top toolbar, then click any element to pin it or drag to circle an area and leave your modification note.</p>
          </div>
        `;
        return;
      }

      const frag = document.createDocumentFragment();
      for (const it of filtered) {
        const card = document.createElement('article');
        card.className = `exw__ann-card${it.id === ctrl.activeId ? ' is-active' : ''}${it.status === 'resolved' ? ' is-resolved' : ''}`;
        card.dataset.annId = it.id;

        const ctx = it.context || {};
        const ctxBits = [
          it.mode === 'redesign' ? 'Redesign' : 'v0.0.14',
          ctx.theme,
          ctx.style,
          ctx.accent,
          ctx.size === 'compact' ? '680×520' : '760×560',
        ].filter(Boolean);

        card.innerHTML = `
          <div class="exw__ann-head">
            <span class="exw__ann-num">${it.number}</span>
            <div class="exw__ann-title">
              <strong>${escapeHtml(it.specimenName || it.specimenId)}</strong>
              <span class="exw__ann-target">${escapeHtml(it.targetElement || 'Window area')}</span>
            </div>
            <span class="exw__tag${it.kind === 'circle' ? ' exw__tag--orange' : ' exw__tag--info'}">${it.kind === 'circle' ? 'Circle' : 'Pin'}</span>
          </div>
          <p class="exw__ann-text">${escapeHtml(it.comment)}</p>
          <div class="exw__ann-meta">
            <span>${escapeHtml(ctxBits.join(' · '))}</span>
            <span>${escapeHtml(it.createdAt || '')}</span>
          </div>
          <div class="exw__ann-actions">
            <button type="button" class="exw__mini-btn" data-act="jump">Jump</button>
            <button type="button" class="exw__mini-btn" data-act="toggle">${it.status === 'resolved' ? 'Reopen' : 'Resolve'}</button>
            <button type="button" class="exw__mini-btn" data-act="edit">Edit</button>
            <button type="button" class="exw__mini-btn" data-act="delete">Delete</button>
          </div>
        `;

        card.querySelector('[data-act="jump"]').addEventListener('click', () => {
          ctrl.activeId = it.id;
          hooks.jumpToAnnotation(it);
          refreshAll();
        });
        card.querySelector('[data-act="toggle"]').addEventListener('click', () => {
          patchAnnotation(it.id, { status: it.status === 'resolved' ? 'open' : 'resolved' });
        });
        card.querySelector('[data-act="edit"]').addEventListener('click', () => {
          const next = window.prompt(`Edit comment #${it.number}:`, it.comment);
          if (next !== null && next.trim()) {
            patchAnnotation(it.id, { comment: next.trim() });
          }
        });
        card.querySelector('[data-act="delete"]').addEventListener('click', () => {
          deleteAnnotation(it.id);
        });

        frag.appendChild(card);
      }
      drawerList.appendChild(frag);
    }

    function setDrawerOpen(open) {
      ctrl.drawerOpen = open;
      drawer.hidden = !open;
      commentsBtn.classList.toggle('is-on', open);
      commentsBtn.setAttribute('aria-pressed', String(open));
      refreshSurfaces();
    }

    function setEnabled(on) {
      ctrl.enabled = on;
      document.getElementById('app').classList.toggle('is-annotating', on);
      if (!on) closeComposer();
    }

    function setTool(tool) {
      ctrl.tool = tool;
    }

    function refreshAll() {
      updateBadge();
      refreshSurfaces();
      renderDrawer();
    }

    // Wire drawer & composer controls
    commentsBtn.addEventListener('click', () => setDrawerOpen(!ctrl.drawerOpen));
    drawerClose.addEventListener('click', () => setDrawerOpen(false));
    composerCancel.addEventListener('click', closeComposer);
    composerSave.addEventListener('click', saveDraft);
    composerInput.addEventListener('keydown', (ev) => {
      if (ev.key === 'Escape') {
        ev.preventDefault();
        closeComposer();
      } else if (ev.key === 'Enter' && (ev.ctrlKey || ev.metaKey || !ev.shiftKey)) {
        ev.preventDefault();
        saveDraft();
      }
    });

    drawer.querySelectorAll('[data-drawer-filter]').forEach((btn) => {
      btn.addEventListener('click', () => {
        ctrl.drawerFilter = btn.dataset.drawerFilter;
        drawer.querySelectorAll('[data-drawer-filter]').forEach((b) => {
          b.classList.toggle('is-on', b.dataset.drawerFilter === ctrl.drawerFilter);
        });
        renderDrawer();
        refreshSurfaces();
      });
    });

    copyAllBtn.addEventListener('click', async () => {
      const open = ctrl.store.items.filter((i) => i.status !== 'resolved');
      if (!open.length) {
        hooks.toast('No open comments to copy');
        return;
      }
      const lines = open.map((i) => {
        const pos =
          i.kind === 'circle'
            ? `Circle (${i.geometry.xPct}%, ${i.geometry.yPct}% · ${i.geometry.wPct}%×${i.geometry.hPct}%)`
            : `Pin (${i.geometry.xPct}%, ${i.geometry.yPct}%)`;
        return `#${i.number} [${i.specimenName} · ${i.targetElement}] (${pos}): ${i.comment}`;
      });
      try {
        await navigator.clipboard.writeText(lines.join('\n'));
        hooks.toast(`Copied ${open.length} open comments`);
      } catch {
        hooks.toast('Clipboard unavailable');
      }
    });

    clearResolvedBtn.addEventListener('click', async () => {
      try {
        const res = await fetch('/api/annotations?status=resolved', { method: 'DELETE' });
        const data = await res.json();
        if (res.ok) {
          ctrl.store = data.store;
          refreshAll();
          hooks.toast('Cleared resolved comments');
        }
      } catch {
        /* ignore */
      }
    });

    return {
      ctrl,
      load,
      clearSurfaces,
      attachSurface,
      setEnabled,
      setTool,
      setDrawerOpen,
      refreshAll,
      closeComposer,
    };
  }

  window.ExaltedAnnotations = { create: createAnnotationsController };
})();
