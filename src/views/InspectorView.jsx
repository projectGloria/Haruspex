import React, { useEffect, useState, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { confirm, open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { Download, FolderOpen, Trash2 } from 'lucide-react';
import ResourceTree, { keyId } from '../components/ResourceTree.jsx';
import VisualPreview from '../components/VisualPreview.jsx';
import VersionEditor from '../components/VersionEditor.jsx';
import ManifestEditor from '../components/ManifestEditor.jsx';
import StringTableEditor from '../components/StringTableEditor.jsx';
import IconGroupEditor from '../components/IconGroupEditor.jsx';
import HexViewer from '../components/HexViewer.jsx';
import StagedChangesDrawer from '../components/StagedChangesDrawer.jsx';

export default function InspectorView({
  doc,
  setDoc,
  selectedKey,
  setSelectedKey,
  onOpenFile,
  setStatusMsg,
  filterInputRef,
}) {
  const [treeWidth, setTreeWidth] = useState(280);
  const [activeTab, setActiveTab] = useState('preview');
  const [preview, setPreview] = useState(null);
  const [addModalOpen, setAddModalOpen] = useState(false);
  const [newResType, setNewResType] = useState('10');
  const [newResName, setNewResName] = useState('1');
  const [newResLang, setNewResLang] = useState('1033');
  const [replacingAllIcons, setReplacingAllIcons] = useState(false);
  const [updatingVscodeIcon, setUpdatingVscodeIcon] = useState(false);

  const selectedEntry = doc?.resources?.find(
    (r) => selectedKey && keyId(r.key) === keyId(selectedKey)
  );

  const loadPreview = useCallback(async (key) => {
    if (!key) {
      setPreview(null);
      return;
    }
    try {
      const p = await invoke('get_resource_preview', { key });
      setPreview(p);
    } catch (e) {
      setPreview(null);
      setStatusMsg(`Preview error: ${e}`);
    }
  }, [setStatusMsg]);

  useEffect(() => {
    if (selectedKey) {
      loadPreview(selectedKey);
    } else {
      setPreview(null);
    }
  }, [selectedKey, doc, loadPreview]);

  const handleExport = async (forcedFormat) => {
    if (!selectedEntry) return;
    const typeNum = selectedEntry.key.type_id.Id;
    const ext =
      forcedFormat ||
      (typeNum === 14 ? 'ico' : typeNum === 12 ? 'cur' : typeNum === 2 ? 'bmp' : typeNum === 24 ? 'xml' : 'bin');
    const outPath = await saveDialog({
      defaultPath: `${selectedEntry.type_label}_${selectedEntry.name_label}.${ext}`,
    });
    if (typeof outPath === 'string') {
      await invoke('export_resource', {
        key: selectedEntry.key,
        outPath,
        format: ext,
      });
      setStatusMsg(`Exported to ${outPath}`);
    }
  };

  const handleContextAction = async (action, item) => {
    try {
      if (action === 'export') {
        await handleExport();
      } else if (action === 'replace') {
        if (item.key.type_id.Id === 14) {
          const p = await openDialog({ filters: [{ name: 'Icon/PNG', extensions: ['ico', 'png'] }] });
          if (typeof p === 'string') {
            const snap = await invoke('stage_replace_icon', { key: item.key, filePath: p, generateMipmaps: true });
            setDoc(snap);
          }
        } else {
          const p = await openDialog({ multiple: false });
          if (typeof p === 'string') {
            const snap = await invoke('stage_replace_raw', { key: item.key, filePath: p });
            setDoc(snap);
          }
        }
      } else if (action === 'clone-lang') {
        const val = window.prompt('Enter target LCID (e.g., 1033 for en-US, 1031 for de-DE):', '1033');
        if (val !== null) {
          const langId = Number(val);
          if (!Number.isNaN(langId)) {
            const snap = await invoke('stage_clone_language', { key: item.key, newLangId: langId });
            setDoc(snap);
          }
        }
      } else if (action === 'delete') {
        const snap = await invoke('stage_delete_resource', { key: item.key });
        setDoc(snap);
      } else if (action === 'revert') {
        const snap = await invoke('revert_resource', { key: item.key });
        setDoc(snap);
      }
    } catch (e) {
      setStatusMsg(`Action error: ${e}`);
    }
  };

  const handleReplaceAllIcons = async () => {
    setReplacingAllIcons(true);
    try {
      const filePath = await openDialog({
        title: 'Choose a replacement icon',
        multiple: false,
        filters: [{ name: 'Icon or PNG', extensions: ['ico', 'png'] }],
      });
      if (typeof filePath !== 'string') return;
      const detected = await invoke('detect_app_icons', { documentPath: doc.path });
      const includeAppIcons = detected.length > 0 && await confirm(
        `Include these in-app icon files in the same edit?\n\n${detected.map((path) => `• ${path}`).join('\n')}`,
        { title: 'Detected In-App Icons', okLabel: 'Include App Icons', cancelLabel: 'EXE Only' },
      );
      const result = await invoke('stage_replace_all_icons', {
        documentPath: doc.path,
        filePath,
        appIconPaths: includeAppIcons ? detected : [],
      });
      setDoc((current) => current?.path === doc.path ? result.document : current);
      const appIconCount = result.document.staged_app_icons.length;
      const groups = `${result.group_count} icon ${result.group_count === 1 ? 'group' : 'groups'}`;
      if (appIconCount) {
        setStatusMsg(`Staged ${groups} and ${appIconCount} app icon ${appIconCount === 1 ? 'file' : 'files'}. Save to apply.`);
      } else {
        setStatusMsg(result.changed
          ? `Staged replacement across ${groups}. Save or Save As to apply.`
          : 'The selected icons already match.');
      }
    } catch (e) {
      setStatusMsg(`Icon replacement failed. ${e}`);
    } finally {
      setReplacingAllIcons(false);
    }
  };

  const handleUpdateVscodeIcon = async () => {
    setUpdatingVscodeIcon(true);
    try {
      const confirmed = await confirm(
        `Use the current EXE icon for VS Code’s in-app logo? This immediately updates ${doc.vscode_ui_icon} and keeps the original as a .svg.bak file.`,
        { title: 'Update VS Code In-App Logo', okLabel: 'Update Logo', cancelLabel: 'Cancel' },
      );
      if (!confirmed) return;
      await invoke('apply_vscode_ui_icon', {
        documentPath: doc.path,
        iconPath: doc.vscode_ui_icon,
        selectedKey,
      });
      setStatusMsg('VS Code logo updated. Use File → Exit, then reopen VS Code to see it.');
    } catch (e) {
      setStatusMsg(`VS Code logo update failed. ${e}`);
    } finally {
      setUpdatingVscodeIcon(false);
    }
  };

  const handleAddResourceSubmit = async () => {
    const filePath = await openDialog({ multiple: false });
    if (typeof filePath !== 'string') return;
    const tNum = Number(newResType);
    const nNum = Number(newResName);
    const typeId = !Number.isNaN(tNum) && newResType.trim() !== '' ? { Id: tNum } : { Name: newResType.trim() };
    const nameId = !Number.isNaN(nNum) && newResName.trim() !== '' ? { Id: nNum } : { Name: newResName.trim() };
    const langId = Number(newResLang) || 1033;
    try {
      const snap = await invoke('stage_add_resource', { typeId, nameId, langId, filePath });
      setDoc(snap);
      setAddModalOpen(false);
      setStatusMsg('Staged new resource');
    } catch (e) {
      setStatusMsg(`Add resource failed: ${e}`);
    }
  };

  const handleSave = async (options) => {
    try {
      const snap = await invoke('save_document', { targetPath: null, options });
      setDoc(snap);
      setStatusMsg(doc.staged_app_icons?.length
        ? 'Saved the icons. Fully quit and reopen the app to see them.'
        : `Saved ${snap.path} cleanly`);
    } catch (e) {
      setStatusMsg(`Save failed: ${e}`);
    }
  };

  const handleSaveAs = async (options) => {
    const dest = await saveDialog({ defaultPath: doc?.path || 'patched.exe' });
    if (typeof dest !== 'string') return;
    try {
      const snap = await invoke('save_document', { targetPath: dest, options });
      setDoc(snap);
      setStatusMsg(snap.staged_app_icons?.length
        ? `Saved EXE copy to ${dest}. App icon files are still staged in the original bundle.`
        : `Saved as ${snap.path}`);
    } catch (e) {
      setStatusMsg(`Save As failed: ${e}`);
    }
  };

  const startResize = (e) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = treeWidth;
    const onMove = (me) => {
      setTreeWidth(Math.max(200, Math.min(520, startW + (me.clientX - startX))));
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  if (!doc) {
    return (
      <div style={{ flex: 1, display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', gap: 12, color: 'var(--text-secondary)' }}>
        <div style={{ fontSize: 14, color: 'var(--text-primary)', fontWeight: 600 }}>
          No PE Binary Loaded
        </div>
        <div style={{ fontSize: 12 }}>
          Drop an <span className="mono">.exe</span>, <span className="mono">.dll</span>, <span className="mono">.mun</span>, <span className="mono">.res</span>, or <span className="mono">.ico</span> anywhere, or click Open File.
        </div>
        <button className="btn btn-primary" onClick={onOpenFile}>
          <FolderOpen size={14} /> Open PE File (Ctrl+O)
        </button>
      </div>
    );
  }

  const hasStructuredEditor =
    preview &&
    ['IconGroup', 'Version', 'Manifest', 'StringTable'].includes(preview.kind);
  const canReplaceAllIcons = ['Pe32', 'Pe32Plus'].includes(doc.diagnostics.file_kind);

  return (
    <div style={{ flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column' }}>
      {doc.diagnostics.is_dotnet && (
        <div style={{ background: '#0e2938', borderBottom: '1px solid #1e4d68', padding: '4px 12px', fontSize: 11.5, color: '#7dd3fc' }}>
          .NET Assembly detected (CLR Data Directory [14]): Managed embedded resources live in .NET metadata; Win32 .rsrc entries (Icons, Version, Manifest) are shown below.
        </div>
      )}

      <div style={{ flex: 1, minHeight: 0, display: 'flex' }}>
        <div style={{ width: treeWidth, minWidth: 200, borderRight: '1px solid var(--border-hairline)', height: '100%' }}>
          <ResourceTree
            resources={doc.resources}
            stagedChanges={doc.staged_changes}
            selectedKey={selectedKey}
            onSelect={(item) => setSelectedKey(item.key)}
            onContextAction={handleContextAction}
            onOpenFile={onOpenFile}
            onAddResource={() => setAddModalOpen(true)}
            onReplaceAllIcons={canReplaceAllIcons ? handleReplaceAllIcons : undefined}
            onUpdateVscodeIcon={doc.vscode_ui_icon && !doc.staged_app_icons?.length ? handleUpdateVscodeIcon : undefined}
            iconActionsBusy={replacingAllIcons || updatingVscodeIcon}
            replacingAllIcons={replacingAllIcons}
            filterInputRef={filterInputRef}
          />
        </div>

        <div
          onMouseDown={startResize}
          style={{ width: 4, cursor: 'col-resize', background: 'transparent' }}
        />

        <div style={{ flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column', height: '100%' }}>
          <div style={{ height: 34, borderBottom: '1px solid var(--border-hairline)', background: 'var(--bg-surface)', display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: '0 10px' }}>
            <div style={{ display: 'flex', gap: 4 }}>
              <button
                className={`mode-btn ${activeTab === 'preview' ? 'active' : ''}`}
                onClick={() => setActiveTab('preview')}
              >
                Preview
              </button>
              {hasStructuredEditor && (
                <button
                  className={`mode-btn ${activeTab === 'editor' ? 'active' : ''}`}
                  onClick={() => setActiveTab('editor')}
                >
                  Structured Editor
                </button>
              )}
              <button
                className={`mode-btn ${activeTab === 'hex' ? 'active' : ''}`}
                onClick={() => setActiveTab('hex')}
              >
                Hex Viewer
              </button>
            </div>

            {selectedEntry && (
              <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                <span className="mono" style={{ fontSize: 11, color: 'var(--text-secondary)' }}>
                  {selectedEntry.type_label} / {selectedEntry.name_label} · {selectedEntry.size} B
                </span>
                <button className="btn" onClick={() => handleExport()} title="Export Resource (Ctrl+E)">
                  <Download size={12} /> Export
                </button>
                <button
                  className="btn btn-danger"
                  onClick={() => handleContextAction('delete', selectedEntry)}
                  title="Delete Resource (Delete)"
                >
                  <Trash2 size={12} />
                </button>
              </div>
            )}
          </div>

          <div style={{ flex: 1, minHeight: 0, overflow: 'hidden' }}>
            {!selectedEntry ? (
              <div style={{ padding: 24, color: 'var(--text-muted)' }}>
                Select a resource from the left tree to inspect or edit.
              </div>
            ) : activeTab === 'hex' ? (
              <HexViewer
                resourceKey={selectedEntry.key}
                totalSize={selectedEntry.size}
                onReplaced={(snap) => setDoc(snap)}
              />
            ) : activeTab === 'editor' && hasStructuredEditor ? (
              preview.kind === 'Version' ? (
                <VersionEditor resourceKey={selectedEntry.key} info={preview.info} onStaged={setDoc} />
              ) : preview.kind === 'Manifest' ? (
                <ManifestEditor resourceKey={selectedEntry.key} info={preview.info} onStaged={setDoc} />
              ) : preview.kind === 'StringTable' ? (
                <StringTableEditor resourceKey={selectedEntry.key} items={preview.items} onStaged={setDoc} />
              ) : (
                <IconGroupEditor
                  resourceKey={selectedEntry.key}
                  frames={preview.frames}
                  onStaged={setDoc}
                  onExport={(fmt) => handleExport(fmt)}
                />
              )
            ) : (
              <VisualPreview preview={preview} />
            )}
          </div>
        </div>
      </div>

      <StagedChangesDrawer
        changes={doc.staged_changes || []}
        appIcons={doc.staged_app_icons || []}
        canUndo={doc.can_undo}
        isSigned={doc.diagnostics.is_signed}
        overlaySize={doc.diagnostics.overlay_size}
        onUndo={async () => {
          try {
            const snap = await invoke('undo_staged_edit');
            setDoc(snap);
          } catch (e) {
            setStatusMsg(String(e));
          }
        }}
        onRevert={async (key) => {
          const snap = await invoke('revert_resource', { key });
          setDoc(snap);
        }}
        onSave={handleSave}
        onSaveAs={handleSaveAs}
      />

      {addModalOpen && (
        <div style={{ position: 'fixed', inset: 0, background: 'rgba(0,0,0,0.65)', display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 1000 }}>
          <div style={{ background: 'var(--bg-surface)', border: '1px solid var(--border-hairline)', borderRadius: 4, padding: 16, width: 340, display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ fontWeight: 600 }}>Add New Resource</div>
            <label style={{ fontSize: 11.5 }}>
              Type (ID e.g. 10 for RCDATA, or Name):
              <input className="input mono" style={{ width: '100%', marginTop: 4 }} value={newResType} onChange={(e) => setNewResType(e.target.value)} />
            </label>
            <label style={{ fontSize: 11.5 }}>
              Resource Name or ID:
              <input className="input mono" style={{ width: '100%', marginTop: 4 }} value={newResName} onChange={(e) => setNewResName(e.target.value)} />
            </label>
            <label style={{ fontSize: 11.5 }}>
              Language ID (LCID):
              <input className="input mono" style={{ width: '100%', marginTop: 4 }} value={newResLang} onChange={(e) => setNewResLang(e.target.value)} />
            </label>
            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 6 }}>
              <button className="btn" onClick={() => setAddModalOpen(false)}>Cancel</button>
              <button className="btn btn-primary" onClick={handleAddResourceSubmit}>Choose File &amp; Add...</button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
