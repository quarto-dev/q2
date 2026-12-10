/**
 * New Asset Dialog
 *
 * Ingests one or more opaque binary assets (images, PDFs, `.wasm` tree-sitter
 * grammars, data files, fonts, etc.) into the project at a user-chosen
 * destination folder. Unlike `NewFileDialog`, this dialog does not create
 * files the editor will open — the editor treats these assets as opaque.
 *
 * Entry points: "+" button in FileSidebar, sidebar drops, editor drops.
 */

import { useState, useCallback, useRef, useEffect, useMemo } from 'react';
import { sanitizeFilename, FILE_SIZE_LIMITS } from '../services/resourceService';
import {
  processAssetFiles,
  validateProjectPath,
  type AssetFilePreview,
} from './fileUpload';
import ModalDialog from './ModalDialog';
import FolderPicker from './FolderPicker';
import { DownloadIcon, FileTextIcon } from './icons';
import { common, dialogs } from '../strings';
import './NewAssetDialog.css';

export interface NewAssetDialogProps {
  isOpen: boolean;
  existingPaths: string[];
  /** Destination folder to seed the picker with. Empty string = project root. */
  defaultDestination: string;
  /** Every folder in the project (explicit and file-derived), for the picker. */
  folders?: string[];
  onClose: () => void;
  /**
   * Called once per valid file on confirm. `targetPath` is the composed
   * `<destination>/<filename>` (no leading slash, validated).
   */
  onUploadAsset: (file: File, targetPath: string) => void | Promise<void>;
  /** Optional: pre-populate previews from a drag-drop event. */
  initialFiles?: File[];
}

interface PreviewEntry extends AssetFilePreview {
  /** Data URL for image preview (async-loaded). */
  previewUrl?: string;
}

