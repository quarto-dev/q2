import type { ReactNode } from 'react';
import { signInStatus as s } from '../../strings';
import { SignInStatusContext, useSignInStatus, type SignInStatusValue } from './signInStatusContext';
import './SignInStatus.css';

export type { SignInStatusValue } from './signInStatusContext';

export function SignInStatusProvider({
  value,
  children,
}: {
  value: SignInStatusValue | null;
  children: ReactNode;
}) {
  return <SignInStatusContext.Provider value={value}>{children}</SignInStatusContext.Provider>;
}

interface SignInStatusProps {
  className?: string;
  layout?: 'inline' | 'stacked';
}

export default function SignInStatus({ className, layout = 'inline' }: SignInStatusProps) {
  const status = useSignInStatus();
  if (status === null) return null;

  return (
    <div
      className={`qh-scope sign-in-status ${layout}${className === undefined ? '' : ` ${className}`}`}
      data-testid="auth-status"
    >
      <span className="sign-in-status-text" title={s.signedInAs(status.email)}>
        {s.signedInAs(status.email)}
      </span>
      <button className="qh-btn outline" onClick={status.onSignOut}>
        {s.signOut}
      </button>
    </div>
  );
}
