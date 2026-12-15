import type { ReactNode } from 'react';
import { AuthProviderContext, type AuthProvider } from './authProviderContext';

export type { AuthProvider, SignInButtonProps } from './authProviderContext';

export function AuthProviderRoot({
  provider,
  children,
}: {
  provider: AuthProvider;
  children: ReactNode;
}) {
  return (
    <AuthProviderContext.Provider value={provider}>
      {children}
    </AuthProviderContext.Provider>
  );
}
