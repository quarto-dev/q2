import { useEffect, useState } from 'react';
import { GoogleLogin } from '@react-oauth/google';

import { hubPath } from '../utils/routing';
import type { SignInButtonProps } from './authProviderContext';

async function fetchLoginNonce(): Promise<string | null> {
  try {
    const response = await fetch(hubPath('/auth/nonce'), {
      credentials: 'include',
    });
    if (!response.ok) return null;
    const body = await response.json();
    return typeof body?.nonce === 'string' && body.nonce.length > 0 ? body.nonce : null;
  } catch {
    return null;
  }
}

export default function GoogleSignInButton({ loginUri, text }: SignInButtonProps) {
  const [nonce, setNonce] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let cancelled = false;
    fetchLoginNonce().then((value) => {
      if (cancelled) return;
      if (value) setNonce(value);
      else setFailed(true);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  if (failed) {
    return (
      <p role="alert" style={{ color: 'var(--posit-red)', fontSize: '14px', margin: 0 }}>
        Could not start sign-in. Please reload the page.
      </p>
    );
  }

  // GIS reads the nonce only when GoogleLogin mounts, so wait for the pre-flight.
  if (!nonce) return null;

  return (
    <GoogleLogin
      ux_mode="redirect"
      login_uri={loginUri}
      nonce={nonce}
      text={text}
      onSuccess={() => {}}
    />
  );
}
