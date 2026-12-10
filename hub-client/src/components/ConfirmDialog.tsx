import { useCallback, useState } from 'react';
import type { ReactNode } from 'react';
import ModalDialog from './ModalDialog';
import { common } from '../strings';

export interface ConfirmDialogProps {
  title: string;
  body: ReactNode;
  confirmLabel?: string;
  onConfirm: () => void | Promise<void>;
  onClose: () => void;
}

export function ConfirmDialog({
  title,
  body,
  confirmLabel = common.delete,
  onConfirm,
  onClose,
}: ConfirmDialogProps) {
  const [isConfirming, setIsConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleClose = useCallback(() => {
    if (!isConfirming) onClose();
  }, [isConfirming, onClose]);

  const handleConfirm = useCallback(async () => {
    if (isConfirming) return;
    setIsConfirming(true);
    setError(null);
    try {
      await onConfirm();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setIsConfirming(false);
    }
  }, [isConfirming, onConfirm, onClose]);

  return (
    <ModalDialog title={title} className="confirm-dialog" onClose={handleClose}>
      <div className="dialog-content">
        {body}
        {error && <div className="qh-error inline" role="alert">{error}</div>}
      </div>
      <div className="dialog-actions">
        <button className="qh-btn outline" onClick={handleClose} disabled={isConfirming} autoFocus>
          {common.cancel}
        </button>
        <button className="qh-btn danger" onClick={handleConfirm} disabled={isConfirming}>
          {confirmLabel}
        </button>
      </div>
    </ModalDialog>
  );
}

export default ConfirmDialog;
