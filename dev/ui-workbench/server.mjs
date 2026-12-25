#!/usr/bin/env node
/**
 * Exalted-UI Live UI Workbench Server (dev-only)
 * Serves:
 *   - All real Cairo/Pango rendered v0.0.14 windows & modals
 *   - Interactive Steelmoth-inspired Redesign Mock-up & all-screens artboards
 *   - Persistent Click-to-Pin & Drag-to-Circle design review annotations
 *
 * Usage:
 *   PORT=4320 node dev/ui-workbench/server.mjs
 */

import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn } from 'node:child_process';
import crypto from 'node:crypto';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..', '..');
const RENDERS_DIR = path.join(__dirname, 'renders');
const FONTS_DIR = path.join(__dirname, 'fonts');
const ASSETS_DIR = path.join(REPO_ROOT, 'assets');
const ANNOTATIONS_FILE = path.join(__dirname, 'annotations.json');

const HOST = process.env.HOST || '127.0.0.1';
const PORT = Number(process.env.PORT || 4320);

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
  '.svg': 'image/svg+xml',
  '.woff2': 'font/woff2',
  '.txt': 'text/plain; charset=utf-8',
};

const STATIC_FILES = new Map([
  ['/', 'index.html'],
  ['/workbench', 'index.html'],
  ['/workbench/', 'index.html'],
  ['/workbench.css', 'workbench.css'],
  ['/workbench.js', 'workbench.js'],
  ['/redesign.css', 'redesign.css'],
  ['/redesign.js', 'redesign.js'],
  ['/annotations.js', 'annotations.js'],
]);

let activeRender = null;

function formatAwstNow() {
  const d = new Date(Date.now() + 8 * 60 * 60 * 1000);
  const pad = (n) => String(n).padStart(2, '0');
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:${pad(d.getUTCSeconds())} AWST`;
}

function readAnnotationsStore() {
  try {
    if (!fs.existsSync(ANNOTATIONS_FILE)) {
      return { version: 1, nextNumber: 1, updatedAt: null, items: [] };
    }
    const raw = JSON.parse(fs.readFileSync(ANNOTATIONS_FILE, 'utf8'));
    const items = Array.isArray(raw.items) ? raw.items : [];
    const maxNum = items.reduce((m, it) => Math.max(m, Number(it.number) || 0), 0);
    return {
      version: 1,
      nextNumber: Math.max(Number(raw.nextNumber) || 1, maxNum + 1),
      updatedAt: raw.updatedAt || null,
      items,
    };
  } catch {
    return { version: 1, nextNumber: 1, updatedAt: null, items: [] };
  }
}

function writeAnnotationsStore(store) {
  store.updatedAt = formatAwstNow();
  const tmp = `${ANNOTATIONS_FILE}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(store, null, 2), 'utf8');
  fs.renameSync(tmp, ANNOTATIONS_FILE);
  return store;
}

