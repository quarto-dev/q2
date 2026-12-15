import { createContext, useContext, type ComponentType } from 'react';

export interface AuthProvider {
  readonly SignInButton: ComponentType<SignInButtonProps>;
  signOut(): void;
}

export interface SignInButtonProps {
  loginUri: string;
  text?: 'signin_with' | 'continue_with';
}

export const noopAuthProvider: AuthProvider = {
  SignInButton: () => null,
  signOut: () => {},
};

export const AuthProviderContext = createContext<AuthProvider>(noopAuthProvider);

export function useAuthProvider(): AuthProvider {
  return useContext(AuthProviderContext);
}
