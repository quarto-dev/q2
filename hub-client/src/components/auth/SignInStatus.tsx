import { createContext, useContext, type ReactNode } from 'react';
import { signInStatus as s } from '../../strings';
import './SignInStatus.css';

export interface SignInStatusValue {
  email: string;
  onSignOut: () => void;
}

const SignInStatusContext = createContext<SignInStatusValue | null>(null);

export function SignInStatusProvider({
  value,
  children,
}: {
  value: SignInStatusValue | null;
  children: ReactNode;
}) {
  return <SignInStatusContext.Provider value={value}>{children}</SignInStatusContext.Provider>;
}

export function useSignInStatus(): SignInStatusValue | null {
  return useContext(SignInStatusContext);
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
