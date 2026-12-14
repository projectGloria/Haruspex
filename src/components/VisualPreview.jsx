import React, { useState } from 'react';
import { Grid } from 'lucide-react';

export default function VisualPreview({ preview }) {
  const [bgMode, setBgMode] = useState('checker');
  const [zoom, setZoom] = useState(100);
  const [showGrid, setShowGrid] = useState(false);
  const [selectedFrame, setSelectedFrame] = useState(0);

  if (!preview) {
    return (
      <div style={{ padding: 24, color: 'var(--text-muted)' }}>
        Select a resource to preview.
      </div>
    );
  }

  const bgClass = bgMode === 'checker' ? 'checkerboard' : '';
  const bgStyle =
    bgMode === 'dark' ? { background: '#0b0d10' } : bgMode === 'light' ? { background: '#f1f5f9' } : {};

  if (preview.kind === 'IconGroup' || preview.kind === 'CursorGroup') {
    const frames = preview.frames || [];
    const active = frames[Math.min(selectedFrame, Math.max(0, frames.length - 1))];
    const scale = zoom / 100;

    return (
      <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
        <div style={{ padding: '6px 10px', borderBottom: '1px solid var(--border-hairline)', display: 'flex', alignItems: 'center', gap: 10, background: 'var(--bg-surface)' }}>
          <span style={{ color: 'var(--text-secondary)', fontSize: 11.5 }}>Background:</span>
          {['checker', 'dark', 'light'].map((m) => (
            <button
              key={m}
              className={`btn ${bgMode === m ? 'btn-primary' : ''}`}
              style={{ padding: '2px 8px', fontSize: 11 }}
              onClick={() => setBgMode(m)}
            >
              {m}
            </button>
          ))}
          <span style={{ color: 'var(--text-secondary)', fontSize: 11.5, marginLeft: 8 }}>Zoom:</span>
          <input
            type="range"
            min="25"
            max="800"
            step="25"
            value={zoom}
            onChange={(e) => setZoom(Number(e.target.value))}
          />
          <span className="mono" style={{ fontSize: 11, minWidth: 38 }}>{zoom}%</span>
          <button
            className={`btn ${showGrid ? 'btn-primary' : ''}`}
            style={{ padding: '2px 8px', fontSize: 11 }}
            onClick={() => setShowGrid((v) => !v)}
            title="Toggle pixel grid (visible at >= 400%)"
          >
            <Grid size={12} /> Grid
          </button>
        </div>

        <div
          className={bgClass}
          style={{
            ...bgStyle,
            flex: 1,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            overflow: 'auto',
            position: 'relative',
          }}
        >
          {active?.png_b64 ? (
            <div style={{ position: 'relative', display: 'inline-block' }}>
              <img
                src={`data:image/png;base64,${active.png_b64}`}
                alt="Frame"
                style={{
                  transform: `scale(${scale})`,
                  transformOrigin: 'center',
                  imageRendering: zoom >= 200 ? 'pixelated' : 'auto',
                  display: 'block',
                }}
              />
              {showGrid && zoom >= 400 && (
                <div
                  style={{
                    position: 'absolute',
                    inset: 0,
                    pointerEvents: 'none',
                    backgroundImage: 'linear-gradient(to right, rgba(255,255,255,0.12) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.12) 1px, transparent 1px)',
                    backgroundSize: `${scale}px ${scale}px`,
                  }}
                />
              )}
            </div>
          ) : (
            <span style={{ color: 'var(--text-muted)' }}>Unable to decode frame image</span>
          )}
        </div>

        {/* Frame Strip */}
        <div style={{ borderTop: '1px solid var(--border-hairline)', background: 'var(--bg-surface)', padding: 8, display: 'flex', gap: 8, overflowX: 'auto' }}>
          {frames.map((f, idx) => (
            <div
              key={idx}
              onClick={() => setSelectedFrame(idx)}
              style={{
                border: idx === selectedFrame ? '1px solid var(--accent-cyan)' : '1px solid var(--border-hairline)',
                background: idx === selectedFrame ? '#122636' : 'var(--bg-elevated)',
                borderRadius: 3,
                padding: '6px 8px',
                cursor: 'pointer',
                display: 'flex',
                alignItems: 'center',
                gap: 8,
                flexShrink: 0,
              }}
            >
              {f.png_b64 && (
                <img
                  src={`data:image/png;base64,${f.png_b64}`}
                  alt=""
                  style={{ width: 28, height: 28, objectFit: 'contain' }}
                />
              )}
              <div style={{ fontSize: 11 }}>
                <div className="mono" style={{ fontWeight: 600 }}>
                  {f.width}x{f.height} · {f.bpp}bpp
                </div>
                <div style={{ display: 'flex', gap: 4, marginTop: 2 }}>
                  <span className={`badge ${f.is_png ? 'badge-cyan' : ''}`}>
                    {f.is_png ? 'PNG' : 'BMP/DIB'}
                  </span>
                  {f.hotspot_x !== null && (
                    <span className="badge">({f.hotspot_x}, {f.hotspot_y})</span>
                  )}
                </div>
              </div>
            </div>
          ))}
        </div>
      </div>
    );
  }

  if (preview.kind === 'Bitmap' || preview.kind === 'SniffedImage') {
    const src =
      preview.kind === 'Bitmap'
        ? `data:image/png;base64,${preview.png_b64}`
        : `data:${preview.mime};base64,${preview.data_b64}`;
    return (
      <div className="checkerboard" style={{ flex: 1, height: '100%', display: 'flex', alignItems: 'center', justifyContent: 'center', overflow: 'auto', padding: 16 }}>
        <img
          src={src}
          alt="Preview"
          style={{ maxWidth: '100%', maxHeight: '100%', transform: `scale(${zoom / 100})`, imageRendering: zoom >= 200 ? 'pixelated' : 'auto' }}
        />
      </div>
    );
  }

  if (preview.kind === 'Dialog') {
    const dlg = preview.template;
    const scale = 1.6;
    return (
      <div style={{ display: 'flex', flexDirection: 'column', height: '100%', overflow: 'auto', padding: 12, gap: 12 }}>
        <div style={{ fontWeight: 600, fontSize: 12 }}>
          Dialog Wireframe: <span className="mono">{dlg.title || '(Untitled)'}</span> ({dlg.width}×{dlg.height} DLU)
        </div>
        <div style={{ overflow: 'auto', border: '1px solid var(--border-hairline)', background: '#111419', padding: 12 }}>
          <svg
            width={Math.max(120, dlg.width * scale)}
            height={Math.max(80, dlg.height * scale)}
            style={{ background: '#1b2028', border: '1px solid #38bdf8' }}
          >
            {dlg.controls.map((c, idx) => (
              <g key={idx} transform={`translate(${c.x * scale}, ${c.y * scale})`}>
                <rect
                  width={Math.max(4, c.width * scale)}
                  height={Math.max(4, c.height * scale)}
                  fill="rgba(56, 189, 248, 0.08)"
                  stroke="#64748b"
                  strokeWidth="1"
                />
                <text x="3" y="11" fill="#cbd5e1" fontSize="9" fontFamily="Cascadia Mono, monospace">
                  {c.class_name}: {c.text || `#${c.id}`}
                </text>
              </g>
            ))}
          </svg>
        </div>
        <pre className="mono" style={{ background: 'var(--bg-root)', border: '1px solid var(--border-hairline)', padding: 10, fontSize: 11.5, overflow: 'auto', userSelect: 'text' }}>
          {dlg.rc_text}
        </pre>
      </div>
    );
  }

  if (preview.kind === 'RcText' || preview.kind === 'SniffedText') {
    return (
      <div style={{ height: '100%', overflow: 'auto', padding: 12 }}>
        {preview.format && (
          <div style={{ marginBottom: 8 }}>
            <span className="badge badge-cyan">{preview.format}</span>
            {preview.truncated && <span className="badge badge-warn" style={{ marginLeft: 6 }}>Truncated at 256 KB</span>}
          </div>
        )}
        <pre className="mono" style={{ background: 'var(--bg-root)', border: '1px solid var(--border-hairline)', padding: 10, fontSize: 11.5, whiteSpace: 'pre-wrap', wordBreak: 'break-word', userSelect: 'text' }}>
          {preview.text}
        </pre>
      </div>
    );
  }

  if (preview.kind === 'Manifest') {
    return (
      <div style={{ height: '100%', overflow: 'auto', padding: 12 }}>
        <pre className="mono" style={{ background: 'var(--bg-root)', border: '1px solid var(--border-hairline)', padding: 10, fontSize: 11.5, whiteSpace: 'pre-wrap', userSelect: 'text' }}>
          {preview.info.xml}
        </pre>
      </div>
    );
  }

  if (preview.kind === 'Version') {
    const v = preview.info;
    return (
      <div style={{ height: '100%', overflow: 'auto', padding: 12 }}>
        <div style={{ display: 'flex', gap: 12, marginBottom: 12 }}>
          <span className="badge badge-cyan">FileVersion: {v.file_version.join('.')}</span>
          <span className="badge badge-cyan">ProductVersion: {v.product_version.join('.')}</span>
        </div>
        <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12 }}>
          <thead>
            <tr style={{ borderBottom: '1px solid var(--border-hairline)', textAlign: 'left', color: 'var(--text-secondary)' }}>
              <th style={{ padding: '4px 8px' }}>Key</th>
              <th style={{ padding: '4px 8px' }}>Value</th>
            </tr>
          </thead>
          <tbody>
            {v.strings.map((s, i) => (
              <tr key={i} style={{ borderBottom: '1px solid #1c2129' }}>
                <td className="mono" style={{ padding: '4px 8px', color: 'var(--accent-cyan)' }}>{s.key}</td>
                <td className="mono" style={{ padding: '4px 8px', userSelect: 'text' }}>{s.value}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }

  if (preview.kind === 'StringTable') {
    return (
      <div style={{ height: '100%', overflow: 'auto', padding: 12 }}>
        <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12 }}>
          <thead>
            <tr style={{ borderBottom: '1px solid var(--border-hairline)', textAlign: 'left', color: 'var(--text-secondary)' }}>
              <th style={{ padding: '4px 8px', width: 90 }}>ID</th>
              <th style={{ padding: '4px 8px' }}>String</th>
            </tr>
          </thead>
          <tbody>
            {preview.items.map((item) => (
              <tr key={item.id} style={{ borderBottom: '1px solid #1c2129' }}>
                <td className="mono" style={{ padding: '4px 8px', color: 'var(--text-secondary)' }}>{item.id}</td>
                <td className="mono" style={{ padding: '4px 8px', userSelect: 'text' }}>{item.text}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }

  return (
    <div style={{ padding: 20, color: 'var(--text-secondary)' }}>
      Binary resource ({preview.size} bytes, detected: <span className="mono">{preview.sniffed}</span>). Switch to the <strong>Hex</strong> tab to inspect bytes on demand.
    </div>
  );
}
