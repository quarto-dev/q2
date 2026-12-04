// Test-only: logs VS Code's own `onDidSaveTextDocument` and file-watcher events with one clock, so the e2e can say which comes first.
// It is not the extension under test and ships nowhere. QHV_TRACE_FILE names the log; each line is `<ms>\t<event>\t<file name>`.
const vscode = require('vscode');
const fs = require('node:fs');
const path = require('node:path');
const { performance } = require('node:perf_hooks');

exports.activate = (context) => {
  const file = process.env.QHV_TRACE_FILE;
  if (!file) return;
  const log = (ev, uri) => fs.appendFileSync(file, `${performance.timeOrigin + performance.now()}\t${ev}\t${path.basename(uri.fsPath)}\n`);
  const root = vscode.workspace.workspaceFolders?.[0];
  if (root) {
    const w = vscode.workspace.createFileSystemWatcher(new vscode.RelativePattern(root, '**/*'));
    context.subscriptions.push(w, w.onDidChange((u) => log('watch:change', u)), w.onDidCreate((u) => log('watch:create', u)));
  }
  context.subscriptions.push(vscode.workspace.onDidSaveTextDocument((d) => log('save', d.uri)));
  fs.appendFileSync(file, `${performance.timeOrigin + performance.now()}\tready\t-\n`);
};
