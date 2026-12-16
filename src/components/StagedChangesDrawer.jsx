import React, { useState } from 'react';
import { Undo2, RotateCcw, Save, ChevronUp, ChevronDown } from 'lucide-react';

export default function StagedChangesDrawer({
  changes,
  appIcons,
  canUndo,
  isSigned,
  overlaySize,
  onUndo,
  onRevert,
  onSave,
  onSaveAs,
}) {
  const [open, setOpen] = useState(true);
  const [createBackup, setCreateBackup] = useState(true);
  const [stripAuthenticode, setStripAuthenticode] = useState(true);
  const [recalcChecksum, setRecalcChecksum] = useState(true);
  const [preserveOverlay, setPreserveOverlay] = useState(true);
  const changeCount = changes.length + appIcons.length;

  const opts = {
    create_backup: createBackup,
    strip_authenticode: stripAuthenticode,
    recalculate_checksum: recalcChecksum,
    preserve_overlay: preserveOverlay,
  };

  return (
    <div style={{ borderTop: '1px solid var(--border-hairline)', background: 'var(--bg-surface)', display: 'flex', flexDirection: 'column' }}>
      <div
        onClick={() => setOpen((v) => !v)}
        style={{
          height: 28,
          padding: '0 10px',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          cursor: 'pointer',
          background: 'var(--bg-elevated)',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12, fontWeight: 600 }}>
          {open ? <ChevronDown size={14} /> : <ChevronUp size={14} />}
          <span>Staged Changes</span>
          <span className={`badge ${changeCount > 0 ? 'badge-cyan' : ''}`}>{changeCount}</span>
          {overlaySize > 0 && (
            <span className="badge badge-green">Overlay: {overlaySize} B preserved</span>
          )}
          {isSigned && (
            <span className="badge badge-warn">Signed — Editing invalidates Authenticode</span>
          )}
        </div>
        <div style={{ display: 'flex', gap: 6 }} onClick={(e) => e.stopPropagation()}>
          <button className="btn" disabled={!canUndo} onClick={onUndo} title="Undo (Ctrl+Z)">
            <Undo2 size={12} /> Undo
          </button>
          <button className="btn btn-primary" disabled={changeCount === 0} onClick={() => onSave(opts)} title="Save (Ctrl+S)">
            <Save size={12} /> Save
          </button>
          <button className="btn" onClick={() => onSaveAs(opts)} title={appIcons.length ? 'Save an EXE copy only' : undefined}>
            Save As...
          </button>
        </div>
      </div>

      {open && (
        <div style={{ padding: '8px 10px', display: 'flex', gap: 16, maxHeight: 130, overflow: 'hidden' }}>
          <div style={{ flex: 1, overflowY: 'auto', border: '1px solid var(--border-hairline)', borderRadius: 3, background: 'var(--bg-root)' }}>
            {appIcons.map((path) => (
              <div key={path} className="mono" style={{ padding: '3px 8px', borderBottom: '1px solid #181c23', overflowWrap: 'anywhere' }}>
                <span className="badge badge-cyan">App icon</span> {path}
              </div>
            ))}
            {changeCount === 0 ? (
              <div style={{ padding: 10, color: 'var(--text-muted)', fontSize: 11.5 }}>
                No staged modifications. Edits are held in memory until you click Save.
              </div>
            ) : (
              changes.map((c, idx) => (
                <div
                  key={idx}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    padding: '3px 8px',
                    borderBottom: '1px solid #181c23',
                    fontSize: 11.5,
                  }}
                >
                  <span className="mono">
                    <span className={`badge ${c.kind === 'Added' ? 'badge-green' : c.kind === 'Deleted' ? 'badge-red' : 'badge-cyan'}`} style={{ marginRight: 6 }}>
                      {c.kind}
                    </span>
                    {c.type_label} / {c.name_label} [{c.key.lang_id}]
                    <span style={{ color: 'var(--text-muted)', marginLeft: 8 }}>
                      {c.old_size ?? '—'}B → {c.new_size ?? '—'}B
                    </span>
                  </span>
                  <button className="btn" style={{ padding: '1px 6px', fontSize: 11 }} onClick={() => onRevert(c.key)}>
                    <RotateCcw size={11} /> Revert
                  </button>
                </div>
              ))
            )}
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 11.5, justifyContent: 'center', minWidth: 210 }}>
            <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
              <input type="checkbox" checked={createBackup} onChange={(e) => setCreateBackup(e.target.checked)} />
              Create .bak backup
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
              <input type="checkbox" checked={stripAuthenticode} onChange={(e) => setStripAuthenticode(e.target.checked)} />
              Strip Authenticode signature
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
              <input type="checkbox" checked={recalcChecksum} onChange={(e) => setRecalcChecksum(e.target.checked)} />
              Recalculate PE CheckSum
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
              <input type="checkbox" checked={preserveOverlay} onChange={(e) => setPreserveOverlay(e.target.checked)} />
              Preserve trailing overlay
            </label>
          </div>
        </div>
      )}
    </div>
  );
}
