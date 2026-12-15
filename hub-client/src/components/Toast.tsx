import { useEffect, useRef } from 'react';
import './notifications.css';

interface ToastProps {
  message: string;
  visible: boolean;
  onHide: () => void;
  duration?: number;
}

export default function Toast({ message, visible, onHide, duration = 2000 }: ToastProps) {
  const onHideRef = useRef(onHide);
  useEffect(() => {
    onHideRef.current = onHide;
  }, [onHide]);
  useEffect(() => {
    if (visible) {
      const timer = setTimeout(() => onHideRef.current(), duration);
      return () => clearTimeout(timer);
    }
  }, [visible, duration]);

  if (!visible) return null;

  return (
    <div className="qh-scope toast" role="status">
      {message}
    </div>
  );
}
