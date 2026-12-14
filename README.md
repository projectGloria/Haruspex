# ResForge — Native Windows PE Resource & Icon Studio

**ResForge** is a fast, offline-first, dual-mode (GUI + Headless CLI) Windows PE32/PE32+/`.mun` resource editor, bulk asset extractor, and PE diagnostics utility built with **Rust** (`crates/pe-core`) and **Tauri v2 + React**.

## Key Features
- **Safe Pure-Rust PE Engine (`crates/pe-core`)**: Read-only memory-mapped inspection (`memmap2`, never `LoadLibraryEx`), supporting `.exe`, `.dll`, `.mun`, `.ocx`, `.cpl`, `.scr`, `.sys`, `.drv`, `.icl`, `.res`, `.ico`, and `.cur`.
- **Overlay & Signature Aware**: Preserves trailing installer/self-extractor overlays byte-for-byte, detects Authenticode signatures (`IMAGE_DIRECTORY_ENTRY_SECURITY`), optionally strips obsolete signature blobs, and recalculates PE `OptionalHeader.CheckSum`.
- **Lossless Win32 Resource Codecs**: `RT_GROUP_ICON`/`RT_ICON` (DIB + PNG, auto-mipmaps, orphan GC), `RT_GROUP_CURSOR`/`RT_CURSOR` (4-byte hotspot header), `RT_BITMAP` (14-byte `BITMAPFILEHEADER`), `RT_MANIFEST` (XML + UAC/DPI/LongPath toggles), `RT_VERSION` (4-byte DWORD aligned), `RT_STRING`, `RT_DIALOG`/`RT_MENU`/`RT_ACCELERATOR`, and `RT_RCDATA` magic-byte sniffer.
- **Parallel Bulk Scanner**: Multi-threaded `rayon` + `walkdir` scanner with live streaming virtualized thumbnail grid and batch export.

## GUI Keyboard Shortcuts
| Shortcut | Action |
| :--- | :--- |
| `Ctrl+O` | Open PE / Resource file |
| `Ctrl+Shift+O` | Open folder in Bulk Scanner |
| `Ctrl+S` | Save staged changes atomically |
| `Ctrl+F` | Filter resource tree |
| `Ctrl+E` | Export selected resource |
| `Ctrl+Z` | Undo last staged edit |
| `Delete` | Mark selected resource for deletion |

## Headless CLI Usage
```powershell
# Inspect PE headers, sections, overlay, and resources (supports --json)
resforge.exe inspect C:\Windows\System32\notepad.exe --json

# Extract all icons from a PE or .mun file
resforge.exe extract C:\Windows\SystemResources\shell32.dll.mun --out .\icons --category icons

# Parallel scan a directory for >= 48px icons
resforge.exe scan C:\Windows\SystemResources --category icons --min-size 48 --json

# Replace an icon group from a high-res PNG with auto-mipmaps
resforge.exe replace-icon app.exe --icon logo.png --mipmaps --out app_patched.exe

# Update UAC, DPI awareness, and longPathAware manifest flags
resforge.exe set-manifest app.exe --uac highestAvailable --dpi PerMonitorV2 --long-path

# Update RT_VERSION tuples and string metadata
resforge.exe set-version app.exe --file-version 2.1.0.0 --set "CompanyName=Acme Corp"
```
