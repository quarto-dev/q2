import { createContext, useContext } from 'react';

export interface SignInStatusValue {
  email: string;
  onSignOut: () => void;
}

export const SignInStatusContext = createContext<SignInStatusValue | null>(null);

export function useSignInStatus(): SignInStatusValue | null {
  return useContext(SignInStatusContext);
}
