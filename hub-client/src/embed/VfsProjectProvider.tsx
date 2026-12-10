import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';
import { initWasm, vfsAddFile } from '@quarto/preview-runtime';
import { ProjectProvider } from './ProjectProvider';
import type { ProjectConnection } from './useProjectConnection';

export default function VfsProjectProvider({
  connection,
  children,
}: {
  connection: ProjectConnection;
  children: ReactNode;
}) {
  const [seededConnection, setSeededConnection] = useState<ProjectConnection | null>(null);

  useEffect(() => {
    let active = true;
    void initWasm().then(
      () => {
        if (!active) return;
        for (const [path, content] of connection.fileContents) {
          vfsAddFile(path, content);
        }
        setSeededConnection(connection);
      },
      () => {
        if (active) setSeededConnection(connection);
      },
    );
    return () => {
      active = false;
    };
  }, [connection]);

  if (seededConnection !== connection) return null;
  return <ProjectProvider connection={connection}>{children}</ProjectProvider>;
}
