import React, { useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { Minus, Square, Copy, X, FileCode2, FolderSearch, Activity } from 'lucide-react';

export default function TitleBar({
  mode,
  setMode,
  filePath,
  dirtyCount,
  isSigned,
}) {
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    win.isMaximized().then(setIsMaximized).catch(() => {});
    const unlisten = win.onResized(() => {
      win.isMaximized().then(setIsMaximized).catch(() => {});
    });
    return () => {
      unlisten.then((fn) => fn()).catch(() => {});
    };
  }, []);

  const handleToggleMax = async () => {
    try {
      await getCurrentWindow().toggleMaximize();
    } catch (_) {}
  };

  return (
    <header className="titlebar" data-tauri-drag-region>
      <div
        className="titlebar-left"
        data-tauri-drag-region
        onDoubleClick={handleToggleMax}
      >
        <div className="titlebar-emblem" data-tauri-drag-region>RF</div>
        <span className="titlebar-name" data-tauri-drag-region>ResForge</span>
        {filePath ? (
          <span className="titlebar-file" title={filePath} data-tauri-drag-region>
            — {filePath}
          </span>
        ) : (
          <span className="titlebar-file" data-tauri-drag-region>
            — PE Resource &amp; Icon Studio
          </span>
        )}
        {dirtyCount > 0 && (
          <span className="dirty-dot" title={`${dirtyCount} staged change(s)`}>●</span>
        )}
        {isSigned && (
          <span className="badge badge-warn" title="Signed — Editing will invalidate Authenticode signature">
            Signed
          </span>
        )}
      </div>

      <div className="mode-switcher">
        <button
          className={`mode-btn ${mode === 'inspector' ? 'active' : ''}`}
          onClick={() => setMode('inspector')}
        >
          <FileCode2 size={13} />
          Inspector / Editor
        </button>
        <button
          className={`mode-btn ${mode === 'scanner' ? 'active' : ''}`}
          onClick={() => setMode('scanner')}
        >
          <FolderSearch size={13} />
          Bulk Scanner
        </button>
        <button
          className={`mode-btn ${mode === 'diagnostics' ? 'active' : ''}`}
          onClick={() => setMode('diagnostics')}
        >
          <Activity size={13} />
          PE Diagnostics
        </button>
      </div>

      <div className="window-controls">
        <button
          className="win-btn"
          title="Minimize"
          onClick={() => getCurrentWindow().minimize()}
        >
          <Minus size={14} />
        </button>
        <button
          className="win-btn"
          title={isMaximized ? 'Restore' : 'Maximize'}
          onClick={handleToggleMax}
        >
          {isMaximized ? <Copy size={12} /> : <Square size={12} />}
        </button>
        <button
          className="win-btn close"
          title="Close"
          onClick={() => getCurrentWindow().close()}
        >
          <X size={14} />
        </button>
      </div>
    </header>
  );
}
