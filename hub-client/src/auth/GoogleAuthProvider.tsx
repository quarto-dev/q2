import { googleLogout } from '@react-oauth/google';

import GoogleSignInButton from './GoogleSignInButton';
import type { AuthProvider } from './authProviderContext';

export const googleAuthProvider: AuthProvider = {
  SignInButton: GoogleSignInButton,
  signOut: () => googleLogout(),
};
