import { common } from '../strings';
import { XIcon } from './icons';

export default function FileActionErrorNotification({
  message,
  count = 1,
  onDismiss,
}: {
  message: string;
  count?: number;
  onDismiss: () => void;
}) {
  return (
    <div className="file-action-notification" role="alert">
      <span className="file-action-notification-icon" role="img" aria-label="Error">!</span>
      <span className="file-action-notification-message">
        {message}
        {count > 1 && (
          <span className="file-action-notification-count" aria-label={`Repeated ${count} times`}>
            {' '}×{count}
          </span>
        )}
      </span>
      <button
        type="button"
        className="file-action-notification-dismiss"
        aria-label={`${common.dismiss}: ${message}`}
        onClick={onDismiss}
      >
        <XIcon size={14} />
      </button>
    </div>
  );
}
