import React from 'react';

export default function DiagnosticsView({ doc }) {
  if (!doc) {
    return (
      <div style={{ flex: 1, display: 'flex', alignItems: 'center', justifyContent: 'center', color: 'var(--text-muted)' }}>
        Open a PE binary to inspect headers, sections, entropy, and data directories.
      </div>
    );
  }

  const d = doc.diagnostics;
  const fmtHex = (v) => `0x${Number(v).toString(16).toUpperCase().padStart(8, '0')}`;

  return (
    <div style={{ flex: 1, overflowY: 'auto', padding: 14, display: 'flex', flexDirection: 'column', gap: 14 }}>
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
        {[
          ['Format', d.file_kind],
          ['Machine', d.machine_name],
          ['Subsystem', d.subsystem_name],
          ['File Size', `${d.file_size.toLocaleString()} bytes`],
          ['Entry Point RVA', fmtHex(d.entry_point_rva)],
          ['Image Base', `0x${Number(d.image_base).toString(16).toUpperCase()}`],
          ['CheckSum (Stored / Calc)', `${fmtHex(d.checksum_stored)} / ${fmtHex(d.checksum_computed)} (${d.checksum_valid ? 'Valid' : 'Mismatch'})`],
          ['Trailing Overlay', d.overlay_size > 0 ? `${d.overlay_size.toLocaleString()} bytes @ ${fmtHex(d.overlay_offset)}` : 'None'],
          ['Authenticode', d.is_signed ? `Signed (${d.security_size} B @ ${fmtHex(d.security_offset)})` : 'Unsigned'],
          ['.NET CLI Header', d.is_dotnet ? 'Present (CLR)' : 'Native'],
        ].map(([label, val]) => (
          <div key={label} style={{ background: 'var(--bg-surface)', border: '1px solid var(--border-hairline)', borderRadius: 3, padding: '8px 10px' }}>
            <div style={{ fontSize: 11, color: 'var(--text-secondary)' }}>{label}</div>
            <div className="mono" style={{ fontSize: 12, marginTop: 3, userSelect: 'text' }}>{val}</div>
          </div>
        ))}
      </div>

      <div style={{ background: 'var(--bg-surface)', border: '1px solid var(--border-hairline)', borderRadius: 3 }}>
        <div style={{ padding: '7px 10px', borderBottom: '1px solid var(--border-hairline)', fontWeight: 600 }}>
          Section Table &amp; Shannon Entropy
        </div>
        <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12 }}>
          <thead>
            <tr style={{ borderBottom: '1px solid var(--border-hairline)', textAlign: 'left', color: 'var(--text-secondary)' }}>
              <th style={{ padding: '6px 10px' }}>Name</th>
              <th style={{ padding: '6px 10px' }}>Virtual Addr</th>
              <th style={{ padding: '6px 10px' }}>Virtual Size</th>
              <th style={{ padding: '6px 10px' }}>Raw Offset</th>
              <th style={{ padding: '6px 10px' }}>Raw Size</th>
              <th style={{ padding: '6px 10px', width: 240 }}>Shannon Entropy (0–8)</th>
            </tr>
          </thead>
          <tbody>
            {d.sections.map((s, idx) => {
              const high = s.entropy > 7.2;
              const pct = Math.min(100, (s.entropy / 8) * 100);
              return (
                <tr key={idx} style={{ borderBottom: '1px solid #1c2129' }}>
                  <td className="mono" style={{ padding: '5px 10px', color: 'var(--accent-cyan)' }}>{s.name || '(unnamed)'}</td>
                  <td className="mono" style={{ padding: '5px 10px' }}>{fmtHex(s.virtual_address)}</td>
                  <td className="mono" style={{ padding: '5px 10px' }}>{fmtHex(s.virtual_size)}</td>
                  <td className="mono" style={{ padding: '5px 10px' }}>{fmtHex(s.pointer_to_raw_data)}</td>
                  <td className="mono" style={{ padding: '5px 10px' }}>{fmtHex(s.size_of_raw_data)}</td>
                  <td style={{ padding: '5px 10px' }}>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                      <div style={{ flex: 1, height: 6, background: 'var(--bg-root)', borderRadius: 3, overflow: 'hidden' }}>
                        <div style={{ width: `${pct}%`, height: '100%', background: high ? 'var(--accent-amber)' : 'var(--accent-cyan)' }} />
                      </div>
                      <span className="mono" style={{ fontSize: 11, color: high ? 'var(--accent-amber)' : 'var(--text-secondary)', minWidth: 42 }}>
                        {s.entropy.toFixed(2)}
                      </span>
                      {high && <span className="badge badge-warn">Packed</span>}
                    </div>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>

      <div style={{ background: 'var(--bg-surface)', border: '1px solid var(--border-hairline)', borderRadius: 3 }}>
        <div style={{ padding: '7px 10px', borderBottom: '1px solid var(--border-hairline)', fontWeight: 600 }}>
          Data Directories
        </div>
        <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12 }}>
          <thead>
            <tr style={{ borderBottom: '1px solid var(--border-hairline)', textAlign: 'left', color: 'var(--text-secondary)' }}>
              <th style={{ padding: '6px 10px', width: 50 }}>#</th>
              <th style={{ padding: '6px 10px' }}>Directory</th>
              <th style={{ padding: '6px 10px' }}>RVA / Offset</th>
              <th style={{ padding: '6px 10px' }}>Size</th>
            </tr>
          </thead>
          <tbody>
            {d.data_directories.map((dd) => (
              <tr key={dd.index} style={{ borderBottom: '1px solid #1c2129', opacity: dd.virtual_address === 0 && dd.size === 0 ? 0.45 : 1 }}>
                <td className="mono" style={{ padding: '4px 10px' }}>{dd.index}</td>
                <td style={{ padding: '4px 10px' }}>{dd.name}</td>
                <td className="mono" style={{ padding: '4px 10px' }}>{fmtHex(dd.virtual_address)}</td>
                <td className="mono" style={{ padding: '4px 10px' }}>{dd.size.toLocaleString()} B</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
