import React, { useEffect, useRef, useState, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { Search, Upload } from 'lucide-react';

const ROW_HEIGHT = 20;
const BYTES_PER_ROW = 16;

export default function HexViewer({ resourceKey, totalSize, onReplaced }) {
  const containerRef = useRef(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewHeight, setViewHeight] = useState(400);
  const [slice, setSlice] = useState({ offset: 0, bytes: [] });
  const [searchQuery, setSearchQuery] = useState('');
  const [searchMode, setSearchMode] = useState('ascii');
  const [matches, setMatches] = useState([]);
  const [matchIdx, setMatchIdx] = useState(0);

  const totalRows = Math.max(1, Math.ceil(totalSize / BYTES_PER_ROW));
  const totalHeight = totalRows * ROW_HEIGHT;

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      for (const e of entries) setViewHeight(e.contentRect.height);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const firstVisibleRow = Math.floor(scrollTop / ROW_HEIGHT);
  const visibleRowsCount = Math.ceil(viewHeight / ROW_HEIGHT) + 6;
  const startRow = Math.max(0, firstVisibleRow - 2);
  const fetchOffset = startRow * BYTES_PER_ROW;
  const fetchLen = visibleRowsCount * BYTES_PER_ROW;

  useEffect(() => {
    if (!resourceKey) return;
    let cancelled = false;
    invoke('get_resource_hex_slice', {
      key: resourceKey,
      offset: fetchOffset,
      length: fetchLen,
    })
      .then((res) => {
        if (!cancelled) setSlice(res);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [resourceKey, fetchOffset, fetchLen, totalSize]);

  const handleSearch = useCallback(async () => {
    if (!searchQuery.trim()) {
      setMatches([]);
      return;
    }
    try {
      const res = await invoke('search_resource_bytes', {
        key: resourceKey,
        query: searchQuery,
        mode: searchMode,
      });
      setMatches(res);
      setMatchIdx(0);
      if (res.length > 0 && containerRef.current) {
        const row = Math.floor(res[0] / BYTES_PER_ROW);
        containerRef.current.scrollTop = row * ROW_HEIGHT;
      }
    } catch (_) {}
  }, [resourceKey, searchQuery, searchMode]);

  const jumpToMatch = (idx) => {
    if (matches.length === 0) return;
    const wrapped = (idx + matches.length) % matches.length;
    setMatchIdx(wrapped);
    if (containerRef.current) {
      containerRef.current.scrollTop = Math.floor(matches[wrapped] / BYTES_PER_ROW) * ROW_HEIGHT;
    }
  };

  const handleReplaceRaw = async () => {
    const p = await openDialog({ multiple: false });
    if (typeof p === 'string') {
      const snap = await invoke('stage_replace_raw', { key: resourceKey, filePath: p });
      onReplaced(snap);
    }
  };

  const rowsToRender = [];
  const sliceBytes = slice.bytes || [];
  const startByte = slice.offset || 0;
  for (let i = 0; i < sliceBytes.length; i += BYTES_PER_ROW) {
    const rowOff = startByte + i;
    const rowBytes = sliceBytes.slice(i, i + BYTES_PER_ROW);
    const hexParts = [];
    let ascii = '';
    for (let j = 0; j < BYTES_PER_ROW; j++) {
      if (j < rowBytes.length) {
        const b = rowBytes[j];
        hexParts.push(b.toString(16).padStart(2, '0').toUpperCase());
        ascii += b >= 0x20 && b <= 0x7e ? String.fromCharCode(b) : '.';
      } else {
        hexParts.push('  ');
        ascii += ' ';
      }
    }
    rowsToRender.push({ rowOff, hex: hexParts.join(' '), ascii });
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
      <div style={{ padding: '6px 10px', borderBottom: '1px solid var(--border-hairline)', display: 'flex', alignItems: 'center', gap: 6, background: 'var(--bg-surface)' }}>
        <select className="select" value={searchMode} onChange={(e) => setSearchMode(e.target.value)}>
          <option value="ascii">ASCII</option>
          <option value="utf16">UTF-16LE</option>
          <option value="hex">Hex</option>
        </select>
        <input
          className="input mono"
          style={{ width: 200 }}
          placeholder={searchMode === 'hex' ? '4D 5A 90 00...' : 'Search bytes...'}
          value={searchQuery}
          onChange={(e) => setSearchQuery(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && handleSearch()}
        />
        <button className="btn" onClick={handleSearch}>
          <Search size={12} /> Find
        </button>
        {matches.length > 0 && (
          <>
            <span className="mono" style={{ fontSize: 11, color: 'var(--accent-cyan)' }}>
              {matchIdx + 1}/{matches.length}
            </span>
            <button className="btn" onClick={() => jumpToMatch(matchIdx - 1)}>Prev</button>
            <button className="btn" onClick={() => jumpToMatch(matchIdx + 1)}>Next</button>
          </>
        )}
        <div style={{ flex: 1 }} />
        <button className="btn" onClick={handleReplaceRaw}>
          <Upload size={12} /> Replace Raw Binary...
        </button>
      </div>

      <div
        ref={containerRef}
        onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
        style={{ flex: 1, overflowY: 'auto', position: 'relative', background: 'var(--bg-root)', fontFamily: 'var(--font-mono)', fontSize: 12 }}
      >
        <div style={{ height: totalHeight, position: 'relative' }}>
          <div style={{ position: 'absolute', top: startByte / BYTES_PER_ROW * ROW_HEIGHT, left: 0, right: 0 }}>
            {rowsToRender.map((r) => (
              <div
                key={r.rowOff}
                style={{
                  height: ROW_HEIGHT,
                  lineHeight: `${ROW_HEIGHT}px`,
                  display: 'flex',
                  padding: '0 12px',
                  gap: 16,
                  whiteSpace: 'pre',
                  userSelect: 'text',
                }}
              >
                <span style={{ color: 'var(--accent-cyan)' }}>
                  {r.rowOff.toString(16).padStart(8, '0').toUpperCase()}
                </span>
                <span style={{ color: 'var(--text-primary)' }}>{r.hex}</span>
                <span style={{ color: 'var(--text-secondary)' }}>{r.ascii}</span>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
