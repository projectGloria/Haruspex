import React, { useState, useEffect, useCallback, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import TitleBar from './components/TitleBar.jsx';
import InspectorView from './views/InspectorView.jsx';
import BulkScannerView from './views/BulkScannerView.jsx';
import DiagnosticsView from './views/DiagnosticsView.jsx';

export default function App() {
  const [mode, setMode] = useState('inspector');
  const [doc, setDoc] = useState(null);
  const [selectedKey, setSelectedKey] = useState(null);
  const [scanFolder, setScanFolder] = useState('');
  const [isDragging, setIsDragging] = useState(false);
  const [statusMsg, setStatusMsg] = useState('Ready — Drop a PE file (.exe, .dll, .mun) or folder to begin');
  const filterInputRef = useRef(null);

  const openPeFile = useCallback(async (path, initialKey = null) => {
    try {
      const snap = await invoke('open_file', { path });
      setDoc(snap);
      setSelectedKey(initialKey || snap.resources?.[0]?.key || null);
      setMode('inspector');
      setStatusMsg(`Loaded ${snap.path} (${snap.resources.length} resources)`);
    } catch (err) {
      setStatusMsg(`Error opening file: ${err}`);
    }
  }, []);

  const handleOpenFileDialog = useCallback(async () => {
    const selected = await openDialog({
      multiple: false,
      filters: [
        { name: 'PE & Resource Files', extensions: ['exe', 'dll', 'mun', 'ocx', 'cpl', 'scr', 'sys', 'drv', 'icl', 'res', 'ico', 'cur'] },
        { name: 'All Files', extensions: ['*'] },
      ],
    });
    if (typeof selected === 'string') {
      await openPeFile(selected);
    }
  }, [openPeFile]);

  const handleOpenFolderDialog = useCallback(async () => {
    const selected = await openDialog({ directory: true, multiple: false });
    if (typeof selected === 'string') {
      setScanFolder(selected);
      setMode('scanner');
    }
  }, []);

  useEffect(() => {
    invoke('get_launch_target')
      .then((info) => {
        if (info?.path) {
          if (info.is_dir) {
            setScanFolder(info.path);
            setMode('scanner');
          } else {
            openPeFile(info.path);
          }
        }
      })
      .catch(() => {});
  }, [openPeFile]);

  useEffect(() => {
    let unlisten;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === 'over' || event.payload.type === 'enter') {
          setIsDragging(true);
        } else if (event.payload.type === 'leave') {
          setIsDragging(false);
        } else if (event.payload.type === 'drop') {
          setIsDragging(false);
          const paths = event.payload.paths || [];
          if (paths.length > 0) {
            const p = paths[0];
            const looksLikeFile = /\.[a-zA-Z0-9]{1,8}$/.test(p);
            if (looksLikeFile) {
              openPeFile(p);
            } else {
              setScanFolder(p);
              setMode('scanner');
            }
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, [openPeFile]);

  useEffect(() => {
    const onKeyDown = async (e) => {
      const tag = document.activeElement?.tagName;
      const inInput = tag === 'INPUT' || tag === 'TEXTAREA';

      if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'o') {
        e.preventDefault();
        handleOpenFolderDialog();
      } else if (e.ctrlKey && e.key.toLowerCase() === 'o') {
        e.preventDefault();
        handleOpenFileDialog();
      } else if (e.ctrlKey && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        setMode('inspector');
        setTimeout(() => filterInputRef.current?.focus(), 0);
      } else if (e.ctrlKey && e.key.toLowerCase() === 's' && doc) {
        e.preventDefault();
        try {
          const snap = await invoke('save_document', {
            targetPath: null,
            options: {
              create_backup: true,
              strip_authenticode: true,
              recalculate_checksum: true,
              preserve_overlay: true,
            },
          });
          setDoc(snap);
          setStatusMsg(doc.staged_app_icons?.length
            ? 'Saved the icons. Fully quit and reopen the app to see them.'
            : `Saved ${snap.path}`);
        } catch (err) {
          setStatusMsg(`Save failed: ${err}`);
        }
      } else if (e.ctrlKey && e.key.toLowerCase() === 'z' && !inInput && doc?.can_undo) {
        e.preventDefault();
        const snap = await invoke('undo_staged_edit');
        setDoc(snap);
      } else if (e.ctrlKey && e.key.toLowerCase() === 'e' && selectedKey && doc) {
        e.preventDefault();
        const outPath = await saveDialog({ defaultPath: 'resource.bin' });
        if (typeof outPath === 'string') {
          await invoke('export_resource', { key: selectedKey, outPath, format: 'bin' });
          setStatusMsg(`Exported to ${outPath}`);
        }
      } else if (e.key === 'Delete' && !inInput && selectedKey && doc && mode === 'inspector') {
        e.preventDefault();
        const snap = await invoke('stage_delete_resource', { key: selectedKey });
        setDoc(snap);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [doc, selectedKey, mode, handleOpenFileDialog, handleOpenFolderDialog]);

  return (
    <div className="app-shell">
      <TitleBar
        mode={mode}
        setMode={setMode}
        filePath={doc?.path}
        dirtyCount={(doc?.staged_changes?.length || 0) + (doc?.staged_app_icons?.length || 0)}
        isSigned={doc?.diagnostics?.is_signed || false}
      />

      <div className="workspace-body">
        {mode === 'inspector' && (
          <InspectorView
            doc={doc}
            setDoc={setDoc}
            selectedKey={selectedKey}
            setSelectedKey={setSelectedKey}
            onOpenFile={handleOpenFileDialog}
            setStatusMsg={setStatusMsg}
            filterInputRef={filterInputRef}
          />
        )}
        {mode === 'scanner' && (
          <BulkScannerView
            initialFolder={scanFolder}
            onJumpToInspector={(filePath, key) => openPeFile(filePath, key)}
            setStatusMsg={setStatusMsg}
          />
        )}
        {mode === 'diagnostics' && <DiagnosticsView doc={doc} />}
      </div>

      {isDragging && (
        <div className="drop-overlay">
          Drop PE File (.exe, .dll, .mun) or Folder to Scan
        </div>
      )}

      <footer className="statusbar">
        <span>{statusMsg}</span>
        <span className="mono">
          {doc ? `${doc.diagnostics.file_kind} · ${doc.diagnostics.machine_name} · ${doc.resources.length} resources` : 'ResForge v0.1.0-alpha.6'}
        </span>
      </footer>
    </div>
  );
}
