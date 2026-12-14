import React, { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { ImagePlus, Download } from 'lucide-react';

export default function IconGroupEditor({ resourceKey, frames, onStaged, onExport }) {
  const [mipmaps, setMipmaps] = useState(true);
  const [busy, setBusy] = useState(false);

  const handleReplace = async () => {
    const selected = await openDialog({
      multiple: false,
      filters: [{ name: 'Icon or PNG', extensions: ['ico', 'png'] }],
    });
    if (typeof selected !== 'string') return;
    try {
      setBusy(true);
      const snap = await invoke('stage_replace_icon', {
        key: resourceKey,
        filePath: selected,
        generateMipmaps: mipmaps,
      });
      onStaged(snap);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', padding: 12, gap: 12 }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 12, background: 'var(--bg-surface)', padding: 10, border: '1px solid var(--border-hairline)', borderRadius: 3 }}>
        <button className="btn btn-primary" disabled={busy} onClick={handleReplace}>
          <ImagePlus size={13} /> Replace from .ICO or .PNG...
        </button>
        <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, cursor: 'pointer' }}>
          <input type="checkbox" checked={mipmaps} onChange={(e) => setMipmaps(e.target.checked)} />
          Auto-generate PNG mipmaps (16–256px)
        </label>
        <div style={{ flex: 1 }} />
        <button className="btn" onClick={() => onExport('ico')}>
          <Download size={13} /> Export .ICO
        </button>
        <button className="btn" onClick={() => onExport('png')}>
          <Download size={13} /> Export Best .PNG
        </button>
      </div>

      <div style={{ flex: 1, overflow: 'auto', border: '1px solid var(--border-hairline)', borderRadius: 3 }}>
        <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12 }}>
          <thead>
            <tr style={{ background: 'var(--bg-surface)', borderBottom: '1px solid var(--border-hairline)', textAlign: 'left', color: 'var(--text-secondary)' }}>
              <th style={{ padding: '6px 8px' }}>Preview</th>
              <th style={{ padding: '6px 8px' }}>RT_ICON ID</th>
              <th style={{ padding: '6px 8px' }}>Dimensions</th>
              <th style={{ padding: '6px 8px' }}>BPP</th>
              <th style={{ padding: '6px 8px' }}>Encoding</th>
              <th style={{ padding: '6px 8px' }}>Size</th>
            </tr>
          </thead>
          <tbody>
            {(frames || []).map((f) => (
              <tr key={f.index} style={{ borderBottom: '1px solid #1c2129' }}>
                <td style={{ padding: '4px 8px' }}>
                  {f.png_b64 && (
                    <img src={`data:image/png;base64,${f.png_b64}`} alt="" style={{ width: 24, height: 24, objectFit: 'contain' }} />
                  )}
                </td>
                <td className="mono" style={{ padding: '4px 8px' }}>#{f.resource_id}</td>
                <td className="mono" style={{ padding: '4px 8px' }}>{f.width}×{f.height}</td>
                <td className="mono" style={{ padding: '4px 8px' }}>{f.bpp}</td>
                <td style={{ padding: '4px 8px' }}>
                  <span className={`badge ${f.is_png ? 'badge-cyan' : ''}`}>{f.is_png ? 'PNG' : 'BMP/DIB'}</span>
                </td>
                <td className="mono" style={{ padding: '4px 8px' }}>{f.byte_size} B</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
