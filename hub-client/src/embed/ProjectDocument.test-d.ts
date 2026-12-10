import type { ComponentProps } from 'react';
import type { ProjectDocument } from './parts';
import type { ProjectDocumentProps } from './index';

type PublicDocumentProps = ComponentProps<typeof ProjectDocument>;
type Extends<Left, Right> = Left extends Right ? true : false;
type AssertTrue<Value extends true> = Value;
type AssertFalse<Value extends false> = Value;

export type ProviderOwnsFile = AssertFalse<Extends<{ file: null }, PublicDocumentProps>>;
export type ProviderOwnsContents = AssertFalse<Extends<{ fileContents: Map<string, string> }, PublicDocumentProps>>;
export type ProviderOwnsTheme = AssertFalse<Extends<{ theme: 'dark' }, PublicDocumentProps>>;
export type ProviderOwnsReadOnly = AssertFalse<Extends<{ readOnly: true }, PublicDocumentProps>>;
export type ProviderOwnsReplayRef = AssertFalse<Extends<{ replayActiveRef: { current: boolean } }, PublicDocumentProps>>;
export type ProviderOwnsReplayState = AssertFalse<Extends<{ replayIsActive: true }, PublicDocumentProps>>;
export type HostPropsRemainSupported = AssertTrue<Extends<{ presenceEnabled: false }, ProjectDocumentProps>>;
