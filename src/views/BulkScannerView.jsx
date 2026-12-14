import React, { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { FolderSearch, Play, Square, Download } from 'lucide-react';

export default function BulkScannerView({ initialFolder, onJumpToInspector, setStatusMsg }) {
  const [rootDir, setRootDir] = useState(initialFolder || 'C:\\Windows\\SystemResources');
  const [extensions, setExtensions] = useState('exe,dll,mun,ocx,cpl');
  const [category, setCategory] = useState('Icons');
  const [recursive, setRecursive] = useState(true);
  const [minSize, setMinSize] = useState('');
  const [minBpp, setMinBpp] = useState('');
  const [tileSize, setTileSize] = useState(96);
  const [scanning, setScanning] = useState(false);
  const [assets, setAssets] = useState([]);
  const [selectedIndices, setSelectedIndices] = useState(() => new Set());
  const [lastClicked, setLastClicked] = useState(null);
  const [stats, setStats] = useState(null);

  const [exportFormat, setExportFormat] = useState('IcoOrNative');
  const [template, setTemplate] = useState('{file}_{type}_{id}_{lang}.{ext}');
  const [collision, setCollision] = useState('Suffix');

  const gridRef = useRef(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [gridSize, setGridSize] = useState({ width: 900, height: 500 });

  useEffect(() => {
    if (initialFolder) setRootDir(initialFolder);
  }, [initialFolder]);

  useEffect(() => {
    const el = gridRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      for (const e of entries) {
        setGridSize({ width: e.contentRect.width, height: e.contentRect.height });
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    const u1 = listen('scan:item', (ev) => {
      setAssets((prev) => [...prev, ev.payload]);
    });
    const u2 = listen('scan:done', (ev) => {
      setScanning(false);
      setStats(ev.payload);
      setStatusMsg(`Scan complete: ${ev.payload.assets_found} assets across ${ev.payload.files_scanned} files`);
    });
    const u3 = listen('scan:error', (ev) => {
      setStatusMsg(`Scan error: ${ev.payload.error}`);
    });
    return () => {
      u1.then((f) => f());
      u2.then((f) => f());
      u3.then((f) => f());
    };
  }, [setStatusMsg]);

  const handleStart = async () => {
    setAssets([]);
    setSelectedIndices(new Set());
    setStats(null);
    setScanning(true);
    try {
      await invoke('start_bulk_scan', {
        filter: {
          root_dir: rootDir,
          extensions: extensions.split(',').map((s) => s.trim()).filter(Boolean),
          recursive,
          max_depth: null,
          category,
          min_icon_size: minSize ? Number(minSize) : null,
          max_icon_size: null,
          min_bpp: minBpp ? Number(minBpp) : null,
        },
      });
    } catch (e) {
      setScanning(false);
      setStatusMsg(`Scan failed: ${e}`);
    }
  };

  const handleStop = async () => {
    await invoke('cancel_bulk_scan');
  };

  const handlePickDir = async () => {
    const p = await openDialog({ directory: true, multiple: false });
    if (typeof p === 'string') setRootDir(p);
  };

  const handleTileClick = (idx, e) => {
    if (e.shiftKey && lastClicked !== null) {
      const [lo, hi] = [Math.min(lastClicked, idx), Math.max(lastClicked, idx)];
      const next = new Set(selectedIndices);
      for (let i = lo; i <= hi; i++) next.add(i);
      setSelectedIndices(next);
    } else if (e.ctrlKey || e.metaKey) {
      const next = new Set(selectedIndices);
      if (next.has(idx)) next.delete(idx);
      else next.add(idx);
      setSelectedIndices(next);
      setLastClicked(idx);
    } else {
      setSelectedIndices(new Set([idx]));
      setLastClicked(idx);
    }
  };

  useEffect(() => {
    const onKey = (e) => {
      if (e.ctrlKey && e.key.toLowerCase() === 'a' && document.activeElement?.tagName !== 'INPUT') {
        e.preventDefault();
        setSelectedIndices(new Set(assets.map((_, i) => i)));
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [assets]);

  const handleExport = async (all) => {
    const chosen = all ? assets : assets.filter((_, i) => selectedIndices.has(i));
    if (chosen.length === 0) return;
    const outDir = await openDialog({ directory: true, multiple: false });
    if (typeof outDir !== 'string') return;
    const count = await invoke('export_bulk_items', {
      items: chosen.map((a) => ({
        file_path: a.file_path,
        type_id: a.type_id,
        name_id: a.name_id,
        lang_id: a.lang_id,
      })),
      outDir,
      template,
      format: exportFormat,
      collision,
    });
    setStatusMsg(`Exported ${count} file(s) to ${outDir}`);
  };

  // Virtualized grid math
  const cellW = tileSize + 14;
  const cellH = tileSize + 36;
  const cols = Math.max(1, Math.floor((gridSize.width - 16) / cellW));
  const totalRows = Math.ceil(assets.length / cols);
  const firstRow = Math.max(0, Math.floor(scrollTop / cellH) - 1);
  const visibleRows = Math.ceil(gridSize.height / cellH) + 3;
  const startIdx = firstRow * cols;
  const endIdx = Math.min(assets.length, (firstRow + visibleRows) * cols);
  const visibleAssets = assets.slice(startIdx, endIdx);

  return (
    <div style={{ flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column' }}>
      {/* Top Filter Toolbar */}
      <div style={{ padding: 8, borderBottom: '1px solid var(--border-hairline)', background: 'var(--bg-surface)', display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'center' }}>
        <input
          className="input mono"
          style={{ width: 260 }}
          value={rootDir}
          onChange={(e) => setRootDir(e.target.value)}
        />
        <button className="btn" onClick={handlePickDir}>
          <FolderSearch size={13} /> Browse...
        </button>
        <button className="btn" onClick={() => setRootDir('C:\\Windows\\System32')}>System32</button>
        <button className="btn" onClick={() => setRootDir('C:\\Windows\\SysWOW64')}>SysWOW64</button>
        <button className="btn" onClick={() => setRootDir('C:\\Windows\\SystemResources')}>.mun</button>

        <select className="select" value={category} onChange={(e) => setCategory(e.target.value)}>
          <option value="Icons">Icons</option>
          <option value="Cursors">Cursors</option>
          <option value="Bitmaps">Bitmaps</option>
          <option value="Manifests">Manifests</option>
          <option value="Version">Version</option>
          <option value="RcData">RCDATA / HTML</option>
          <option value="All">All</option>
        </select>

        <input
          className="input mono"
          style={{ width: 130 }}
          placeholder="exts: exe,dll,mun"
          value={extensions}
          onChange={(e) => setExtensions(e.target.value)}
        />
        <input
          className="input mono"
          style={{ width: 70 }}
          placeholder="Min px"
          value={minSize}
          onChange={(e) => setMinSize(e.target.value)}
        />
        <input
          className="input mono"
          style={{ width: 70 }}
          placeholder="Min BPP"
          value={minBpp}
          onChange={(e) => setMinBpp(e.target.value)}
        />
        <label style={{ display: 'flex', alignItems: 'center', gap: 4, fontSize: 11.5 }}>
          <input type="checkbox" checked={recursive} onChange={(e) => setRecursive(e.target.checked)} />
          Recursive
        </label>

        {scanning ? (
          <button className="btn btn-danger" onClick={handleStop}>
            <Square size={12} /> Stop
          </button>
        ) : (
          <button className="btn btn-primary" onClick={handleStart}>
            <Play size={12} /> Scan
          </button>
        )}

        <div style={{ flex: 1 }} />
        <span className="mono" style={{ fontSize: 11, color: 'var(--text-secondary)' }}>
          {assets.length} found {stats ? `(${stats.files_scanned} files)` : ''}
        </span>
        <input
          type="range"
          min="64"
          max="144"
          step="16"
          value={tileSize}
          onChange={(e) => setTileSize(Number(e.target.value))}
          title="Tile size"
        />
      </div>

      {/* Virtualized Thumbnail Grid */}
      <div
        ref={gridRef}
        onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
        style={{ flex: 1, overflowY: 'auto', position: 'relative', padding: 8 }}
      >
        <div style={{ height: totalRows * cellH, position: 'relative' }}>
          <div
            style={{
              position: 'absolute',
              top: firstRow * cellH,
              left: 0,
              right: 0,
              display: 'grid',
              gridTemplateColumns: `repeat(${cols}, ${cellW}px)`,
              gap: 6,
            }}
          >
            {visibleAssets.map((a, relIdx) => {
              const idx = startIdx + relIdx;
              const isSel = selectedIndices.has(idx);
              return (
                <div
                  key={`${a.file_path}_${a.type_label}_${a.name_label}_${a.lang_id}_${idx}`}
                  onClick={(e) => handleTileClick(idx, e)}
                  onDoubleClick={() => onJumpToInspector(a.file_path, { type_id: a.type_id, name_id: a.name_id, lang_id: a.lang_id })}
                  title={`${a.file_path}\n${a.type_label} #${a.name_label} [${a.lang_id}]\n${a.frame_count} frame(s), max ${a.max_width}x${a.max_height} @ ${a.max_bpp}bpp`}
                  style={{
                    width: cellW - 6,
                    height: cellH - 6,
                    border: isSel ? '1px solid var(--accent-cyan)' : '1px solid var(--border-hairline)',
                    background: isSel ? '#132a3b' : 'var(--bg-surface)',
                    borderRadius: 3,
                    padding: 6,
                    display: 'flex',
                    flexDirection: 'column',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    cursor: 'pointer',
                  }}
                >
                  <div className="checkerboard" style={{ width: tileSize - 12, height: tileSize - 12, display: 'flex', alignItems: 'center', justifyContent: 'center', borderRadius: 2 }}>
                    {a.thumbnail_b64 ? (
                      <img
                        src={`data:image/png;base64,${a.thumbnail_b64}`}
                        alt=""
                        style={{ maxWidth: '90%', maxHeight: '90%', objectFit: 'contain' }}
                      />
                    ) : (
                      <span className="mono" style={{ fontSize: 10, color: 'var(--text-muted)' }}>
                        {a.type_label}
                      </span>
                    )}
                  </div>
                  <div className="mono" style={{ fontSize: 10.5, width: '100%', textAlign: 'center', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {a.file_name} #{a.name_label}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </div>

      {/* Bottom Batch Export Bar */}
      <div style={{ padding: 8, borderTop: '1px solid var(--border-hairline)', background: 'var(--bg-surface)', display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
        <span style={{ fontSize: 11.5, color: 'var(--text-secondary)' }}>Format:</span>
        <select className="select" value={exportFormat} onChange={(e) => setExportFormat(e.target.value)}>
          <option value="IcoOrNative">Native (.ico / .cur / .bmp / .xml)</option>
          <option value="PngBest">PNG (Best Frame)</option>
          <option value="PngAllFrames">PNG (All Frames)</option>
          <option value="RawBinary">Raw Binary (.bin)</option>
        </select>

        <span style={{ fontSize: 11.5, color: 'var(--text-secondary)' }}>Template:</span>
        <input className="input mono" style={{ width: 220 }} value={template} onChange={(e) => setTemplate(e.target.value)} />

        <select className="select" value={collision} onChange={(e) => setCollision(e.target.value)}>
          <option value="Suffix">Auto-Suffix</option>
          <option value="Overwrite">Overwrite</option>
          <option value="Skip">Skip Existing</option>
        </select>

        <div style={{ flex: 1 }} />
        <button className="btn" disabled={selectedIndices.size === 0} onClick={() => handleExport(false)}>
          <Download size={12} /> Export Selected ({selectedIndices.size})
        </button>
        <button className="btn btn-primary" disabled={assets.length === 0} onClick={() => handleExport(true)}>
          <Download size={12} /> Export All ({assets.length})
        </button>
      </div>
    </div>
  );
}
