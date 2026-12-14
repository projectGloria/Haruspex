import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Plus, Trash2, Check } from 'lucide-react';

export default function VersionEditor({ resourceKey, info, onStaged }) {
  const [draft, setDraft] = useState(info);

  useEffect(() => {
    setDraft(info);
  }, [info]);

  if (!draft) return null;

  const updateTuple = (field, idx, val) => {
    const num = Math.max(0, Math.min(65535, Number(val) || 0));
    setDraft((prev) => {
      const copy = [...prev[field]];
      copy[idx] = num;
      return { ...prev, [field]: copy };
    });
  };

  const updateString = (idx, keyOrVal, val) => {
    setDraft((prev) => {
      const next = prev.strings.map((s, i) => (i === idx ? { ...s, [keyOrVal]: val } : s));
      return { ...prev, strings: next };
    });
  };

  const addRow = () => {
    setDraft((prev) => ({
      ...prev,
      strings: [
        ...prev.strings,
        { table_key: prev.strings[0]?.table_key || '040904b0', key: 'CustomKey', value: '' },
      ],
    }));
  };

  const removeRow = (idx) => {
    setDraft((prev) => ({
      ...prev,
      strings: prev.strings.filter((_, i) => i !== idx),
    }));
  };

  const handleStage = async () => {
    const snap = await invoke('stage_update_version', { key: resourceKey, info: draft });
    onStaged(snap);
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', padding: 12, gap: 12, overflow: 'auto' }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 16, flexWrap: 'wrap' }}>
        <div>
          <div style={{ fontSize: 11, color: 'var(--text-secondary)', marginBottom: 4 }}>File Version</div>
          <div style={{ display: 'flex', gap: 4 }}>
            {draft.file_version.map((n, i) => (
              <input
                key={i}
                type="number"
                min="0"
                max="65535"
                className="input mono"
                style={{ width: 62 }}
                value={n}
                onChange={(e) => updateTuple('file_version', i, e.target.value)}
              />
            ))}
          </div>
        </div>
        <div>
          <div style={{ fontSize: 11, color: 'var(--text-secondary)', marginBottom: 4 }}>Product Version</div>
          <div style={{ display: 'flex', gap: 4 }}>
            {draft.product_version.map((n, i) => (
              <input
                key={i}
                type="number"
                min="0"
                max="65535"
                className="input mono"
                style={{ width: 62 }}
                value={n}
                onChange={(e) => updateTuple('product_version', i, e.target.value)}
              />
            ))}
          </div>
        </div>
        <div style={{ flex: 1 }} />
        <button className="btn btn-primary" onClick={handleStage}>
          <Check size={13} /> Stage Version Update
        </button>
      </div>

      <div style={{ border: '1px solid var(--border-hairline)', borderRadius: 3, overflow: 'auto', flex: 1 }}>
        <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12 }}>
          <thead>
            <tr style={{ background: 'var(--bg-surface)', borderBottom: '1px solid var(--border-hairline)', textAlign: 'left', color: 'var(--text-secondary)' }}>
              <th style={{ padding: '6px 8px', width: 200 }}>Key</th>
              <th style={{ padding: '6px 8px' }}>Value</th>
              <th style={{ padding: '6px 8px', width: 42 }} />
            </tr>
          </thead>
          <tbody>
            {draft.strings.map((s, idx) => (
              <tr key={idx} style={{ borderBottom: '1px solid #1c2129' }}>
                <td style={{ padding: '4px 6px' }}>
                  <input
                    className="input mono"
                    style={{ width: '100%' }}
                    value={s.key}
                    onChange={(e) => updateString(idx, 'key', e.target.value)}
                  />
                </td>
                <td style={{ padding: '4px 6px' }}>
                  <input
                    className="input mono"
                    style={{ width: '100%' }}
                    value={s.value}
                    onChange={(e) => updateString(idx, 'value', e.target.value)}
                  />
                </td>
                <td style={{ padding: '4px 6px', textAlign: 'center' }}>
                  <button className="btn" style={{ padding: '3px 6px' }} onClick={() => removeRow(idx)}>
                    <Trash2 size={12} />
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      <div>
        <button className="btn" onClick={addRow}>
          <Plus size={12} /> Add String Key
        </button>
      </div>
    </div>
  );
}
