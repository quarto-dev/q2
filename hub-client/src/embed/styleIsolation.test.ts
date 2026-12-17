import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import postcss, { type AtRule, type Rule } from 'postcss';
import { expect, it } from 'vitest';

const hubClientRoot = fileURLToPath(new URL('../..', import.meta.url));
const sourceRoot = path.join(hubClientRoot, 'src');

function resolveImport(specifier: string, parent: string) {
  const base = path.resolve(path.dirname(parent), specifier);
  return [
    base,
    ...['.tsx', '.ts', '.jsx', '.js', '.css'].map((extension) => base + extension),
    ...['index.tsx', 'index.ts', 'index.jsx', 'index.js'].map((name) => path.join(base, name)),
  ].find((candidate) => fs.existsSync(candidate) && fs.statSync(candidate).isFile());
}

function stylesheetsFrom(entry: string) {
  const seen = new Set<string>();
  const styles = new Set<string>();
  const visit = (file: string | undefined) => {
    if (!file || seen.has(file) || !file.startsWith(sourceRoot)) return;
    seen.add(file);
    const text = fs.readFileSync(file, 'utf8');
    if (file.endsWith('.css')) {
      styles.add(file);
      for (const match of text.matchAll(/@import\s+['"]([^'"]+)['"]/g)) {
        visit(resolveImport(match[1], file));
      }
      return;
    }
    for (const match of text.matchAll(/(?:import|export)\s+(?:[^'"]*?\s+from\s+)?['"]([^'"]+)['"]/g)) {
      if (match[1].startsWith('.')) visit(resolveImport(match[1], file));
    }
    for (const match of text.matchAll(/import\s*\(\s*['"]([^'"]+)['"]\s*\)/g)) {
      if (match[1].startsWith('.')) visit(resolveImport(match[1], file));
    }
  };
  visit(entry);
  return [...styles];
}

function embedStylesheets() {
  return stylesheetsFrom(path.join(sourceRoot, 'embed/index.ts'));
}

function insideAtRule(rule: Rule, predicate: (atRule: AtRule) => boolean) {
  let parent = rule.parent;
  while (parent) {
    if (parent.type === 'atrule' && predicate(parent)) return true;
    parent = parent.parent;
  }
  return false;
}

function declarationsFor(file: string, selector: string, containerQuery?: string) {
  const root = postcss.parse(fs.readFileSync(path.join(sourceRoot, file), 'utf8'));
  const declarations: Record<string, string> = {};
  root.walkRules((rule) => {
    if (!rule.selectors.includes(selector)) return;
    let container: AtRule | undefined;
    let parent = rule.parent;
    while (parent) {
      if (parent.type === 'atrule' && parent.name === 'container') {
        container = parent;
        break;
      }
      parent = parent.parent;
    }
    if (container?.params !== containerQuery) return;
    rule.walkDecls((declaration) => {
      declarations[declaration.prop] = `${declaration.value}${declaration.important ? ' !important' : ''}`;
    });
  });
  return declarations;
}

it('keeps generic drawer styles reachable from SidebarDrawer itself', () => {
  const drawerCss = path.join(sourceRoot, 'components/SidebarDrawer.css');
  expect(stylesheetsFrom(path.join(sourceRoot, 'components/SidebarDrawer.tsx'))).toContain(drawerCss);

  const file = path.relative(sourceRoot, drawerCss);
  const drawer = ':where(.qh-scope) .sidebar-drawer';
  const container = 'project-editor (max-width: 900px)';
  expect(declarationsFor(file, drawer)).toEqual({ display: 'contents' });
  expect(declarationsFor(file, `${drawer}.hidden`)).toEqual({ display: 'none' });
  expect(declarationsFor(file, drawer, container)).toMatchObject({
    display: 'block',
    position: 'absolute',
    transform: 'translateX(-105%)',
  });
  expect(declarationsFor(file, `${drawer}.open`, container)).toMatchObject({ transform: 'none' });
  expect(declarationsFor(file, ':where(.qh-scope) .drawer-scrim', container)).toMatchObject({
    position: 'absolute',
    inset: '0',
  });
});

it('keeps semantic SplitFrame layout scoped and mounted', () => {
  const selected = { flex: '1 1 0% !important' };
  const hidden = { flex: '0 0 0% !important', visibility: 'hidden' };
  expect(declarationsFor(
    'components/SplitFrame.css',
    ':where(.qh-scope) .split-frame--markup > .split-frame-pane:first-child',
  )).toMatchObject(selected);
  expect(declarationsFor(
    'components/SplitFrame.css',
    ':where(.qh-scope) .split-frame--markup > .split-frame-pane:last-child',
  )).toMatchObject(hidden);
  expect(declarationsFor(
    'components/SplitFrame.css',
    ':where(.qh-scope) .split-frame--preview > .split-frame-pane:first-child',
  )).toMatchObject(hidden);
  expect(declarationsFor(
    'components/SplitFrame.css',
    ':where(.qh-scope) .split-frame--preview > .split-frame-pane:last-child',
  )).toMatchObject(selected);
  expect(declarationsFor(
    'components/SplitFrame.css',
    ':where(.qh-scope) :is(.split-frame--markup, .split-frame--preview) > .split-frame-divider',
  )).toEqual({ display: 'none' });
});

it('sizes dialogs against their containing backdrop', () => {
  const declarations = declarationsFor('ui.css', '.qh-dialog');

  expect(declarations['max-width']).toBe('calc(100% - 48px)');
  expect(declarations['max-height']).toBe('calc(100% - 48px)');
});

it('keeps project placeholders border-box sized with defined spacing tokens', () => {
  const declarations = declarationsFor(
    'embed/ProjectPart.css',
    ':where(.qh-scope).project-part-placeholder',
  );

  expect(declarations['box-sizing']).toBe('border-box');
  expect(declarations['min-height']).toBe('calc(var(--space-8) * 2)');
  expect(declarations.padding).toBe('var(--space-4)');
});

it('keeps pseudo-elements outside functional scope selectors', () => {
  const violations: string[] = [];
  for (const file of embedStylesheets()) {
    const root = postcss.parse(fs.readFileSync(file, 'utf8'), { from: file });
    root.walkRules((rule) => {
      for (const selector of rule.selectors ?? []) {
        if (/:(?:is|where)\([^)]*::/.test(selector)) violations.push(selector);
      }
    });
  }
  expect(violations).toEqual([]);
});

it('scopes every hub-client selector reachable from the embed entry', () => {
  const violations: { file: string; line: number | undefined; selector: string }[] = [];
  for (const file of embedStylesheets()) {
    const relative = path.relative(hubClientRoot, file);
    const root = postcss.parse(fs.readFileSync(file, 'utf8'), { from: file });
    root.walkRules((rule) => {
      if (
        insideAtRule(rule, (atRule) => /keyframes/i.test(atRule.name)) ||
        insideAtRule(rule, (atRule) => atRule.name === 'media' && atRule.params.includes('prefers-reduced-motion'))
      ) return;
      for (const selector of rule.selectors ?? []) {
        if (selector.includes('.qh-scope') || selector.includes('.qh-dialog')) continue;
        const firstClass = selector.match(/\.(-?[_a-zA-Z]+[_a-zA-Z0-9-]*)/)?.[1];
        if (firstClass?.startsWith('qh-')) continue;
        if (relative === 'src/theme.css' || (!firstClass && selector.startsWith(':root'))) continue;
        violations.push({ file: relative, line: rule.source?.start?.line, selector });
      }
    });
  }
  expect({ count: violations.length, sample: violations.slice(0, 40) }).toEqual({ count: 0, sample: [] });
});