export default function NewAssetDialog({
  isOpen,
  existingPaths,
  defaultDestination,
  folders = [],
  onClose,
  onUploadAsset,
  initialFiles,
}: NewAssetDialogProps) {
  // Parents mount this dialog only while it is open, so every open is a
  // fresh mount: initial files are ingested once (lazily) and the rest of
  // the form seeds from props — no reset effect (bd-cp9wzu6o).
  const [initialEntries] = useState<PreviewEntry[]>(() =>
    initialFiles && initialFiles.length > 0 ? processAssetFiles(initialFiles) : []
  );
  const [destination, setDestination] = useState(defaultDestination);
  const [previews, setPreviews] = useState<PreviewEntry[]>(initialEntries);
  const [editedNames, setEditedNames] = useState<Map<File, string>>(
    () => new Map(initialEntries.map(({ file }) => [file, sanitizeFilename(file.name)]))
  );
  const [isDragOver, setIsDragOver] = useState(false);
  const [isUploading, setIsUploading] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);

  const fileInputRef = useRef<HTMLInputElement>(null);

  // Load image preview thumbnails asynchronously.
  const loadImagePreviews = useCallback((entries: PreviewEntry[]) => {
    for (const { file } of entries) {
      if (file.type.startsWith('image/') && file.size > 0) {
        const reader = new FileReader();
        reader.onload = (e) => {
          const url = e.target?.result as string;
          setPreviews((prev) =>
            prev.map((p) => (p.file === file ? { ...p, previewUrl: url } : p))
          );
        };
        reader.readAsDataURL(file);
      }
    }
  }, []);

  // Image thumbnails for the initial files, once per mount; files added
  // later go through ingestFiles below.
  useEffect(() => {
    loadImagePreviews(initialEntries);
  }, [initialEntries, loadImagePreviews]);

  const ingestFiles = useCallback((files: File[]) => {
    const entries = processAssetFiles(files);
    const nextPreviews: PreviewEntry[] = entries;
    setPreviews((prev) => [...prev, ...nextPreviews]);
    setEditedNames((prev) => {
      const next = new Map(prev);
      for (const { file } of entries) {
        if (!next.has(file)) {
          next.set(file, sanitizeFilename(file.name));
        }
      }
      return next;
    });
    loadImagePreviews(entries);
  }, [loadImagePreviews]);

  const destinationError = useMemo(
    () => validateProjectPath(destination),
    [destination]
  );

  /** Compose the final path for a file, using its edited name. */
  const composePath = useCallback(
    (file: File): string => {
      const name = editedNames.get(file) ?? file.name;
      return destination === '' ? name : `${destination}/${name}`;
    },
    [destination, editedNames]
  );

  /**
   * Validate a single file's final path:
   * - path-level rules (validateProjectPath)
   * - collision against existing project paths
   * - collision against sibling entries in this batch
   */
  const validateEntry = useCallback(
    (file: File, preview: PreviewEntry): string | null => {
      if (preview.error) return preview.error;
      const path = composePath(file);
      const pathErr = validateProjectPath(path);
      if (pathErr) return pathErr;
      if (existingPaths.includes(path)) {
        return dialogs.newAsset.errorExists(path);
      }
      for (const other of previews) {
        if (other.file === file) continue;
        if (other.error) continue;
        if (composePath(other.file) === path) {
          return dialogs.newAsset.errorDuplicateInBatch;
        }
      }
      return null;
    },
    [composePath, existingPaths, previews]
  );

  const entryErrors = useMemo(() => {
    const map = new Map<File, string | null>();
    for (const p of previews) {
      map.set(p.file, validateEntry(p.file, p));
    }
    return map;
  }, [previews, validateEntry]);

  const canUpload =
    previews.length > 0 &&
    !destinationError &&
    previews.every((p) => !p.error && !entryErrors.get(p.file)) &&
    !isUploading;

  const removePreview = useCallback((file: File) => {
    setPreviews((prev) => prev.filter((p) => p.file !== file));
    setEditedNames((prev) => {
      const next = new Map(prev);
      next.delete(file);
      return next;
    });
  }, []);

  const handleDragOver = useCallback((e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    setIsDragOver(true);
  }, []);

  const handleDragLeave = useCallback((e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    setIsDragOver(false);
  }, []);

  const handleDrop = useCallback(
    (e: React.DragEvent) => {
      e.preventDefault();
      e.stopPropagation();
      setIsDragOver(false);
      const files = Array.from(e.dataTransfer.files);
      if (files.length > 0) ingestFiles(files);
    },
    [ingestFiles]
  );

  const handleFileSelect = useCallback(
    (e: React.ChangeEvent<HTMLInputElement>) => {
      const files = Array.from(e.target.files ?? []);
      if (files.length > 0) ingestFiles(files);
      // reset so selecting the same file again re-triggers change
      e.target.value = '';
    },
    [ingestFiles]
  );

  const handleClose = useCallback(() => {
    if (!isUploading) onClose();
  }, [isUploading, onClose]);

  const handleUpload = useCallback(async () => {
    if (!canUpload) return;
    setIsUploading(true);
    setSubmitError(null);
    try {
      for (const p of previews) {
        if (p.error) continue;
        const err = entryErrors.get(p.file);
        if (err) throw new Error(err);
        await onUploadAsset(p.file, composePath(p.file));
      }
      onClose();
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setIsUploading(false);
    }
  }, [canUpload, previews, entryErrors, composePath, onUploadAsset, onClose]);

  if (!isOpen) return null;

  const maxMB = FILE_SIZE_LIMITS.MAX_FILE_SIZE / (1024 * 1024);

  return (
    <ModalDialog
      title={dialogs.newAsset.title}
      className="new-asset-dialog"
      onClose={handleClose}
      dialogProps={{
        onDragOver: handleDragOver,
        onDragLeave: handleDragLeave,
        onDrop: handleDrop,
      }}
    >
        <div className="dialog-content">
          <div className="destination-input">
            <label htmlFor="asset-destination">{dialogs.newAsset.destinationLabel}</label>
            <FolderPicker
              id="asset-destination"
              folders={folders}
              value={destination}
              onChange={setDestination}
            />
            {destinationError && (
              <div className="qh-error inline">{destinationError}</div>
            )}
          </div>

          <div className={`drop-zone ${isDragOver ? 'drag-over' : ''}`}>
            {previews.length === 0 ? (
              <>
                <span className="drop-icon"><DownloadIcon size={32} /></span>
                <p>{dialogs.newAsset.dropZone}</p>
                <p className="hint">{dialogs.newAsset.dropZoneOr}</p>
                <button
                  className="qh-btn primary browse-btn"
                  onClick={() => fileInputRef.current?.click()}
                >
                  {dialogs.newAsset.browse}
                </button>
                <p className="size-hint">{dialogs.newAsset.maxSize(maxMB)}</p>
                <p className="hint">{dialogs.newAsset.dropZoneOr}</p>
                <p className="hint">{dialogs.newAsset.sidebarHint}</p>
              </>
            ) : (
              <div className="file-previews">
                {previews.map((p) => {
                  const editedName = editedNames.get(p.file) ?? p.file.name;
                  const entryErr = entryErrors.get(p.file);
                  const hasError = !!(p.error || entryErr);
                  return (
                    <div
                      key={`${p.file.name}-${p.file.size}`}
                      className={`file-preview ${hasError ? 'has-error' : ''}`}
                    >
                      {p.previewUrl ? (
                        <img src={p.previewUrl} alt={editedName} />
                      ) : (
                        <span className="file-icon"><FileTextIcon size={14} /></span>
                      )}
                      <div className="file-info">
                        <input
                          className="file-name-input"
                          type="text"
                          value={editedName}
                          onChange={(e) => {
                            const v = e.target.value;
                            setEditedNames((prev) => {
                              const next = new Map(prev);
                              next.set(p.file, v);
                              return next;
                            });
                          }}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter' || e.key === 'Escape') {
                              e.stopPropagation();
                              (e.target as HTMLInputElement).blur();
                            }
                          }}
                          disabled={!!p.error}
                        />
                        <span className="file-size">
                          {(p.file.size / 1024).toFixed(1)} KB
                        </span>
                        {p.error && <span className="file-error">{p.error}</span>}
                        {!p.error && entryErr && (
                          <span className="file-error">{entryErr}</span>
                        )}
                      </div>
                      <button
                        className="remove-btn"
                        aria-label={dialogs.newAsset.remove(editedName)}
                        onClick={() => removePreview(p.file)}
                      >
                        &times;
                      </button>
                    </div>
                  );
                })}
                <button
                  className="add-more-btn"
                  onClick={() => fileInputRef.current?.click()}
                >
                  {dialogs.newAsset.addMore}
                </button>
              </div>
            )}
          </div>

          <input
            ref={fileInputRef}
            type="file"
            multiple
            onChange={handleFileSelect}
            style={{ display: 'none' }}
          />
          {submitError && <div className="qh-error inline" role="alert">{submitError}</div>}
        </div>

        <div className="dialog-actions">
          <button className="qh-btn outline" onClick={handleClose} disabled={isUploading}>
            {common.cancel}
          </button>
          <button
            className="qh-btn primary"
            onClick={handleUpload}
            disabled={!canUpload}
          >
            {isUploading ? dialogs.newAsset.uploading : dialogs.newAsset.upload}
          </button>
        </div>
    </ModalDialog>
  );
}
