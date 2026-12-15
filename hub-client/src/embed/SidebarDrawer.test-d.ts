import type { ComponentProps } from 'react';
import { SidebarDrawer, useSidebarDrawer } from './index';
import type { SidebarDrawerController } from './index';

type HookController = ReturnType<typeof useSidebarDrawer>;
type DrawerProp = ComponentProps<typeof SidebarDrawer>['drawer'];
type Extends<Left, Right> = Left extends Right ? true : false;
type AssertTrue<Value extends true> = Value;

export type HookResultExtendsController = AssertTrue<Extends<HookController, SidebarDrawerController>>;
export type ControllerExtendsHookResult = AssertTrue<Extends<SidebarDrawerController, HookController>>;
export type DrawerPropExtendsController = AssertTrue<Extends<DrawerProp, SidebarDrawerController>>;
export type ControllerExtendsDrawerProp = AssertTrue<Extends<SidebarDrawerController, DrawerProp>>;
