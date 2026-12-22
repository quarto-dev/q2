import type { ComponentProps } from 'react';
import { SplitFrame, ViewToggleControl, useViewMode } from './index';
import type { ProjectContentProps, ProjectDocumentHeaderProps, ViewMode, ViewModeController } from './index';

type Extends<Left, Right> = Left extends Right ? true : false;
type AssertTrue<Value extends true> = Value;
type HookController = ReturnType<typeof useViewMode>;

export type HookResultExtendsController = AssertTrue<Extends<HookController, ViewModeController>>;
export type ControllerExtendsHookResult = AssertTrue<Extends<ViewModeController, HookController>>;
export type ModeIsSemantic = AssertTrue<Extends<'markup' | 'split' | 'preview', ViewMode>>;
export type ToggleAcceptsMode = AssertTrue<Extends<{ viewMode: ViewMode }, ComponentProps<typeof ViewToggleControl>>>;
export type HeaderAcceptsMode = AssertTrue<Extends<{ viewMode: ViewMode }, ProjectDocumentHeaderProps>>;
export type ContentAcceptsMode = AssertTrue<Extends<{ viewMode: ViewMode }, ProjectContentProps>>;
export type FrameAcceptsMode = AssertTrue<Extends<{ left: null; right: null; viewMode: ViewMode }, ComponentProps<typeof SplitFrame>>>;
export type LegacyTogglePropsRemain = AssertTrue<Extends<{ fraction: number; onSelect: (fraction: number) => void }, ComponentProps<typeof ViewToggleControl>>>;
export type LegacyHeaderPropsRemain = AssertTrue<Extends<{ splitFraction: number; onSetSplit: (fraction: number) => void }, ProjectDocumentHeaderProps>>;