function readJsonBody(req, maxBytes = 256 * 1024) {
  return new Promise((resolve, reject) => {
    let size = 0;
    const chunks = [];
    req.on('data', (chunk) => {
      size += chunk.length;
      if (size > maxBytes) {
        reject(new Error('Request body too large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => {
      try {
        const text = Buffer.concat(chunks).toString('utf8').trim();
        resolve(text ? JSON.parse(text) : {});
      } catch {
        reject(new Error('Invalid JSON body'));
      }
    });
    req.on('error', reject);
  });
}

function sendJson(res, status, data) {
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
  });
  res.end(JSON.stringify(data));
}

function runRustExport() {
  if (activeRender) return activeRender;
  const started = Date.now();
  fs.mkdirSync(RENDERS_DIR, { recursive: true });

  activeRender = new Promise((resolve, reject) => {
    const child = spawn(
      'cargo',
      [
        'test',
        '--locked',
        '--',
        '--ignored',
        '--nocapture',
        'export_ui_workbench_gallery',
      ],
      {
        cwd: REPO_ROOT,
        env: {
          ...process.env,
          EXALTED_UI_WORKBENCH_DIR: RENDERS_DIR,
          EXALTED_UI_LOAD_REAL_ICONS: process.env.EXALTED_UI_LOAD_REAL_ICONS ?? '1',
        },
        stdio: ['ignore', 'pipe', 'pipe'],
      },
    );

    let out = '';
    let err = '';
    child.stdout.on('data', (chunk) => {
      out += chunk.toString();
    });
    child.stderr.on('data', (chunk) => {
      err += chunk.toString();
    });
    child.on('error', (e) => {
      activeRender = null;
      reject(e);
    });
    child.on('close', (code) => {
      activeRender = null;
      if (code !== 0) {
        const tail = (err || out).trim().slice(-600);
        reject(new Error(`cargo export exited with code ${code}: ${tail}`));
        return;
      }
      try {
        const manifestPath = path.join(RENDERS_DIR, 'manifest.json');
        const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
        resolve({ ok: true, elapsedMs: Date.now() - started, manifest });
      } catch (parseErr) {
        reject(parseErr);
      }
    });
  });

  return activeRender;
}

function sendFile(res, filePath, cacheControl = 'no-store') {
  if (!fs.existsSync(filePath) || !fs.statSync(filePath).isFile()) {
    res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('Not found');
    return;
  }
  const ext = path.extname(filePath).toLowerCase();
  res.writeHead(200, {
    'Content-Type': MIME[ext] || 'application/octet-stream',
    'Cache-Control': cacheControl,
  });
  fs.createReadStream(filePath).pipe(res);
}

function safeJoin(rootDir, relPath) {
  const cleaned = decodeURIComponent(relPath).replace(/^\/+/, '');
  const resolved = path.resolve(rootDir, cleaned);
  if (!resolved.startsWith(rootDir + path.sep) && resolved !== rootDir) {
    return null;
  }
  return resolved;
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url || '/', `http://${req.headers.host || `${HOST}:${PORT}`}`);
  const pathname = url.pathname;

  if (req.method === 'GET' && STATIC_FILES.has(pathname)) {
    sendFile(res, path.join(__dirname, STATIC_FILES.get(pathname)));
    return;
  }
  if (req.method === 'GET' && pathname.startsWith('/assets/')) {
    const fp = safeJoin(ASSETS_DIR, pathname.slice('/assets/'.length));
    if (!fp) {
      res.writeHead(400);
      res.end('Bad path');
      return;
    }
    sendFile(res, fp, 'public, max-age=3600');
    return;
  }
  if (req.method === 'GET' && pathname.startsWith('/fonts/')) {
    const fp = safeJoin(FONTS_DIR, pathname.slice('/fonts/'.length));
    if (!fp) {
      res.writeHead(400);
      res.end('Bad path');
      return;
    }
    sendFile(res, fp, 'public, max-age=86400');
    return;
  }
  if (req.method === 'GET' && pathname.startsWith('/renders/')) {
    const fp = safeJoin(RENDERS_DIR, pathname.slice('/renders/'.length));
    if (!fp) {
      res.writeHead(400);
      res.end('Bad path');
      return;
    }
    sendFile(res, fp, 'no-store');
    return;
  }
  if (req.method === 'GET' && pathname === '/api/manifest') {
    const manifestPath = path.join(RENDERS_DIR, 'manifest.json');
    if (!fs.existsSync(manifestPath)) {
      sendJson(res, 404, { error: 'manifest.json not generated yet' });
      return;
    }
    sendFile(res, manifestPath, 'no-store');
    return;
  }
  if (req.method === 'POST' && pathname === '/api/rerender') {
    try {
      const result = await runRustExport();
      sendJson(res, 200, result);
    } catch (err) {
      sendJson(res, 500, { ok: false, error: err.message });
    }
    return;
  }

  // ---- Review Annotations API (Click-to-Pin & Drag-to-Circle Comments) ----
  if (pathname === '/api/annotations' && req.method === 'GET') {
    sendJson(res, 200, readAnnotationsStore());
    return;
  }
  if (pathname === '/api/annotations' && req.method === 'POST') {
    try {
      const body = await readJsonBody(req);
      const comment = String(body.comment || '').trim();
      if (!comment) {
        sendJson(res, 400, { error: 'Comment text is required' });
        return;
      }
      const store = readAnnotationsStore();
      const now = formatAwstNow();
      const item = {
        id: `ann_${crypto.randomBytes(6).toString('hex')}`,
        number: store.nextNumber++,
        status: 'open',
        createdAt: now,
        updatedAt: now,
        mode: body.mode === 'current' ? 'current' : 'redesign',
        specimenId: String(body.specimenId || ''),
        specimenName: String(body.specimenName || ''),
        columnId: String(body.columnId || ''),
        kind: body.kind === 'circle' ? 'circle' : 'pin',
        geometry: body.geometry && typeof body.geometry === 'object' ? body.geometry : {},
        targetElement: String(body.targetElement || ''),
        context: body.context && typeof body.context === 'object' ? body.context : {},
        comment,
      };
      store.items.push(item);
      writeAnnotationsStore(store);
      sendJson(res, 201, { item, store });
    } catch (err) {
      sendJson(res, 400, { error: err.message });
    }
    return;
  }
  if (pathname === '/api/annotations' && req.method === 'DELETE') {
    const scope = url.searchParams.get('status') || 'all';
    const store = readAnnotationsStore();
    if (scope === 'resolved') {
      store.items = store.items.filter((i) => i.status !== 'resolved');
    } else {
      store.items = [];
      store.nextNumber = 1;
    }
    writeAnnotationsStore(store);
    sendJson(res, 200, { store });
    return;
  }
  if (pathname.startsWith('/api/annotations/')) {
    const id = decodeURIComponent(pathname.slice('/api/annotations/'.length));
    if (req.method === 'PATCH') {
      try {
        const body = await readJsonBody(req);
        const store = readAnnotationsStore();
        const found = store.items.find((i) => i.id === id);
        if (!found) {
          sendJson(res, 404, { error: 'Annotation not found' });
          return;
        }
        if (typeof body.comment === 'string' && body.comment.trim()) {
          found.comment = body.comment.trim();
        }
        if (body.status === 'open' || body.status === 'resolved') {
          found.status = body.status;
        }
        found.updatedAt = formatAwstNow();
        writeAnnotationsStore(store);
        sendJson(res, 200, { item: found, store });
      } catch (err) {
        sendJson(res, 400, { error: err.message });
      }
      return;
    }
    if (req.method === 'DELETE') {
      const store = readAnnotationsStore();
      const prevLen = store.items.length;
      store.items = store.items.filter((i) => i.id !== id);
      if (store.items.length === prevLen) {
        sendJson(res, 404, { error: 'Annotation not found' });
        return;
      }
      writeAnnotationsStore(store);
      sendJson(res, 200, { store });
      return;
    }
  }

  res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
  res.end('Not found');
});

server.listen(PORT, HOST, () => {
  console.log(`Exalted-UI Workbench listening on http://${HOST}:${PORT}/workbench`);
});
