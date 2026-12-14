import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Check, AlertTriangle } from 'lucide-react';

export default function ManifestEditor({ resourceKey, info, onStaged }) {
  const [xml, setXml] = useState(info?.xml || '');
  const [execLevel, setExecLevel] = useState(info?.execution_level || 'asInvoker');
  const [dpiMode, setDpiMode] = useState(info?.dpi_awareness || 'PerMonitorV2');
  const [longPath, setLongPath] = useState(info?.long_path_aware || false);
  const [error, setError] = useState(null);

  useEffect(() => {
    if (info) {
      setXml(info.xml);
      setExecLevel(info.execution_level);
      setDpiMode(info.dpi_awareness);
      setLongPath(info.long_path_aware);
      setError(info.validation_error);
    }
  }, [info]);

  const applyToggle = (newLevel, newDpi, newLp) => {
    let next = xml;
    for (const c of ['asInvoker', 'highestAvailable', 'requireAdministrator']) {
      if (next.includes(`level="${c}"`)) {
        next = next.replace(`level="${c}"`, `level="${newLevel}"`);
      }
    }
    if (newDpi === 'PerMonitorV2' && !next.includes('PerMonitorV2')) {
      if (next.includes('</assembly>') && !next.includes('<dpiAwareness')) {
        next = next.replace(
          '</assembly>',
          '  <application xmlns="urn:schemas-microsoft-com:asm.v3">\n    <windowsSettings>\n      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>\n    </windowsSettings>\n  </application>\n</assembly>'
        );
      }
    }
    if (newLp && !next.includes('<longPathAware')) {
      if (next.includes('</windowsSettings>')) {
        next = next.replace(
          '</windowsSettings>',
          '  <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>\n    </windowsSettings>'
        );
      } else if (next.includes('</assembly>')) {
        next = next.replace(
          '</assembly>',
          '  <application xmlns="urn:schemas-microsoft-com:asm.v3">\n    <windowsSettings>\n      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>\n    </windowsSettings>\n  </application>\n</assembly>'
        );
      }
    }
    setXml(next);
  };

  const handleStage = async () => {
    try {
      setError(null);
      const snap = await invoke('stage_update_manifest', { key: resourceKey, xml });
      onStaged(snap);
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', padding: 12, gap: 10 }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap', background: 'var(--bg-surface)', padding: 8, border: '1px solid var(--border-hairline)', borderRadius: 3 }}>
        <label style={{ fontSize: 11.5, color: 'var(--text-secondary)' }}>
          UAC Level:{' '}
          <select
            className="select"
            value={execLevel}
            onChange={(e) => {
              setExecLevel(e.target.value);
              applyToggle(e.target.value, dpiMode, longPath);
            }}
          >
            <option value="asInvoker">asInvoker</option>
            <option value="highestAvailable">highestAvailable</option>
            <option value="requireAdministrator">requireAdministrator</option>
          </select>
        </label>

        <label style={{ fontSize: 11.5, color: 'var(--text-secondary)' }}>
          DPI:{' '}
          <select
            className="select"
            value={dpiMode}
            onChange={(e) => {
              setDpiMode(e.target.value);
              applyToggle(execLevel, e.target.value, longPath);
            }}
          >
            <option value="PerMonitorV2">PerMonitorV2</option>
            <option value="PerMonitor">PerMonitor</option>
            <option value="System">System</option>
            <option value="None">None</option>
          </select>
        </label>

        <label style={{ display: 'flex', alignItems: 'center', gap: 5, fontSize: 11.5, cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={longPath}
            onChange={(e) => {
              setLongPath(e.target.checked);
              applyToggle(execLevel, dpiMode, e.target.checked);
            }}
          />
          longPathAware
        </label>

        <div style={{ flex: 1 }} />
        <button className="btn btn-primary" onClick={handleStage}>
          <Check size={13} /> Validate &amp; Stage XML
        </button>
      </div>

      {error && (
        <div className="badge badge-red" style={{ padding: '6px 10px' }}>
          <AlertTriangle size={13} /> {error}
        </div>
      )}

      <textarea
        className="textarea mono"
        style={{ flex: 1, resize: 'none', lineHeight: 1.5, fontSize: 12, userSelect: 'text' }}
        value={xml}
        onChange={(e) => setXml(e.target.value)}
        spellCheck={false}
      />
    </div>
  );
}
