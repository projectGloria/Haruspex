import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Check } from 'lucide-react';

export default function StringTableEditor({ resourceKey, items, onStaged }) {
  const [rows, setRows] = useState(items || []);

  useEffect(() => {
    setRows(items || []);
  }, [items]);

  const handleStage = async () => {
    const snap = await invoke('stage_update_string_table', { key: resourceKey, items: rows });
    onStaged(snap);
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', padding: 12, gap: 10 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <span style={{ color: 'var(--text-secondary)', fontSize: 12 }}>
          16-Entry String Table Bundle (clear text to delete an individual string)
        </span>
        <button className="btn btn-primary" onClick={handleStage}>
          <Check size={13} /> Stage String Table
        </button>
      </div>
      <div style={{ flex: 1, overflow: 'auto', border: '1px solid var(--border-hairline)', borderRadius: 3 }}>
        <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12 }}>
          <thead>
            <tr style={{ background: 'var(--bg-surface)', borderBottom: '1px solid var(--border-hairline)', textAlign: 'left', color: 'var(--text-secondary)' }}>
              <th style={{ padding: '6px 8px', width: 90 }}>String ID</th>
              <th style={{ padding: '6px 8px' }}>Value</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r, idx) => (
              <tr key={r.id} style={{ borderBottom: '1px solid #1c2129' }}>
                <td className="mono" style={{ padding: '4px 8px', color: 'var(--accent-cyan)' }}>{r.id}</td>
                <td style={{ padding: '4px 8px' }}>
                  <input
                    className="input mono"
                    style={{ width: '100%' }}
                    value={r.text}
                    onChange={(e) => {
                      const val = e.target.value;
                      setRows((prev) => prev.map((it, i) => (i === idx ? { ...it, text: val } : it)));
                    }}
                  />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
