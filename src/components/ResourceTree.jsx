import React, { useMemo, useState } from 'react';
import { ChevronRight, ChevronDown, Search, Plus, FolderOpen, ImagePlus } from 'lucide-react';

export function keyId(key) {
  const t = key.type_id.Id !== undefined ? `id:${key.type_id.Id}` : `name:${key.type_id.Name}`;
  const n = key.name_id.Id !== undefined ? `id:${key.name_id.Id}` : `name:${key.name_id.Name}`;
  return `${t}|${n}|${key.lang_id}`;
}

export default function ResourceTree({
  resources,
  stagedChanges,
  selectedKey,
  onSelect,
  onContextAction,
  onOpenFile,
  onAddResource,
  onReplaceAllIcons,
  onUpdateVscodeIcon,
  iconActionsBusy,
  replacingAllIcons,
  filterInputRef,
}) {
  const [filter, setFilter] = useState('');
  const [expandedTypes, setExpandedTypes] = useState(() => new Set(['RT_GROUP_ICON', 'RT_VERSION', 'RT_MANIFEST', 'RT_STRING', 'RT_DIALOG']));
  const [contextMenu, setContextMenu] = useState(null);

  const changeMap = useMemo(() => {
    const m = new Map();
    for (const c of stagedChanges || []) {
      m.set(keyId(c.key), c.kind);
    }
    return m;
  }, [stagedChanges]);

  // Merge deleted items back into tree display so user sees `-` badge and can revert
  const allItems = useMemo(() => {
    const list = [...(resources || [])];
    const present = new Set(list.map((r) => keyId(r.key)));
    for (const c of stagedChanges || []) {
      if (c.kind === 'Deleted' && !present.has(keyId(c.key))) {
        list.push({
          key: c.key,
          type_label: c.type_label,
          name_label: c.name_label,
          lang_label: c.lang_label,
          size: c.old_size || 0,
          data_rva: 0,
        });
      }
    }
    return list;
  }, [resources, stagedChanges]);

  const grouped = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const map = new Map();
    for (const item of allItems) {
      if (
        q &&
        !item.type_label.toLowerCase().includes(q) &&
        !item.name_label.toLowerCase().includes(q) &&
        !String(item.key.lang_id).includes(q)
      ) {
        continue;
      }
      if (!map.has(item.type_label)) {
        map.set(item.type_label, []);
      }
      map.get(item.type_label).push(item);
    }
    return Array.from(map.entries());
  }, [allItems, filter]);

  const toggleType = (t) => {
    setExpandedTypes((prev) => {
      const next = new Set(prev);
      if (next.has(t)) next.delete(t);
      else next.add(t);
      return next;
    });
  };

  const renderBadge = (kind) => {
    if (kind === 'Added') return <span className="badge badge-green">+</span>;
    if (kind === 'Modified') return <span className="badge badge-cyan">~</span>;
    if (kind === 'Deleted') return <span className="badge badge-red">-</span>;
    return null;
  };

  return (
    <div
      style={{ display: 'flex', flexDirection: 'column', height: '100%', background: 'var(--bg-surface)', position: 'relative' }}
      onClick={() => setContextMenu(null)}
    >
      <div style={{ padding: 8, borderBottom: '1px solid var(--border-hairline)', display: 'flex', gap: 6 }}>
        <div style={{ position: 'relative', flex: 1 }}>
          <Search size={13} style={{ position: 'absolute', left: 8, top: 7, color: 'var(--text-muted)' }} />
          <input
            ref={filterInputRef}
            className="input"
            style={{ width: '100%', paddingLeft: 26 }}
            placeholder="Filter resources (Ctrl+F)..."
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
        </div>
        <button className="btn" title="Add New Resource" onClick={onAddResource}>
          <Plus size={13} />
        </button>
        <button className="btn" title="Open File (Ctrl+O)" onClick={onOpenFile}>
          <FolderOpen size={13} />
        </button>
      </div>

      {onReplaceAllIcons && (
        <button
          className="btn btn-primary replace-all-icons"
          title="Apply one ICO or PNG to embedded icons and detected app icon files"
          disabled={iconActionsBusy}
          onClick={onReplaceAllIcons}
        >
          <ImagePlus size={14} />
          {replacingAllIcons ? 'Replacing icons…' : 'Replace All Icons…'}
        </button>
      )}

      {onUpdateVscodeIcon && (
        <button
          className="btn replace-all-icons"
          title="Use the current EXE icon for the separate logo in VS Code’s title bar"
          disabled={iconActionsBusy}
          onClick={onUpdateVscodeIcon}
        >
          <ImagePlus size={14} /> Update VS Code In-App Logo…
        </button>
      )}

      <div style={{ flex: 1, overflowY: 'auto', padding: '4px 0' }}>
        {grouped.length === 0 ? (
          <div style={{ padding: 16, color: 'var(--text-muted)', textAlign: 'center', fontSize: 12 }}>
            No resources match filter.
          </div>
        ) : (
          grouped.map(([typeLabel, items]) => {
            const isOpen = expandedTypes.has(typeLabel) || filter.trim().length > 0;
            return (
              <div key={typeLabel}>
                <div
                  onClick={() => toggleType(typeLabel)}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    padding: '4px 10px',
                    cursor: 'pointer',
                    color: 'var(--text-primary)',
                    fontWeight: 600,
                    fontSize: 12,
                  }}
                >
                  <span style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
                    {isOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                    <span className="mono">{typeLabel}</span>
                  </span>
                  <span className="badge">{items.length}</span>
                </div>
                {isOpen &&
                  items.map((item) => {
                    const id = keyId(item.key);
                    const isSelected = selectedKey && keyId(selectedKey) === id;
                    const changeKind = changeMap.get(id);
                    return (
                      <div
                        key={id}
                        onClick={() => onSelect(item)}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          onSelect(item);
                          setContextMenu({ x: e.clientX, y: e.clientY, item, changeKind });
                        }}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          padding: '3px 10px 3px 26px',
                          cursor: 'pointer',
                          background: isSelected ? '#173042' : 'transparent',
                          color: changeKind === 'Deleted' ? 'var(--text-muted)' : 'var(--text-primary)',
                          textDecoration: changeKind === 'Deleted' ? 'line-through' : 'none',
                          borderLeft: isSelected ? '2px solid var(--accent-cyan)' : '2px solid transparent',
                          fontSize: 12,
                        }}
                      >
                        <span className="mono" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                          {item.name_label}{' '}
                          <span style={{ color: 'var(--text-muted)', fontSize: 11 }}>
                            [{item.key.lang_id}]
                          </span>
                        </span>
                        <span style={{ display: 'flex', alignItems: 'center', gap: 4, flexShrink: 0 }}>
                          {renderBadge(changeKind)}
                          <span className="mono" style={{ color: 'var(--text-muted)', fontSize: 10.5 }}>
                            {item.size}B
                          </span>
                        </span>
                      </div>
                    );
                  })}
              </div>
            );
          })
        )}
      </div>

      {contextMenu && (
        <div
          style={{
            position: 'fixed',
            top: contextMenu.y,
            left: contextMenu.x,
            background: 'var(--bg-elevated)',
            border: '1px solid var(--border-hairline)',
            borderRadius: 4,
            padding: '4px 0',
            zIndex: 999,
            minWidth: 165,
            boxShadow: '0 6px 20px rgba(0,0,0,0.6)',
          }}
        >
          {[
            { id: 'export', label: 'Export Resource...' },
            { id: 'replace', label: 'Replace Binary / Icon...' },
            { id: 'clone-lang', label: 'Clone to Language ID...' },
            { id: 'delete', label: 'Delete Resource' },
            ...(contextMenu.changeKind ? [{ id: 'revert', label: 'Revert Staged Change' }] : []),
          ].map((act) => (
            <div
              key={act.id}
              onClick={() => {
                onContextAction(act.id, contextMenu.item);
                setContextMenu(null);
              }}
              style={{ padding: '5px 12px', cursor: 'pointer', fontSize: 12 }}
              onMouseEnter={(e) => { e.currentTarget.style.background = 'var(--bg-hover)'; }}
              onMouseLeave={(e) => { e.currentTarget.style.background = 'transparent'; }}
            >
              {act.label}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
